//! Optional translation is a view of the current original. Never replace the
//! original in the lyrics cache or reuse original word offsets in another script.
use super::*;
use std::collections::HashMap;
mod providers;
mod routes;
mod portable;
#[path="../../maintenance/Inventory.rs"]
pub mod storage_inventory;
mod provision;
use providers::{Problem, Router};

// Persisted IDs retain the gaps left by removed languages.
pub const IDS: &[u32] = &[0, 1, 2, 3, 4, 5, 6, 8, 9];
pub const NAMES: &[&str] = &[
    "Русский",
    "English",
    "日本語",
    "Українська",
    "Polski",
    "Deutsch",
    "简体中文",
    "Español",
    "Français",
];
// Do not reinterpret a saved zero: it has always explicitly meant Russian.
pub const FOLLOW_APP:u32=u32::MAX;
pub const TARGET_IDS:&[u32]=&[0,1,2,3,4,5,6,8,9,FOLLOW_APP];
pub const TARGET_NAMES:&[&str]=&["Русский","English","日本語","Українська","Polski","Deutsch","简体中文","Español","Français","Как в приложении"];
pub fn saved_target(id:Option<u32>)->u32{id.filter(|v|TARGET_IDS.contains(v)).unwrap_or(FOLLOW_APP)}
pub fn target_for_app(id:u32,language:u32)->u32{
    if IDS.contains(&id){return id;}
    match crate::loc::resolve(language){1=>1,2=>0,3=>4,4=>3,5=>5,6=>6,8=>8,9=>9,_=>1}
}
// Fail closed even before Settings::load and worker initialization.
static ONLINE_ALLOWED:AtomicBool=AtomicBool::new(false);
pub fn online_allowed()->bool{ONLINE_ALLOWED.load(Ordering::Acquire)}
pub fn configure_online(on:bool){if online_allowed()!=on{let _guard=SEND_GATE.lock().unwrap_or_else(|e|e.into_inner());ONLINE_ALLOWED.store(on,Ordering::Release);}}
const CODES: &[&str] = &[
    "ru", "en", "ja", "uk", "pl", "de", "zh", "hi", "es", "fr", "ar",
];

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Options {
    pub mode: u32,
    pub target: u32,
    pub sources: u32,
    pub online: bool,
}
impl Default for Options{fn default()->Self{Self{mode:0,target:FOLLOW_APP,sources:6,online:true}}}

// A short Slavic lyric can fool the statistical detector (notably RU→BG).
// Vote only on distinct words from a predominantly Cyrillic sample. Shared
// letters alone, one repeated hook, or an English song with a Russian name
// are not grounds for overriding the detector.
enum CyrillicHint{Use(&'static str),Ambiguous,Defer}
fn cyrillic_hint(sample:&str,base:Option<&str>)->CyrillicHint{
    let lower=sample.to_lowercase();let alpha=lower.chars().filter(|c|c.is_alphabetic()).count();
    let cyr=|c:char|('а'..='я').contains(&c)||('ѐ'..='ӿ').contains(&c);
    let letters=lower.chars().filter(|&c|cyr(c)).count();
    if letters==0||letters*5<alpha*3{return CyrillicHint::Defer;}
    // Do not turn Serbian, Macedonian, Kazakh or another Cyrillic language
    // into Russian just because one borrowed word contains ы, ё or э.
    if lower.chars().any(|c|"ћђљњџѓќѕјәқғңұүөһ".contains(c))||
        base.is_some_and(|b|!matches!(b,"rus"|"ukr"|"bul"|"bel")){return CyrillicHint::Defer;}
    let words:std::collections::HashSet<_>=lower.split(|c:char|!cyr(c)).filter(|w|!w.is_empty()).take(2048).collect();
    if words.len()<2{return CyrillicHint::Ambiguous;}
    let mut lexical=[0usize;4];let mut markers=[0usize;4];
    for &w in &words{
        let language=match w {
            "это"|"этот"|"эта"|"эти"|"который"|"которая"|"которые"|"чтобы"|"потому"|"только"|"ничего"|"очень"|"почему"|"сейчас"|"здесь"|"сегодня"|"теперь"|"опять"|"снова"|"пусть"|"нельзя"|"ещё"|"еще"|"меня"|"тебя"|"домой"|"пожалуйста"=>Some(0),
            "це"|"цей"|"ця"|"ці"|"що"|"щоб"|"вони"|"вона"|"лише"|"тільки"|"сьогодні"|"дуже"|"немає"|"знову"|"вже"|"після"|"мій"|"мої"|"іще"|"додому"|"ласка"=>Some(1),
            "това"|"този"|"тази"|"тези"|"ще"|"съм"|"сме"|"във"|"със"|"който"|"която"|"когато"|"няма"|"сега"|"беше"|"искам"|"какво"|"вече"|"отново"|"заедно"|"моля"|"преди"|"вкъщи"=>Some(2),
            "гэта"|"гэты"|"гэтыя"|"каб"|"ён"|"яна"|"яны"|"сёння"|"яшчэ"|"калі"|"вельмі"|"разам"|"таму"|"дадому"=>Some(3),_=>None,
        };if let Some(i)=language{lexical[i]+=1;}
        if w.contains(['ы','ё','э']){markers[0]+=1;} // shared with Belarusian; not conclusive by itself
        if w.contains(['ї','є','ґ']){markers[1]+=2;}else if w.contains('і'){markers[1]+=1;}
        if w.char_indices().any(|(i,c)|c=='ъ'&&w[i+c.len_utf8()..].chars().next().is_some_and(|n|!matches!(n,'е'|'ё'|'ю'|'я'|'и'))){markers[2]+=2;}
        if w.contains('ў'){markers[3]+=3;}
    }
    let mut scores=[0usize;4];for i in 0..4{scores[i]=lexical[i].min(6)*3+markers[i].min(5);}
    // Letters common in Belarusian cannot supply an affirmative Russian
    // decision without Russian vocabulary. Ukrainian і alone is similarly weak.
    if lexical[0]==0{scores[0]=scores[0].min(2);}
    if lexical[1]==0&&!lower.contains(['ї','є','ґ']){scores[1]=scores[1].min(2);}
    let langs=["ru","uk","bg","be"];let mut ranked=[0,1,2,3];ranked.sort_by_key(|i|std::cmp::Reverse(scores[*i]));
    let top=ranked[0];if scores[top]>=5 && scores[top]>=scores[ranked[1]]+3{return CyrillicHint::Use(langs[top]);}
    if words.len()<=3&&letters<=17{return CyrillicHint::Ambiguous;}
    CyrillicHint::Defer
}

fn detect(lines: &[LyricLine]) -> Option<&'static str> {
    let mut sample = String::new();
    for line in lines {
        if sample.len() >= 16384 {
            break;
        }
        sample.push_str(&line.text);
        sample.push('\n');
    }
    // Kana is stronger evidence than a borrowed English hook or shared Han characters.
    let kana = sample.chars().filter(|c| matches!(c, 'ぁ'..='ヿ')).count();
    if kana >= 3 && kana * 10 >= sample.chars().filter(|c| c.is_alphabetic()).count() {
        return Some("ja");
    }
    let han=sample.chars().filter(|c| matches!(c,'一'..='龯')).count();
    if kana==0 && han>=4 && han*2>=sample.chars().filter(|c|c.is_alphabetic()).count(){
        return Some("zh");
    }
    let base=whatlang::detect_lang(&sample).map(|l|l.code());
    match cyrillic_hint(&sample,base){CyrillicHint::Use(code)=>return Some(code),CyrillicHint::Ambiguous=>return None,CyrillicHint::Defer=>()}
    Some(match base? {
        "eng" => "en",
        "jpn" => "ja",
        "rus" => "ru",
        "ukr" => "uk",
        "pol" => "pl",
        "deu" => "de",
        "cmn" => "zh",
        "hin" => "hi",
        "spa" => "es",
        "fra" => "fr",
        "ara" => "ar",
        "kor" => "ko",
        "por" => "pt",
        "ita" => "it",
        "tur" => "tr",
        "nld" => "nl",
        "heb" => "he",
        "ron" => "ro",
        "ces" => "cs",
        "swe" => "sv",
        "fin" => "fi",
        "dan" => "da",
        "tha" => "th",
        "vie" => "vi",
        "ell" => "el",
        "hun" => "hu",
        "ind" => "id",
        "bul" => "bg",
        "bel" => "be",
        _ => return None,
    })
}

impl Options {
    fn effective(self)->Self{Self{target:target_for_app(self.target,crate::loc::current()),..self}}
    fn pair(self, original: &Lyrics) -> Option<(&'static str, &'static str)> {
        if !matches!(self.mode, 1 | 2) || original.local_file || !original.is_original_text() {
            return None;
        }
        let to = *CODES.get(self.effective().target as usize)?;
        if !original.lines.iter().any(|l| l.text.chars().any(char::is_alphabetic)) {return None;}
        // None of the enabled engines accepts an undetermined source.
        let from=detect(&original.lines)?;
        if from == to
            || (self.mode == 2
                && !CODES
                    .iter()
                    .enumerate()
                    .any(|(i, code)| *code == from && self.sources & (1 << i) != 0))
        {
            return None;
        }
        Some((from, to))
    }
}

#[cfg(test)]
fn request(text: &str, from: &str, to: &str, q: &Queue) -> Option<String> {
    providers::test_mymemory(text,from,to,q)
}

// Store status data, never a sentence in the language selected at update time.
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
enum Health {
    Key(&'static str),
    Ready(&'static str),
    Partial { name:&'static str, missing:usize, minutes:u64 },
    Error { who:&'static str, issue:Problem, minutes:u64, kept:bool },
}
impl Health {
    fn display(self,ui:u32)->String {
        let tr=|s:&'static str| crate::loc::local(ui,s);
        let mut pieces=Vec::new();
        match self {
            Self::Key(k)=>return tr(k).into(),
            Self::Ready(name)=>return format!("{}: {}",tr("Перевод готов"),tr(name)),
            Self::Partial{name,missing,minutes}=>{
                pieces.push(tr("Частичный перевод: {provider}; без перевода: {count}").replace("{provider}",tr(name)).replace("{count}",&missing.to_string()));
                if minutes>0 {pieces.push(tr("MyMemory: пауза ~{min} мин").replace("{min}",&minutes.to_string()));}
            },
            Self::Error{who,issue,minutes,kept}=>{
                pieces.push(format!("{}: {}",tr(who),tr(issue.label())));
                if minutes>0 {pieces.push(tr("повтор через ~{min} мин").replace("{min}",&minutes.to_string()));}
                if kept {pieces.push(tr("предыдущий перевод сохранён").into());}
            }
        }
        pieces.join("; ")
    }
}
static HEALTH: Mutex<Option<Health>> = Mutex::new(None);
static HEALTH_REV:AtomicU64=AtomicU64::new(0);
fn health(message:Health) {
    // All callers use our own bounded labels, never lyrics, credentials, response bodies or URLs.
    if let Ok(mut slot)=HEALTH.lock(){
        if slot.as_ref()!=Some(&message){*slot=Some(message);HEALTH_REV.fetch_add(1,Ordering::AcqRel);}
    }
}
/// A model-preparation indicator, not an estimate of downloaded network bytes.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ModelProgress { Hidden, Active{key:u64,percent:Option<u8>}, Ready }
pub fn model_status()->(String,ModelProgress){
    let last=HEALTH.lock().ok().and_then(|v|v.clone());
    let (prep,progress,running)=provision::display();
    let ui=crate::loc::current();
    let text=match (prep,last) {
        (Some(prep),Some(v@Health::Ready(_))) if !running=>format!("{} · {prep}",v.display(ui)),
        (Some(prep),_)=>prep,
        (None,Some(Health::Key("Перевод выключен")))=>format!("{}. {}",crate::loc::local(ui,"Перевод выключен"),provision::first_hint()),
        (None,Some(v))=>v.display(ui),
        (None,None)=>provision::first_hint().into(),
    };
    (text,progress)
}
/// Read-only snapshot for an explicit full-pack request. This walks small
/// local receipts; call it off the window thread. Never starts the installer.
#[derive(Copy,Clone,Debug,PartialEq,Eq)]
pub struct FullPlanPreview{
    pub ready:usize,pub total:usize,pub archive_bytes:u64,
    pub required_free_bytes:u64,pub available_free_bytes:Option<u64>,
}
pub fn full_plan_preview()->Option<FullPlanPreview>{provision::full_plan_preview()}
pub fn retry_full_preparation(){provision::retry_full_preparation();}
/// (destination, original languages) for the actual preselected set. It is
/// independent of which packages have already been downloaded on this device.
pub fn priority_pack_languages(target:u32)->Option<(&'static str,&'static [&'static str])>{
    let code=*CODES.get(target as usize)?;
    let sources=provision::compact_sources(code);
    (!sources.is_empty()).then_some((code,sources))
}
pub fn configure_provision(on:bool,preset:u32,target_id:u32){provision::configure(on,preset,CODES.get(target_id as usize).copied());}
pub fn stop_provision(){
    // Signal both subsystems before waiting, so model inference can retire
    // while the installer is cleaning up its independent child.
    portable::stop_inference();
    provision::shutdown();
    portable::wait_for_inference();
}
/// For the confirmed Remove downloaded language packs action. No UI or network access.
pub fn resume_language_preparation()->bool{provision::set_paused(false)}
pub fn remove_language_packs()->Result<(u64,u64), &'static str>{provision::remove_language_packs()}
pub fn preparation_notice()->Option<String>{provision::take_start_notice()}
pub fn preparation_revision()->u64{provision::revision().wrapping_add(HEALTH_REV.load(Ordering::Acquire))}

#[derive(Clone, Hash, PartialEq, Eq)]
pub(super) struct Recording(String,String,i64,String);
fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
impl Recording {
    pub(super) fn new(artist: &str, title: &str, seconds: i64) -> Self {
        Self(norm(artist),norm(title),seconds,String::new())
    }
    fn from_track(t:&Track)->Self{Self(norm(&t.artist),norm(&t.title),t.duration_s,norm(&t.album))}
}
static EDITIONS: Mutex<VecDeque<(Recording, &'static str, Lyrics)>> = Mutex::new(VecDeque::new());
pub(super) fn collect_editions(track: &Track, records: &JsonArray) {
    let id=Recording::from_track(track);
    for i in 0..records.Size().unwrap_or(0).min(50) {
        let Ok(row) = records.GetObjectAt(i) else {
            continue;
        };
        let get = |key: &str| {
            row.GetNamedString(&HSTRING::from(key))
                .unwrap_or_default()
                .to_string_lossy()
        };
        let name = get("trackName");
        let album=norm(&get("albumName"));if !id.3.is_empty()&&!album.is_empty()&&album!=id.3{continue;}
        if id.0.is_empty() || id.1.is_empty() || id.2<=0 || !name.contains(['(', '[', '-'])
            || norm(&get("artistName")) != id.0
            || !row
                .GetNamedNumber(windows::core::h!("duration"))
                .is_ok_and(|d| (d - id.2 as f64).abs() <= 2.)
        {
            continue;
        }
        let Some((_, &lang)) = ["en", "ja", "zh", "ru", "uk", "pl", "de", "es", "fr"]
            .iter()
            .enumerate()
            .find(|(i, _)| {
                crate::lyric_languages::translation_title(&name, *i as u32 + 1).as_ref()
                    == Some(&id.1)
            })
        else {
            continue;
        };
        let l = parse_lrc(&get("syncedLyrics"));
        if l.lines.len() < 2 || detect(&l.lines) != Some(lang) {
            continue;
        }
        if let Ok(mut cache) = EDITIONS.lock() {
            cache.retain(|(old,language,view)|old!=&id || *language!=lang || !same_lines(view,&l) || view.lines.first().map(|x|x.at_ms)!=l.lines.first().map(|x|x.at_ms));
            if cache.len() >= 24 {
                cache.pop_front();
            }
            cache.push_back((id.clone(), lang, l));
        }
    }
}
fn aligned(original: &Lyrics, candidate: &Lyrics, from: &str, to: &str) -> Option<Lyrics> {
    let mut translated = candidate.lines.iter().filter(|l| !l.text.trim().is_empty());
    let mut result = original.clone();
    for line in result
        .lines
        .iter_mut()
        .filter(|l| !l.text.trim().is_empty())
    {
        let other = translated.next()?;
        if line.at_ms.abs_diff(other.at_ms)>550 || !translated_row_ok(&line.text,&other.text,to) {
            return None;
        }
        line.text = other.text.clone();
        line.words.clear();
        line.word_ends.clear();
        line.estimated = estimate_tokens(&line.text);
    }
    if translated.next().is_some() || original.lines.iter().zip(&result.lines).all(|(a,b)|same_text(&a.text,&b.text)) {
        return None;
    }
    // A matched published edition is not evidence of its translation route.
    result.translation_evidence=TranslationEvidence::Unknown;
    result.translated_by = Some("LRCLIB");
    result.variant = format!("LRCLIB · {} → {}", from.to_uppercase(), to.to_uppercase());
    Some(result)
}
#[derive(Clone, Debug)]
struct Success { view: Arc<Lyrics>, missing: usize }
impl Success {
    fn full(view: Arc<Lyrics>) -> Self { Self {view,missing:0} }
    fn for_target(mut self,original:&Lyrics,to:&str)->Self{
        if to!="zh"{return self;}
        let view=Arc::make_mut(&mut self.view);
        for (row,source) in view.lines.iter_mut().zip(&original.lines){
            // Do not change original/fallback rows in an incomplete view.
            if row.text==source.text{continue;}
            if let Some(text)=simplified_chinese(&row.text){
                if row.text!=text{row.text=text;row.words.clear();row.word_ends.clear();row.estimated=estimate_tokens(&row.text);}
            }
        }
        self
    }
}
// Argos marks its Chinese model "zh", not "Hans". Normalize only translated
// rows with Windows' installed NLS table; this is not another provider.
fn simplified_chinese(text:&str)->Option<String>{
    use windows::Win32::Globalization::{LCMapStringEx,LCMAP_SIMPLIFIED_CHINESE};
    use windows::Win32::Foundation::LPARAM;
    if text.is_empty(){return Some(String::new());}
    let src:Vec<u16>=text.encode_utf16().collect();
    if src.len()>64*1024{return None;}
    unsafe{
        let n=LCMapStringEx(windows::core::w!("zh-CN"),LCMAP_SIMPLIFIED_CHINESE,&src,None,None,None,LPARAM(0));
        if n<=0||n>128*1024{return None;}
        let mut out=vec![0u16;n as usize];
        let count=LCMapStringEx(windows::core::w!("zh-CN"),LCMAP_SIMPLIFIED_CHINESE,&src,Some(&mut out),None,None,LPARAM(0));
        if count<=0 || count>n{return None;}
        String::from_utf16(&out[..count as usize]).ok()
    }
}
#[derive(Clone,Copy,Debug)]
struct Failure { issue:Problem, provider:&'static str, delay:Option<Duration> }
impl From<Problem> for Failure {
    fn from(issue:Problem)->Self{Self{issue,provider:"Перевод",delay:None}}
}
type Answer = Result<Success,Failure>;

fn edition_hit(original:&Lyrics,id:&Recording,from:&str,to:&str)->Option<Lyrics>{
    EDITIONS.lock().ok()?.iter().rev().filter(|(k,lang,_)|k==id && *lang==to)
        .find_map(|(_,_,candidate)|aligned(original,candidate,from,to))
}

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
enum Step { ReadyEdition, VerifiedCache, FindEdition, Local, Anonymous }
// A direct/pivot route is internal to Local. A failed or partial route is not
// a successful translation. Lower tiers may fill gaps but never erase a
// better result; the exact matched edition has priority over machine output.
fn ordered(mut stage:impl FnMut(Step,Option<&Success>)->Result<Option<Success>,Failure>,
           stopped:impl Fn()->bool)->Answer{
    let mut best:Option<Success>=None;let mut error=Failure::from(Problem::NoResult);
    for step in [Step::ReadyEdition,Step::VerifiedCache,Step::FindEdition,Step::Local,Step::Anonymous]{
        if stopped(){return Err(Problem::Cancelled.into());}
        match stage(step,best.as_ref()){
            Ok(Some(v)) if v.missing==0=>{if stopped(){return Err(Problem::Cancelled.into());}return Ok(v);},
            Ok(Some(v)) if best.as_ref().is_none_or(|b|v.missing<b.missing)=>best=Some(v),
            Err(f) if f.issue==Problem::Cancelled=>return Err(f),Err(f)=>error=f,_=>(),
        }
    }
    if stopped(){Err(Problem::Cancelled.into())}else{best.ok_or(error)}
}
static EDITION_PROBES:Mutex<VecDeque<(Recording,Instant)>>=Mutex::new(VecDeque::new());
fn fetch_edition(original:&Lyrics,id:&Recording,from:&str,to:&str,q:&Queue,manual:bool)->Option<Success>{
    if id.0.is_empty()||id.1.is_empty()||id.2<=0{return None;}
    if !manual && EDITION_PROBES.lock().ok()?.iter().any(|(r,t)|r==id&&t.elapsed()<Duration::from_secs(300)){
        return edition_hit(original,id,from,to).map(|v|Success::full(Arc::new(v)));
    }
    let path=format!("/api/search?track_name={}&artist_name={}",encode(&id.1),encode(&id.0));
    if let Ok(reply)=http_bounded(Site::Lrclib,path,q,0,3){
        if reply.code==200 && !cancelled(q,0) && !local_only(){if let Ok(array)=JsonArray::Parse(&HSTRING::from(reply.body.as_str())){
            let t=Track{title:id.1.clone(),artist:id.0.clone(),duration_s:id.2,album:id.3.clone(),priority:0,original_only:true,precise:false};
            collect_editions(&t,&array);
            if let Ok(mut seen)=EDITION_PROBES.lock(){seen.retain(|(r,_)|r!=id);if seen.len()>=32{seen.pop_front();}seen.push_back((id.clone(),Instant::now()));}
        }}
    }
    edition_hit(original,id,from,to).map(|v|Success::full(Arc::new(v)))
}
// A provider's own "complete" indication is not authoritative. Revalidate
// every row and fill only gaps; a partial result must not make the badge or
// complete cache claim that a substantive echoed line was translated.
fn combine(original:&Lyrics,to:&str,prior:Option<&Success>,mut next:Success)->Option<Success>{
    if next.view.lines.len()!=original.lines.len(){return None;}
    let good_prior=prior.filter(|p|p.view.lines.len()==original.lines.len());
    let(mut kept,mut fresh)=(false,false);
    let mut missing=0;let mut changed=false;let view=Arc::make_mut(&mut next.view);
    for (i,(a,b)) in original.lines.iter().zip(&mut view.lines).enumerate(){
        if a.text.trim().is_empty(){*b=a.clone();continue;}
        if let Some(old)=good_prior.map(|p|&p.view.lines[i]).filter(|old|translated_row_ok(&a.text,&old.text,to)){
            kept|=!same_text(&a.text,&old.text);
            *b=old.clone();
        }else if !translated_row_ok(&a.text,&b.text,to){*b=a.clone();missing+=1;continue;}
        else{fresh|=!same_text(&a.text,&b.text);}
        changed|=!same_text(&a.text,&b.text);
        b.at_ms=a.at_ms;b.end_ms=a.end_ms;b.section=a.section;b.chorus=a.chorus;
    }
    view.translation_evidence=if missing>0 || (kept&&fresh) {TranslationEvidence::Approximate}
        else if kept{good_prior.map_or(TranslationEvidence::Unknown,|p|p.view.translation_evidence)}
        else{view.translation_evidence};
    next.missing=missing;changed.then_some(next)
}
// Keep a good old machine view on screen while the confirmed foreground
// recording gets *one* opportunity to use a newer release-pinned model.
// A real readiness transition can retry immediately, a repeated miss cannot.
type UpgradeStamp=(Recording,(&'static str,&'static str),bool,Instant);
static UPGRADES:Mutex<VecDeque<UpgradeStamp>>=Mutex::new(VecDeque::new());
fn note_upgrade(log:&mut VecDeque<UpgradeStamp>,id:&Recording,pair:(&'static str,&'static str),ready:bool,now:Instant)->bool{
    log.retain(|(_,_,_,t)|now.saturating_duration_since(*t)<Duration::from_secs(30*60));
    if log.iter().any(|(r,p,b,_)|r==id&&*p==pair&&*b==ready){return false;}
    log.retain(|(r,p,_,_)|r!=id||*p!=pair);if log.len()>=64{log.pop_front();}log.push_back((id.clone(),pair,ready,now));true
}
fn upgrade_candidate(pair:(&str,&str),v:&Lyrics)->bool{
    v.translated_by!=Some("LRCLIB") && routes::Route::parse(pair).is_some_and(|r|r.specialized()) && !portable::preferred_view(pair,v)
}
fn claim_upgrade(id:Option<&Recording>,pair:(&'static str,&'static str),v:&Lyrics)->bool{
    if !upgrade_candidate(pair,v){return false;}
    let Some(id)=id else{return false;};let ready=portable::preferred_available(pair);
    UPGRADES.lock().ok().is_some_and(|mut log|note_upgrade(&mut log,id,pair,ready,Instant::now()))
}
fn resolve(original:&Lyrics,opt:Options,id:Option<&Recording>,q:&Queue,refresh:bool,foreground:bool,manual:bool,upgrade_only:bool)->Answer{
    let (from,to)=opt.pair(original).ok_or(Problem::Unsupported)?;let pair=(from,to);
    let stopped=||cancelled(q,0)||local_only()||original.local_file;
    let mut held_cache:Option<Success>=None;
    ordered(|step,previous|match step{
        Step::ReadyEdition=>Ok((!refresh).then(||id.and_then(|id|edition_hit(original,id,from,to)).map(|v|Success::full(Arc::new(v)))).flatten()),
        Step::VerifiedCache=>{
            if refresh||upgrade_only{return Ok(None);}
            let hit=machine_view(original,opt,id,false,|_,_,_|None).map(|(v,missing)|Success{view:Arc::new(v),missing});
            if hit.as_ref().is_some_and(|v|v.missing==0 && foreground && claim_upgrade(id,pair,&v.view)){
                held_cache=hit;Ok(None)
            }else{Ok(hit)}
        },
        Step::FindEdition=>Ok(if foreground{id.and_then(|id|fetch_edition(original,id,from,to,q,manual))}else{None}),
        Step::Local=>{
            if foreground&&!portable::preferred_available(pair){provision::ensure(pair,q,manual)?;}
            if (upgrade_only||held_cache.is_some()) && !portable::preferred_available(pair){return Ok(None);}
            if stopped(){return Err(Problem::Cancelled.into());}
            match portable::translate_with_policy(original,pair,q,foreground,manual){
                // A failed/partial preferred model cannot downgrade a complete
                // view already visible from an older source.
                Some(Ok(v)) if (upgrade_only||held_cache.is_some()) && (v.missing>0||!portable::preferred_view(pair,&v.view))=>Ok(None),
                Some(Ok(v))=>Ok(combine(original,to,previous,v)),Some(Err(e))=>Err(Failure{issue:e,provider:"Argos (local)",delay:None}),None=>Ok(None)
            }
        },
        Step::Anonymous=>{
            if held_cache.is_some(){return Ok(held_cache.take());}
            if upgrade_only||!foreground||!opt.online||!online_allowed(){return Ok(None);}
            let mut router=Router::new(q,true);
            let Some((mut view,missing))=machine_view_seed(original,opt,id,refresh,previous,TranslationEvidence::Approximate,|s,from,to|router.translate(s,from,to))else{
                return Err(Failure{issue:router.last,provider:router.last_name(),delay:router.blocked_for()});};
            let label=match (router.name(),previous.and_then(|p|p.view.translated_by)){("MyMemory",Some("Argos (local)"))=>"Argos + MyMemory",("MyMemory",Some("OPUS-MT (local)"))=>"OPUS-MT + MyMemory",(name,_)=>name};
            view.translated_by=Some(label);view.variant=format!("{label} · {} → {}",from.to_uppercase(),to.to_uppercase());
            Ok(combine(original,to,previous,Success{view:Arc::new(view),missing}))
        },
    },stopped)
}
// Do not accept changes that are only punctuation, letter case, or spacing
// as machine translation. URLs, numbers and identifiable mixed-case names
// can legitimately remain unchanged *alongside* translated content.
fn same_text(a:&str,b:&str)->bool{
    fn letters(s:&str)->impl Iterator<Item=char>+'_{s.chars().filter(|c|c.is_alphanumeric()).flat_map(char::to_lowercase)}
    letters(a).eq(letters(b))
}
fn neutral_literal(s:&str)->bool{
    let s=s.trim();if !s.chars().any(|c|c.is_alphabetic()){return true;}
    if s.len()>120||s.chars().any(char::is_whitespace){return false;}
    s.starts_with("https://")||s.starts_with("http://")||s.starts_with('@')||
        (s.is_ascii()&&s.bytes().all(|c|c.is_ascii_alphanumeric())&&s.as_bytes().windows(2).any(|p|p[0].is_ascii_lowercase()&&p[1].is_ascii_uppercase()))
}
// Narrow regression guard for an observed EN → ZH failure. A source that
// explicitly says not to open the door must not become an affirmative
// “open” instruction. This is not a general semantic/negation checker.
fn suspicious_open_polarity(source:&str,answer:&str,to:&str)->bool{
    if to!="zh" || !(answer.contains("打开")||answer.contains("打開")||answer.contains("开启")||answer.contains("開啟")){return false;}
    if answer.chars().any(|c|"不无無没沒勿莫别別非未免禁拒忌防止甭休难難".contains(c)){return false;}
    let all=source.chars().filter(|c|c.is_alphabetic()).count();
    let latin=source.chars().filter(|c|c.is_ascii_alphabetic()).count();if all==0||latin*10<all*9{return false;}
    let normalized=source.to_ascii_lowercase().replace('’',"'");
    let w:Vec<_>=normalized.split(|c:char|!c.is_ascii_alphabetic()&&c!='\'').filter(|s|!s.is_empty()).collect();
    w.windows(2).any(|s|matches!(s[0],"not"|"never"|"don't"|"doesn't"|"didn't"|"won't"|"can't"|"cannot") && matches!(s[1],"open"|"opens"))
}
fn translated_row_ok(source:&str,target:&str,to:&str)->bool{
    let target=target.trim(); if target.is_empty()||target.len()>64*1024||target.chars().any(char::is_control){return false;}
    if same_text(source,target){return neutral_literal(source);}
    if source.chars().any(char::is_alphabetic)&&!target.chars().any(char::is_alphabetic){return false;}
    !suspicious_open_polarity(source,target,to) && target.chars().any(char::is_alphanumeric) && plausible(target,to)
}
fn plausible(text:&str,to:&str)->bool{
    let letters=text.chars().filter(|c|c.is_alphabetic()).count();if letters==0{return true;}
    let n=text.chars().filter(|&c|match to{
        "ru"|"uk"=>('Ѐ'..='ӿ').contains(&c),"ja"=>('ぁ'..='ヿ').contains(&c)||('㐀'..='鿿').contains(&c),
        "zh"=>('㐀'..='鿿').contains(&c),_=>c.is_ascii_alphabetic()||('À'..='ɏ').contains(&c),
    }).count();
    n>0 && n.saturating_mul(4)>=letters
}

// Keep repeated choruses and recently played songs in a bounded in-memory cache.
type Key = (&'static str, &'static str, u64, String);
static CACHE: Mutex<VecDeque<(Key, String)>> = Mutex::new(VecDeque::new());

#[cfg(test)]
fn translate(
    original: &Lyrics,
    opt: Options,
    get: impl FnMut(&str, &str, &str) -> Option<String>,
) -> Option<Lyrics> {
    machine(original, opt, None, get)
}

#[cfg(test)]
fn machine(original:&Lyrics,opt:Options,recording:Option<&Recording>,get:impl FnMut(&str,&str,&str)->Option<String>)->Option<Lyrics>{
    machine_view(original,opt,recording,false,get).and_then(|(v,n)|(n==0).then_some(v))
}

// Split on complete Unicode scalars, preferring word/punctuation boundaries.
// A 501-byte Japanese line is not a permanent failure for the entire track.
fn units(mut s:&str,limit:usize)->Vec<&str>{
    let mut out=Vec::new();
    while s.len()>limit {
        let mut end=limit;
        while !s.is_char_boundary(end){end-=1;}
        if let Some((i,c))=s[..end].char_indices().rev().find(|(i,c)|*i>=end/2 &&
            (c.is_whitespace() || matches!(c,','|'.'|';'|':'|'!'|'?'|'。'|'、'|'，'|'！'|'？'))) {
            end=i+c.len_utf8();
        }
        let part=s[..end].trim();
        if !part.is_empty(){out.push(part);}
        s=s[end..].trim_start();
    }
    if !s.trim().is_empty(){out.push(s.trim());}
    out
}

fn machine_view(
    original:&Lyrics,opt:Options,recording:Option<&Recording>,fresh:bool,
    get:impl FnMut(&str,&str,&str)->Option<String>,
)->Option<(Lyrics,usize)>{machine_view_seed(original,opt,recording,fresh,None,TranslationEvidence::Unknown,get)}
fn machine_view_seed(original:&Lyrics,opt:Options,recording:Option<&Recording>,fresh:bool,seed:Option<&Success>,new_evidence:TranslationEvidence,
    mut get:impl FnMut(&str,&str,&str)->Option<String>)->Option<(Lyrics,usize)>{
    let (from,to)=opt.pair(original)?;
    use std::hash::{Hash,Hasher};
    let mut context=std::collections::hash_map::DefaultHasher::new();
    recording.hash(&mut context);
    for line in &original.lines {line.text.trim().hash(&mut context);}
    let context=context.finish();
    let mut rows:HashMap<&str,String>=HashMap::new();
    let mut missing=Vec::new();
    let mut total=0usize;
    for (i,line) in original.lines.iter().enumerate() {
        let text=line.text.trim();
        if text.is_empty() || rows.contains_key(text){continue;}
        total=total.saturating_add(text.len());
        let hint=neutral_literal(text).then(||text.to_owned()).or_else(||seed.and_then(|s|s.view.lines.get(i)).filter(|row|translated_row_ok(text,&row.text,to)).map(|row|row.text.clone()));
        let hit=hint.or_else(||(!fresh).then(||CACHE.lock().ok()?.iter().rev()
            .find(|((f,t,h,s),_)|*f==from && *t==to && *h==context && s==text)
            .map(|(_,v)|v.clone())).flatten());
        if hit.is_none() && total<=128*1024 && text.len()<=16*1024 && !text.contains(['\n','\r']) {
            missing.push((i,text));
        }
        rows.insert(text,hit.unwrap_or_default());
    }
    let mut accepted_fresh=false;
    let mut start=0;
    while start<missing.len(){
        let mut batch=String::new();
        let mut n=0;
        for &(i,text) in &missing[start..]{
            if n>0 && (i!=missing[start+n-1].0+1 || original.lines[i].section!=original.lines[i-1].section
                || original.lines[i].at_ms.saturating_sub(original.lines[i-1].at_ms)>8000) {break;}
            if batch.len()+text.len()+usize::from(n>0)>500 {break;}
            if n>0{batch.push('\n');} batch.push_str(text); n+=1;
        }
        let report=if n==0 {
            n=1;
            let parts=units(missing[start].1,500);
            let translated:Option<Vec<_>>=parts.into_iter().map(|s|get(s,from,to)).collect();
            vec![translated.map(|v|v.join(if matches!(to,"zh"|"ja"){""}else{" "}))]
        } else {
            let block=get(&batch,from,to);
            let parsed:Vec<Option<String>>=block.as_deref().map(|s|s.lines().map(|v|Some(v.trim().to_owned())).collect()).unwrap_or_default();
            if parsed.len()==n {parsed}
            else if n>1 {missing[start..start+n].iter().map(|(_,s)|get(s,from,to)).collect()}
            else {vec![None]}
        };
        let mut cache=CACHE.lock().ok()?;
        for ((_,src),dst) in missing[start..start+n].iter().copied().zip(report){
            let Some(dst)=dst.filter(|s|translated_row_ok(src,s,to)) else{continue};
            if !same_text(&dst,src) {
                accepted_fresh=true;
                let k=(from,to,context,src.to_owned());
                cache.retain(|(old,_)|*old!=k);
                if cache.len()>=1200 {cache.pop_front();}
                cache.push_back((k,dst.clone()));
            }
            rows.insert(src,dst);
        }
        start+=n;
    }
    if !rows.iter().any(|(s,d)|!d.is_empty() && !same_text(s,d)){return None;}
    let mut result=original.clone();
    // Older per-row cache entries store text only. If the fallback did not
    // actually contribute an accepted row, a cache hit has unknown origin.
    result.translation_evidence=if accepted_fresh{new_evidence}else{TranslationEvidence::Unknown};
    result.translated_by=Some("Translation cache");
    result.variant=format!("{} → {}",from.to_uppercase(),to.to_uppercase());
    let mut incomplete=0;
    for line in &mut result.lines {
        if let Some(value)=rows.get(line.text.trim()) {
            if value.is_empty(){incomplete+=1;continue;}
            line.text=value.clone(); line.words.clear();line.word_ends.clear();line.estimated=estimate_tokens(&line.text);
        }
    }
    Some((result,incomplete))
}

#[cfg(test)]
thread_local! {
    // Provide an inert worker channel to exercise genuine refresh dispatch
    // and cancellation offline, without relaxing production network policy.
    static FIXTURE:std::cell::RefCell<Option<(Sender<bool>,Receiver<Answer>)>>=const{std::cell::RefCell::new(None)};
}
#[derive(Default)]
pub struct Translator {
    job: Option<(Arc<Lyrics>, Options, Arc<Queue>, Receiver<Answer>)>,
    delivered: Option<Arc<Lyrics>>,
    failed: bool,
    active: bool,
    manual: bool,
    deferred_upgrade:bool,
    missing: usize,
    retry: Option<Instant>,
    attempt: u8,
    eligible: bool,
    pub(super) recording: Option<Recording>,
    job_recording: Option<Recording>,
}

fn same_lines(a: &Lyrics, b: &Lyrics) -> bool {
    a.lines.len() == b.lines.len() && a.lines.iter().zip(&b.lines).all(|(l, r)| l.text == r.text)
}

fn retime(translated: &Lyrics, source: &Lyrics) -> Arc<Lyrics> {
    let mut result = translated.clone();
    for (line, current) in result.lines.iter_mut().zip(&source.lines) {
        line.at_ms = current.at_ms;
        line.end_ms = current.end_ms;
        line.section = current.section;
        line.chorus = current.chorus;
    }
    Arc::new(result)
}

// Partial machine translations belong to the existing per-line cache. Keep a
// separate bounded cache of *complete, successful* views. Thus a repeated
// song with a proper name or unchanged chorus needs no network round trip.
struct Complete {
    recording: Recording,
    pair: (&'static str, &'static str),
    source: Arc<Lyrics>,
    view: Arc<Lyrics>,
    bytes: usize,
}
static COMPLETE: Mutex<VecDeque<Complete>> = Mutex::new(VecDeque::new());

fn complete_view(recording: &Recording, pair: (&str, &str), original: &Arc<Lyrics>) -> Option<Arc<Lyrics>> {
    if original.local_file || local_only() { return None; }
    let previous = {
        let entries = COMPLETE.lock().ok()?;
        entries.iter().rev().find(|p| &p.recording == recording && p.pair == pair
            && (Arc::ptr_eq(&p.source, original) || same_lines(&p.source, original)))
            .map(|p| (p.source.clone(), p.view.clone()))?
    };
    Some(if Arc::ptr_eq(&previous.0, original) { previous.1 } else { retime(&previous.1, original) })
}

fn remember_complete(recording: Recording, pair: (&'static str, &'static str), source: &Arc<Lyrics>, view: &Arc<Lyrics>) {
    const BYTE_LIMIT: usize = 8 * 1024 * 1024;
    if source.local_file || local_only() || view.translated_by.is_none() || source.lines.len()!=view.lines.len()
        || source.lines.iter().zip(&view.lines).any(|(a,b)|!a.text.trim().is_empty()&&!translated_row_ok(&a.text,&b.text,pair.1))
        || source.lines.iter().zip(&view.lines).all(|(a,b)|same_text(&a.text,&b.text)) {
        return;
    }
    let bytes = cache_bytes(&Lookup::Synced(source.clone())) + cache_bytes(&Lookup::Synced(view.clone()))
        + recording.0.capacity() + recording.1.capacity()+recording.3.capacity();
    if bytes > BYTE_LIMIT { return; }
    if let Ok(mut entries) = COMPLETE.lock() {
        entries.retain(|p| p.recording != recording || p.pair != pair || !same_lines(&p.source, source));
        let mut size = bytes + entries.iter().map(|p| p.bytes).sum::<usize>();
        while entries.len() >= 16 || size > BYTE_LIMIT {
            if let Some(old) = entries.pop_front() { size -= old.bytes; } else { break; }
        }
        entries.push_back(Complete { recording, pair, source: source.clone(), view: view.clone(), bytes });
    }
}

// This queue belongs to one translation request. A skip may cancel it before
// its worker has even reached the debounce; pair the predicate and notification.
fn debounce_translation(q: &Queue, delay: Duration) {
    let guard = q.pending.lock().unwrap_or_else(|e| e.into_inner());
    let _wait = q.wake.wait_timeout_while(guard, delay, |_| !cancelled(q, 0))
        .unwrap_or_else(|e| e.into_inner());
}
fn stop_translation_queue(q: &Queue) {
    let _send = SEND_GATE.lock().unwrap_or_else(|e| e.into_inner());
    let _wait = q.pending.lock().unwrap_or_else(|e| e.into_inner());
    q.stopped.store(true, Ordering::Release);
    q.wake.notify_all();
}

impl Drop for Translator {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Translator {
    pub fn clear(&mut self) {
        self.failed = false;
        self.retry = None;
        self.attempt = 0;
        self.eligible = false;
        self.active=false; self.manual=false;self.deferred_upgrade=false; self.missing=0; self.job_recording=None;
        self.delivered = None;
        if let Some((_, _, queue, _)) = self.job.take() {
            stop_translation_queue(&queue);
        }
    }

    pub(super) fn matches(&self, original: &Arc<Lyrics>, opt: Options) -> bool {
        !local_only()
            && !original.local_file
            && opt.mode != 0
            && self.job.as_ref().is_some_and(|(input, opts, _, _)| {
                *opts == opt.effective() && (Arc::ptr_eq(input, original) || same_lines(input, original))
            })
    }

    // Do not drain the result on a queue probe. The receiver moves to the
    // foreground only after the actual track and its duration are confirmed.
    pub(super) fn prefetch(&mut self, original: &Arc<Lyrics>, opt: Options) {
        if !self.matches(original, opt) {
            self.clear();
            self.start(original, opt, true,false);
        }
    }

    #[cfg(test)]
    pub(super) fn wait_for_worker(&self) {
        let q = &self.job.as_ref().unwrap().2;
        let deadline = Instant::now() + Duration::from_secs(3);
        while Arc::strong_count(q) > 1 {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn start(&mut self, original: &Arc<Lyrics>, opt: Options, ahead: bool, manual: bool) {
        let opt=opt.effective();
        let refresh=manual && self.delivered.is_some() && self.missing==0;
        if opt.mode == 0 || local_only() || original.local_file {
            if !ahead{health(Health::Key(if opt.mode==0{"Перевод выключен"}else{"Перевод выключен для локального текста"}));}
            return;
        }
        let queue = Arc::new(Queue::auxiliary());
        let (tx, rx) = channel();
        let original = original.clone();
        let pair = opt.pair(&original);
        self.eligible = pair.is_some();
        let Some(pair) = pair else {
            self.failed = true;
            if !ahead {health(Health::Key("Перевод не нужен или исходный язык не выбран в настройках"));}
            self.job = Some((original, opt, queue, rx));
            return;
        };
        // A speculative queue probe must not start a first-use download or
        // submit these rows to another service while provisioning is pending.
        if !ahead{provision::focus(pair);}
        let recording = if ahead {
            self.recording.clone()
        } else {
            crate::requested_track().map(|t|Recording::from_track(&t))
        };
        self.job_recording=recording.clone();
        self.deferred_upgrade=ahead && routes::Route::parse(pair).is_some_and(|r|r.specialized());
        let mut upgrade_only=false;
        if let Some(hit) = (!refresh).then(||recording.as_ref().and_then(|id|
            edition_hit(&original,id,pair.0,pair.1).map(|v|Success::full(Arc::new(v)).for_target(&original,pair.1).view)
                .or_else(||complete_view(id,pair,&original)))).flatten() {
            self.delivered=Some(hit.clone());self.missing=0;
            // Make the existing complete translation available immediately.
            // Only a real foreground recording may prepare its model upgrade.
            upgrade_only=!ahead && claim_upgrade(recording.as_ref(),pair,&hit);
            if !upgrade_only {let _=tx.send(Ok(Success::full(hit)));self.job=Some((original,opt,queue,rx));return;}
        }
        if ahead && provision::skip_prefetch(pair){return;}
        self.active=true;
        if !ahead{health(Health::Key("Перевод: идёт поиск"));}
        #[cfg(test)]
        if let Some((started,fixture))=FIXTURE.with(|v|v.borrow_mut().take()) {
            let _=started.send(refresh);
            self.job=Some((original,opt,queue,fixture));
            return;
        }
        let task = original.clone();
        let q = queue.clone();
        let _ = std::thread::Builder::new()
            .name("lyrics-translation".into())
            .spawn(move || {
                // Debounce provisional live editions, not a confirmed queue probe.
                if !ahead && !manual {
                    debounce_translation(&q, Duration::from_millis(450));
                }
                if cancelled(&q, 0) || local_only() {
                    return;
                }
                let init = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
                let result = resolve(&task,opt,recording.as_ref(),&q,refresh,!ahead,manual,upgrade_only).map(|view|view.for_target(&task,pair.1));
                if !cancelled(&q,0) && !local_only() {
                    if let (Ok(ready),Some(id))=(&result,recording) {
                        if ready.missing==0{remember_complete(id,pair,&task,&ready.view);}
                    }
                    let _=tx.send(result);
                }
                if init {
                    unsafe { RoUninitialize() }
                }
            });
        // A failed spawn drops its sender: poll shows the normal retry state.
        self.job = Some((original, opt, queue, rx));
    }

    pub fn view(&self, original: Lookup, opt: Options) -> Lookup {
        if let Lookup::Synced(ref source) = original {
            if self.matches(source, opt) {
                if let Some(result) = &self.delivered {
                    return Lookup::Synced(if Arc::ptr_eq(source, &self.job.as_ref().unwrap().0) {
                        result.clone()
                    } else {
                        retime(result, source)
                    });
                }
            }
        }
        original
    }
    pub fn status(&self, source: &Arc<Lyrics>, opt: Options) -> Option<bool> {
        (self.eligible && self.matches(source, opt)).then_some(self.failed)
    }
    #[cfg(test)]
    pub(crate) fn fixture_hover(source:Arc<Lyrics>,opt:Options,view:Option<Arc<Lyrics>>,active:bool,missing:usize)->Self{
        let(_tx,rx)=channel();
        let mut state=Self::default();
        state.job=Some((source,opt,Arc::new(Queue::auxiliary()),rx));
        state.eligible=true;state.failed=!active&&(view.is_none()||missing>0);
        state.active=active;state.delivered=view;state.missing=missing;state
    }
    pub(crate) fn result_details(&self,source:&Arc<Lyrics>,opt:Options)->Option<(bool,Option<(TranslationEvidence,usize)>)>{
        self.status(source,opt)?;
        Some((self.active,self.delivered.as_ref().map(|view|(view.translation_evidence,self.missing))))
    }
    pub fn badge(&self, source: &Arc<Lyrics>, opt: Options) -> Option<u8> {
        self.status(source,opt).map(|failed| {
            if self.active {0} else if self.delivered.is_some() && self.missing==0{1}else if failed{2}else{0}
        })
    }

    /// The badge issues one real refresh for this recording, including when a
    /// translation is already visible. The language selector is independent.
    pub fn retry_translation(&mut self,source:&Arc<Lyrics>,opt:Options)->bool {
        if self.job.is_none() && !local_only() && !source.local_file && opt.pair(source).is_some(){
            // The UI can inherit a current view when another display is attached.
            // Start the foreground worker if that view has no live job yet.
            self.attempt=3; self.start(source,opt,false,true); return self.job.is_some();
        }
        if !matches!(self.badge(source,opt),Some(1|2)) || self.manual {return false;}
        self.manual=true; self.attempt=3;
        self.retry=Some(Instant::now()); // providers, not the entire job, own their cooldowns
        true
    }

    pub fn poll(&mut self,current:Option<&Lookup>,opt:Options)->Option<Lookup>{
        let Some(Lookup::Synced(original))=current else {self.clear();return None;};
        // The usual track-change path cancels the worker. Check the confirmed
        // recording as well: two songs can have byte-identical short choruses.
        let matched=self.matches(original,opt) && self.job_recording.as_ref().is_none_or(|id|
            crate::requested_track().is_none_or(|t|t.duration_s.abs_diff(id.2)<=2 && (id.3.is_empty()||t.album.trim().is_empty()||norm(&t.album)==id.3) &&
                (norm(&t.title)==id.1 || lyricsfile::same_title(&t.title,&id.1)) &&
                (norm(&t.artist)==id.0 || lyricsfile::same_artist(&t.artist,&id.0))));
        let mut redraw=false;
        if matched && self.retry.is_some_and(|at|Instant::now()>=at) {
            self.retry=None;
            let manual=self.manual;
            self.manual=false; self.failed=false; self.job=None;
            self.start(original,opt,false,manual);
            self.attempt=self.attempt.saturating_add(1); redraw=true;
        } else if !matched {
            redraw=self.job.is_some();self.clear();self.start(original,opt,false,false);redraw|=self.delivered.is_some();
        }
        let Some((input,_,_,rx))=self.job.as_mut() else {return redraw.then(||Lookup::Synced(original.clone()));};
        let changed=!Arc::ptr_eq(input,original);
        if changed{*input=original.clone();}
        let reply=match rx.try_recv(){
            Ok(answer)=>Some(answer),
            Err(std::sync::mpsc::TryRecvError::Disconnected) if !self.failed && (self.active || self.delivered.is_none())=>Some(Err(Problem::Unavailable.into())),
            _=>None,
        };
        if let Some(reply)=reply {
            self.active=false; self.manual=false; self.retry=None; redraw=true;
            let mut wait=Duration::ZERO;
            match reply {
                Ok(ready)=>{
                    // A partial refresh cannot replace a more complete prior translation.
                    if self.delivered.is_none() || ready.missing<=self.missing {
                        self.missing=ready.missing;
                        self.delivered=Some(retime(&ready.view,original));
                    }
                    self.failed=self.missing>0;
                    if self.failed && opt.online && online_allowed(){wait=Site::MyMemory.cooldown().unwrap_or_default();}
                    let name=self.delivered.as_ref().and_then(|v|v.translated_by).unwrap_or("Перевод");
                    health(if self.missing==0 {Health::Ready(name)} else {
                        Health::Partial{name,missing:self.missing,minutes:wait.as_secs().div_ceil(60)}
                    });
                }
                Err(problem)=>{
                    self.failed=true;
                    wait=problem.delay.unwrap_or_default();
                    health(Health::Error{who:problem.provider,issue:problem.issue,minutes:wait.as_secs().div_ceil(60),kept:self.delivered.is_some()});
                    log(&format!("translation / {}: {}",problem.provider,problem.issue.label()));
                }
            }
            if self.failed && self.eligible && self.attempt<3 {
                // A cooled provider will be skipped on later attempts; peers remain available.
                self.retry=Instant::now().checked_add(wait.max(Duration::from_secs([10,30,90][self.attempt as usize])));
            }
        }
        // An ahead job can prepare rows but may not download models. Once a
        // real player confirms this song, give a cached fallback the same
        // foreground upgrade opportunity as a normal A → B → A replay.
        if self.deferred_upgrade && !self.active && matched && crate::requested_track().is_some(){
            self.deferred_upgrade=false;
            if self.retry.is_none() && self.delivered.as_ref().is_some_and(|v|opt.pair(original).is_some_and(|p|upgrade_candidate(p,v))){self.retry=Some(Instant::now());}
        }
        if changed {
            if let Some(v)=&self.delivered{self.delivered=Some(retime(v,original));redraw=true;}
        }
        redraw.then(||Lookup::Synced(self.delivered.clone().unwrap_or_else(||original.clone())))
    }
}

#[cfg(test)]
pub(super) fn seed_test_translation(
    source: &Lyrics,
    opt: Options,
    translated: &str,
    id: &Recording,
) {
    machine(source, opt, Some(id), |_, _, _| {
        Some(translated.to_string())
    })
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_translation_skips_debounce_even_if_worker_started_late() {
        let q = Queue::auxiliary();
        stop_translation_queue(&q);
        let at = Instant::now();
        debounce_translation(&q, Duration::from_secs(10));
        assert!(at.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn cancelled_translation_wakes_an_existing_debounce() {
        let q = Arc::new(Queue::auxiliary());
        let target = q.clone();
        let (entered, ready) = channel();
        let (sent, received) = channel();
        let t = std::thread::spawn(move || {
            entered.send(()).unwrap();
            debounce_translation(&target, Duration::from_secs(10));
            sent.send(cancelled(&target, 0)).unwrap();
        });
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        stop_translation_queue(&q);
        assert!(received.recv_timeout(Duration::from_secs(2)).unwrap());
        t.join().unwrap();
    }

    #[test]
    fn live_translation_retains_debounce() {
        let q = Queue::auxiliary();
        let at = Instant::now();
        let delay = Duration::from_millis(15);
        debounce_translation(&q, delay);
        assert!(at.elapsed() >= delay && !cancelled(&q, 0));
    }

    // WinRT factories can outlive a libtest worker thread. Every test using
    // those factories must initialize its own apartment and balance that call.
    struct WinRtTestApartment;
    impl WinRtTestApartment {
        fn init() -> Self {
            // windows-core keeps process-wide agile activation-factory pointers.
            // Hold one test-process MTA reference while they can remain cached;
            // a per-worker apartment alone can unload their shared apartment.
            // Like windows-core fallback activation, the process owns this cookie
            // until exit. Thread-specific RoInitialize calls remain balanced.
            static TEST_PROCESS_MTA: std::sync::Once = std::sync::Once::new();
            TEST_PROCESS_MTA.call_once(|| {
                let cookie = unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() }
                    .expect("keep the test-process MTA alive");
                assert!(!cookie.is_invalid());
            });
            unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
                .expect("initialize WinRT for this test thread");
            Self
        }
    }
    impl Drop for WinRtTestApartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() };
        }
    }

    #[test]
    fn preferred_machine_upgrade_coalesces_but_a_human_or_a_changed_model_never_gets_stuck(){
        let id=Recording::new("fixture","cold upgrade",88);let pair=("en","zh");let now=Instant::now();let mut log=VecDeque::new();
        assert!(note_upgrade(&mut log,&id,pair,false,now));assert!(!note_upgrade(&mut log,&id,pair,false,now));
        assert!(note_upgrade(&mut log,&id,pair,true,now));assert!(!note_upgrade(&mut log,&id,pair,true,now));
        assert!(note_upgrade(&mut log,&id,pair,true,now+Duration::from_secs(1801)));
        let mut human=parse_lrc("[00:02]这是一扇蓝色的窗户");human.translated_by=Some("LRCLIB");assert!(!upgrade_candidate(pair,&human));
    }
    #[test]
    fn automatic_target_follows_application_language_but_keeps_all_legacy_choices(){
        assert_eq!(Options::default().target,FOLLOW_APP);assert_eq!(Options::default().mode,0);assert!(Options::default().online);
        assert_eq!(saved_target(None),FOLLOW_APP);assert_eq!(saved_target(Some(7)),FOLLOW_APP);
        assert_eq!(&TARGET_NAMES[..NAMES.len()],NAMES);assert_eq!(&TARGET_IDS[..IDS.len()],IDS);
        for (ui,to) in [(1,1),(2,0),(3,4),(4,3),(5,5),(6,6),(8,8),(9,9)]{
            assert_eq!(target_for_app(FOLLOW_APP,ui),to);for &id in IDS{assert_eq!(target_for_app(saved_target(Some(id)),ui),id);}
        }
        assert_eq!(target_for_app(FOLLOW_APP,0),target_for_app(FOLLOW_APP,crate::loc::resolve(0)));
    }
    #[test]
    fn source_decision_stops_at_exact_edition_then_cache_then_local_before_anonymous(){
        let v=Arc::new(parse_lrc("[00:01]Пример"));
        let steps=[Step::ReadyEdition,Step::VerifiedCache,Step::FindEdition,Step::Local,Step::Anonymous];
        for (index,wanted) in steps.into_iter().enumerate(){
            let mut visit=Vec::new();let win=ordered(|step,_|{visit.push(step);
                Ok((step==wanted).then(||Success::full(v.clone())))},||false).unwrap();
            assert_eq!(visit,steps[..=index]);assert!(Arc::ptr_eq(&win.view,&v));
        }
        let mut visit=Vec::new();let partial=ordered(|step,_|{visit.push(step);match step{
            Step::Local=>Ok(Some(Success{view:v.clone(),missing:1})),Step::Anonymous=>Err(Problem::Quota.into()),_=>Ok(None)}},||false).unwrap();
        assert_eq!(partial.missing,1);assert_eq!(visit,steps);
        let seen=std::cell::Cell::new(0);assert_eq!(ordered(|_,_|{seen.set(seen.get()+1);Ok(None)},||seen.get()>=2).unwrap_err().issue,Problem::Cancelled);
        assert_eq!(seen.get(),2);
    }
    #[test]
    fn exact_tagged_verified_edition_wins_without_machine_or_remote_call(){
        let _apartment = WinRtTestApartment::init();
        let q=Queue::auxiliary();
        let source=parse_lrc("[00:01]The blue window is open today\n[00:04]The little bird sits by the river");
        let track=Track{title:"Edition proof V5".into(),artist:"Fixture band".into(),duration_s:197,album:String::new(),priority:0,original_only:true,precise:false};
        let body=r#"[{"trackName":"Edition proof V5 (Russian Translation)","artistName":"Fixture band","duration":197,"syncedLyrics":"[00:01]Голубое окно сегодня открыто\n[00:04]Маленькая птица сидит у речки"}]"#;
        let records=JsonArray::Parse(&HSTRING::from(body)).unwrap();collect_editions(&track,&records);
        let id=Recording::new(&track.artist,&track.title,track.duration_s);let opt=Options{mode:1,target:0,online:false,..Default::default()};
        let answer=resolve(&source,opt,Some(&id),&q,false,false,false,false).unwrap();assert_eq!(answer.missing,0);assert_eq!(answer.view.translated_by,Some("LRCLIB"));
        assert_eq!(answer.view.lines[0].text,"Голубое окно сегодня открыто");assert_eq!(source.lines[0].text,"The blue window is open today");
        let mut private=source.clone();private.local_file=true;assert!(resolve(&private,opt,Some(&id),&q,false,true,false,false).is_err());
        let mut other=source.clone();other.alternate_edition=true;assert!(opt.pair(&other).is_none());
        other.alternate_edition=false;other.translated_by=Some("previous");assert!(opt.pair(&other).is_none());
    }
    #[test]
    fn echo_wrong_script_and_observed_negation_flip_do_not_become_a_successful_chinese_row(){
        assert!(!translated_row_ok("Keep the door closed.","KEEP THE DOOR CLOSED!","zh"));
        assert!(!translated_row_ok("Go!","OK!","zh"));assert!(!translated_row_ok("The sky is blue.","42","zh"));
        assert!(!translated_row_ok("Please do not open the door.","请打开门。","zh"));
        assert!(translated_row_ok("Please do not open the door.","请不要打开门。","zh"));
        assert!(translated_row_ok("Do not open the door.","禁止打开门。","zh"));
        assert!(!suspicious_open_polarity("今天写这首歌曲时，我想起了这些话：do not open it", "打开这本书。", "zh"));
        assert!(translated_row_ok("The door stays closed.","门保持关闭。","zh"));assert!(translated_row_ok("WaveBar","WaveBar","zh"));
        assert!(!translated_row_ok("A full sentence in English","Another entirely English sentence 我","zh"));
    }
    #[test]
    fn cached_and_local_partial_rows_are_never_sent_to_the_anonymous_fallback_again(){
        let original=parse_lrc("[00:01]The blue window is open today\n[00:15]The fresh snow covers the road\n[00:30]The quiet river reaches the sea");
        let opt=Options{mode:1,target:0,online:true,..Default::default()};let mut a=original.clone();a.lines[0].text="Голубое окно сегодня открыто".into();a.translated_by=Some("Translation cache");
        let mut b=original.clone();b.lines[1].text="Свежий снег покрывает дорогу".into();b.translated_by=Some("Argos (local)");
        let cached=Success{view:Arc::new(a),missing:2};let local=Success::full(Arc::new(b)); // false self-reported full
        let seed=combine(&original,"ru",Some(&cached),local).unwrap();assert_eq!(seed.missing,1);
        let id=Recording::new("synthetic","v5-only-last-gap",111);let mut calls=Vec::new();
        let (ready,m)=machine_view_seed(&original,opt,Some(&id),true,Some(&seed),TranslationEvidence::Approximate,|s,_,_|{calls.push(s.to_string());Some("Тихая река течёт в море".into())}).unwrap();
        assert_eq!(calls,["The quiet river reaches the sea"]);assert_eq!(m,0);assert_eq!(ready.lines[0].text,"Голубое окно сегодня открыто");
        assert_eq!(ready.lines[1].text,"Свежий снег покрывает дорогу");assert_eq!(ready.lines[2].at_ms,30_000);
        assert_eq!(original.lines[2].text,"The quiet river reaches the sea");
    }
    #[test]
    fn chinese_target_is_simplified_locally_without_changing_original_or_other_targets(){
        let zh=IDS.iter().position(|&id|CODES[id as usize]=="zh").unwrap();
        assert_eq!(NAMES[zh],"简体中文");
        assert_eq!(simplified_chinese("這臺電腦連接網絡").as_deref(),Some("这台电脑连接网络"));
        let src=parse_lrc("[00:01]An example.\n[00:03]獨立的原文");
        let mut zh=parse_lrc("[00:01]這臺電腦\n[00:03]獨立的原文");zh.translated_by=Some("test");
        let shown=Success{view:Arc::new(zh),missing:1};
        let original_view=shown.clone().for_target(&src,"fr");
        assert_eq!(original_view.view.lines[0].text,"這臺電腦");
        let normalized=shown.for_target(&src,"zh");
        assert_eq!(normalized.view.lines[0].text,"这台电脑");
        assert_eq!(normalized.view.lines[1].text,"獨立的原文");
        assert_eq!(src.lines[1].text,"獨立的原文");
    }
    #[test]
    fn translation_keeps_context_without_joining_separate_verses() {
        let options = Options {
            mode: 1,
            target: 0,
            sources: 0, online:true,
        };
        let original=parse_lrc("[00:01]We take the road across the valley\n[00:04]And watch the river rise\n[00:06]We take the road across the valley\n[00:08]The morning light is fading");
        let mut batches = Vec::new();
        translate(&original, options, |s, _, _| {
            batches.push(s.to_string());
            Some(s.lines().map(|_| "Строка").collect::<Vec<_>>().join("\n"))
        })
        .unwrap();
        assert_eq!(
            batches,
            [
                "We take the road across the valley\nAnd watch the river rise",
                "The morning light is fading"
            ]
        );
        let other = parse_lrc(
            "[00:01]We take the road across the valley\n[00:04]Another chapter begins today",
        );
        let fresh = translate(&other, options, |s, _, _| {
            assert!(s.starts_with("We take"));
            Some("Мы идём по дороге через долину\nСегодня начинается новая глава".into())
        })
        .unwrap();
        assert_eq!(fresh.line_at(1000), Some("Мы идём по дороге через долину"));
    }

    #[test]
    fn translation_source_filter_retiming_and_privacy() {
        let mut opt = Options {
            mode: 2,
            target: 0,
            sources: 6, online:true,
        };
        let en=parse_lrc("[00:01.00]<00:01.00>The garden <00:02.00>is quiet\n[00:04.00]I can see the flowers\n[00:07.00]The garden is quiet");
        let ja = parse_lrc("[00:01.00]あしたの朝は海へ行こう");
        let de = parse_lrc("[00:01.00]Wir sehen den schönen Garten und die Blumen vor dem Haus");
        assert_eq!(opt.pair(&en), Some(("en", "ru")));
        assert_eq!(opt.pair(&ja), Some(("ja", "ru")));
        assert_eq!(opt.pair(&de), None);
        let output =
            translate(&en, opt, |_, _, _| Some("В саду тихо\nЯ вижу цветы".into())).unwrap();
        assert_eq!(output.line_at(1200), Some("В саду тихо"));
        assert_eq!(output.lines[1].at_ms, 4000);
        assert_eq!(output.lines[2].text, output.lines[0].text);
        assert!(!output.has_words());
        assert!(en.has_words());
        opt.mode = 1;
        assert_eq!(opt.pair(&de), Some(("de", "ru")));
        opt.target = 1;
        assert_eq!(opt.pair(&en), None);
        let mut local = ja.clone();
        local.local_file = true;
        assert!(translate(&local, opt, |_, _, _| panic!()).is_none());
        assert!(translate(&ja, Options::default(), |_, _, _| panic!()).is_none());
        assert!(translate(&ja, opt, |_, _, _| None).is_none());
    }
    #[test]
    fn language_filter_uses_original_instead_of_a_second_translation() {
        let _apartment = WinRtTestApartment::init();
        let mut track = Track {
            title: "青い空".into(),
            artist: "Example".into(),
            album: "Album".into(),
            duration_s: 180,
            priority: 1,
            original_only: true,
            precise: false,
        };
        let body = r#"[{"id":123,"trackName":"青い空 (English Translation)","artistName":"Example","duration":180,"syncedLyrics":"[00:01]Blue sky"},{"id":124,"trackName":"青い空","artistName":"Example","duration":180,"syncedLyrics":"[00:01]青い空の下で"}]"#;
        for (original_only, want) in [(true, "青い空の下で"), (false, "Blue sky")] {
            track.original_only = original_only;
            let mut result = Lookup::NotFound;
            consider_results(&mut result, &track, body, &mut Default::default());
            let Lookup::Synced(lyrics) = result else {
                panic!()
            };
            assert_eq!(lyrics.line_at(1000), Some(want));
        }
    }
    #[test]
    fn prepared_translation_checks_every_timestamp_and_recording() {
        let _apartment = WinRtTestApartment::init();
        let t = Track {
            title: "Test".into(),
            artist: "Test Band".into(),
            album: String::new(),
            duration_s: 120,
            priority: 0,
            original_only: true,
            precise: true,
        };
        let body = r#"[{"trackName":"Test (Russian Translation)","artistName":"Test Band","duration":120,"syncedLyrics":"[00:01]Над городом светит солнце\n[00:04]И поют птицы в саду"}]"#;
        consider_results(&mut Lookup::NotFound, &t, body, &mut Default::default());
        let source = parse_lrc(
            "[00:01]The sun shines over the city\n[00:04]And the birds sing in the garden",
        );
        let id = Recording::new(&t.artist, &t.title, 120);
        let candidate = EDITIONS
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _, _)| *k == id)
            .unwrap()
            .2
            .clone();
        let result = aligned(&source, &candidate, "en", "ru").unwrap();
        assert_eq!(result.translated_by, Some("LRCLIB"));
        let mut bad = candidate.clone();
        bad.lines[1].at_ms += 901;
        assert!(aligned(&source, &bad, "en", "ru").is_none());
        bad.lines.pop();
        assert!(aligned(&source, &bad, "en", "ru").is_none());
    }
    #[test]
    fn unchanged_hook_does_not_block_the_verse(){
        let opt=Options{mode:1,target:0,sources:0, online:true};
        let src=parse_lrc("[00:01]The leaves are falling from the trees\n[00:20]WaveBar");
        let ready=translate(&src,opt,|s,_,_|Some(if s=="WaveBar"{s}else{"С деревьев падают листья"}.to_owned())).unwrap();
        assert_eq!(ready.line_at(1000),Some("С деревьев падают листья"));
        assert_eq!(ready.line_at(20000),Some("WaveBar"));
    }

    #[test]
    fn completed_song_with_unchanged_hook_survives_a_b_a_without_a_worker() {
        let a = Recording::new("card cache fixtures", "return to A", 122);
        let b = Recording::new("card cache fixtures", "intervening B", 122);
        let opt = Options { mode: 1, target: 0, sources: 0, online:true};
        let src = Arc::new(parse_lrc("[00:01]明日は光る海のそばまで歩こう\n[00:20]WaveBar"));
        let pair = opt.pair(&src).unwrap();
        let view = Arc::new(machine(&src, opt, Some(&a), |s,_,_|
            Some(if s=="WaveBar" { s } else { "Завтра пойдём к морю" }.to_owned())).unwrap());
        remember_complete(a.clone(), pair, &src, &view);
        // Same rows in a different recording/target or an edited line are not hits.
        remember_complete(b.clone(), pair, &src, &src); // not a successful translation
        assert!(complete_view(&b, pair, &src).is_none());
        assert!(complete_view(&a, ("ja","en"), &src).is_none());
        let edited = Arc::new(parse_lrc("[00:01]別の歌詞です\n[00:20]WaveBar"));
        assert!(complete_view(&a, pair, &edited).is_none());
        let mut local = (*src).clone();
        local.local_file = true;
        assert!(complete_view(&a, pair, &Arc::new(local)).is_none());
        let adjusted = Arc::new(parse_lrc("[00:02]明日は光る海のそばまで歩こう\n[00:21]WaveBar"));
        let mut t = Translator::default();
        t.recording = Some(a);
        t.prefetch(&adjusted, opt);
        // No worker owns a queue reference; the completed result was available synchronously.
        assert_eq!(Arc::strong_count(&t.job.as_ref().unwrap().2), 1);
        assert_eq!(t.badge(&adjusted, opt), Some(1));
        let lookup = Lookup::Synced(adjusted);
        let Some(Lookup::Synced(result)) = t.poll(Some(&lookup),opt) else { panic!("cache miss") };
        assert_eq!(result.line_at(2000), Some("Завтра пойдём к морю"));
        assert_eq!(result.line_at(21000), Some("WaveBar"));
        assert_eq!(result.lines[0].at_ms, 2000);
        assert!(!result.has_words());
    }

    #[test]
    fn translation_retry_coalesces_and_never_resets_other_tracks_or_options() {
        let src = Arc::new(parse_lrc("[00:01]雨の街を静かに歩こう"));
        let other = Arc::new(parse_lrc("[00:01]別の曲の全く違う歌詞"));
        let opt = Options { mode:1, target:0, sources:0, online:true};
        let (tx,rx) = channel();
        let mut t = Translator::default();
        t.eligible=true;
        t.job=Some((src.clone(),opt,Arc::new(Queue::auxiliary()),rx));
        assert_eq!(t.badge(&src,opt),Some(0));
        assert!(!t.retry_translation(&src,opt));
        drop(tx);
        let current=Lookup::Synced(src.clone());
        assert!(t.poll(Some(&current),opt).is_some());
        assert_eq!(t.badge(&src,opt),Some(2));
        assert!(!t.retry_translation(&other,opt));
        assert!(!t.retry_translation(&src,Options { target:1,..opt }));
        assert!(t.retry_translation(&src,opt));
        assert!(!t.retry_translation(&src,opt)); // even when a host cooldown defers dispatch
        assert_eq!(t.attempt,3);
        assert!(t.retry.is_some());
        assert!(matches!(t.view(current,opt),Lookup::Synced(l) if Arc::ptr_eq(&l,&src)));
        t.clear(); // test stops before the provider worker is launched
        assert_eq!(t.badge(&src,opt),None);
    }

    #[test]
    fn manual_refresh_keeps_valid_view_until_real_worker_finishes_and_rejects_stale_answers(){
        let src=Arc::new(parse_lrc("[00:01]静かな夕暮れの道を歩いています"));
        let opt=Options{mode:1,target:0,sources:0, online:true};
        let mut old=parse_lrc("[00:01]Старый проверенный перевод"); old.translated_by=Some("test");
        let old=Arc::new(old); let current=Lookup::Synced(src.clone());
        let mut t=Translator::default();
        let (_old_tx,old_rx)=channel();
        t.job=Some((src.clone(),opt,Arc::new(Queue::auxiliary()),old_rx));t.eligible=true;t.delivered=Some(old.clone());
        assert_eq!(t.badge(&src,opt),Some(1));
        let (worker,rx)=channel(); let (started,dispatched)=channel();
        FIXTURE.with(|v|*v.borrow_mut()=Some((started,rx)));
        assert!(t.retry_translation(&src,opt));
        assert!(!t.retry_translation(&src,opt));
        let Some(Lookup::Synced(kept))=t.poll(Some(&current),opt) else{panic!("no refresh")};
        assert!(dispatched.try_recv().unwrap(),"a ready click bypasses the complete cache");
        assert!(Arc::ptr_eq(&old,&kept)); assert_eq!(t.badge(&src,opt),Some(0));
        assert!(!t.retry_translation(&src,opt));
        worker.send(Err(Problem::Quota.into())).unwrap();
        let Some(Lookup::Synced(kept))=t.poll(Some(&current),opt) else{panic!("old translation lost")};
        assert!(Arc::ptr_eq(&old,&kept)); assert_eq!(t.badge(&src,opt),Some(1));
        // A disabled/changed language cannot install an earlier provider reply.
        worker.send(Ok(Success::full(Arc::new(parse_lrc("[00:01]Stale result"))))).unwrap();
        assert!(matches!(t.poll(Some(&current),Options::default()),Some(Lookup::Synced(l)) if Arc::ptr_eq(&l,&src)));
        assert!(t.job.is_none());
    }
    #[test]
    fn long_unicode_rows_are_split_safely_and_partial_progress_can_resume(){
        let sentence="静かな森を歩いています。".repeat(90);
        let chunks=units(&sentence,500);
        assert!(chunks.len()>1 && chunks.iter().all(|c|c.len()<=500));
        assert_eq!(chunks.join(""),sentence);
        let opt=Options{mode:1,target:0,sources:0, online:true};
        let src=parse_lrc(&format!("[00:01]{sentence}\n[00:20]翌朝の空を眺めます"));
        let id=Recording::new("fixture","Unicode partial v3",120);
        let (partial,n)=machine_view(&src,opt,Some(&id),false,|s,_,_|{
            assert!(s.len()<=500);(!s.starts_with('翌')).then_some("Идём через тихий лес".into())
        }).unwrap();
        assert_eq!(n,1);
        assert!(partial.line_at(1000).unwrap().contains("через тихий лес"));
        let (ready,n)=machine_view(&src,opt,Some(&id),false,|s,_,_| {
            assert!(s.starts_with('翌'),"a translated line was sent twice"); Some("Смотрю на утреннее небо".into())
        }).unwrap();
        assert_eq!(n,0);assert_eq!(ready.line_at(20000),Some("Смотрю на утреннее небо"));
        assert_eq!(ready.lines[0].at_ms,src.lines[0].at_ms);
    }

    #[test]
    fn merged_reply_resumes_after_partial_failure(){
        let opt=Options{mode:1,target:0,sources:0, online:true};
        let src=parse_lrc("[00:01]青い空の下を歩こう\n[00:03]明日の朝に会いましょう");
        let first=translate(&src,opt,|s,_,_|if s.starts_with('明'){None}else{Some("Пройдём под голубым небом".into())});
        assert!(first.is_none());
        let next=translate(&src,opt,|s,_,_|{assert!(s.starts_with('明'));Some("Увидимся завтра утром".into())}).unwrap();
        assert_eq!(next.line_at(1000),Some("Пройдём под голубым небом"));
        assert_eq!(next.line_at(3000),Some("Увидимся завтра утром"));
    }

    #[test]
    fn late_reply_updates_both_modes_while_paused(){
        use crate::{APPS,TRANSLATOR,LAST_LOOKUP,App};
        let opt=Options{mode:1,target:0,sources:0, online:true};
        for dual in [false,true]{
            let original=Arc::new(parse_lrc("[00:01]The blue window is open\n[00:04]The train is early"));
            let mut ready=parse_lrc("[00:01]Синее окно открыто\n[00:04]Поезд пришёл раньше");
            ready.translated_by=Some("test");
            let mut a=App::new();
            a.snap.has_session=true;
            a.snap.playing=false;
            a.snap.pos_ms=1500;
            a.snap.dur_ms=12000;
            a.set.text_mode=3;a.set.show_text=true;a.set.translation=opt;a.set.dual=dual;
            a.lookup=Some(Lookup::Synced(original.clone()));
            a.update_text();
            LAST_LOOKUP.with(|v|*v.borrow_mut()=a.lookup.clone());
            APPS.with(|v|v.borrow_mut().push(a));
            let (tx,rx)=channel();
            TRANSLATOR.with(|v|v.borrow_mut().job=Some((original,opt,Arc::new(Queue::auxiliary()),rx)));
            assert!(!crate::update_translation());
            tx.send(Ok(Success::full(Arc::new(ready)))).unwrap();
            assert!(crate::update_translation());
            let a=APPS.with(|v|v.borrow_mut().pop().unwrap());
            assert!(a.card_dirty);
            assert_eq!(if dual {&a.hint_text}else{&a.text},"Синее окно открыто");
            if dual {assert_eq!(a.text,"The blue window is open");}
            TRANSLATOR.with(|v|v.borrow_mut().clear());
            LAST_LOOKUP.with(|v|v.borrow_mut().take());
        }
    }

    #[test]
    fn cyrillic_source_detects_native_russian_without_stealing_ukrainian_bulgarian_or_belarusian(){
        let ru="[00:01]Синяя коробка на столе.\n[00:05]Пожалуйста, не открывай письмо до пятницы.\n[00:09]Мой младший брат ещё не вернулся домой.\n[00:13]После дождя огни города танцевали на реке.\n[00:17]Билетов два, а не три.\n[00:21]Пожалуйста, не открывай письмо до пятницы.";
        let uk="[00:01]Синя коробка лежить на столі.\n[00:05]Будь ласка, не відкривай листа до п’ятниці.\n[00:09]Мій молодший брат іще не повернувся додому. Сьогодні йдемо після дощу.";
        let bg="[00:01]Моля, не отваряй писмото преди петък.\n[00:05]Тази вечер ще бъдем заедно и ще се разходим по улиците на града.\n[00:09]Моят по-малък брат още не се е върнал вкъщи.";
        let be="[00:01]Сёння мы ідзём дадому разам.\n[00:05]Яшчэ ўчора ён быў вельмі вясёлы.";
        let opt=Options{mode:1,target:1,..Default::default()};
        for (src,want) in [(ru,"ru"),(uk,"uk"),(bg,"bg"),(be,"be")]{let l=parse_lrc(src);assert_eq!(opt.pair(&l),Some((want,"en")));}
        let filtered=Options{mode:2,sources:1,..opt};assert!(filtered.pair(&parse_lrc(ru)).is_some());assert!(filtered.pair(&parse_lrc(bg)).is_none());
        for tiny in ["[00:01]Да","[00:01]на море","[00:01]мир\n[00:03]мир\n[00:05]мир"]{assert!(opt.pair(&parse_lrc(tiny)).is_none());}
        assert!(matches!(cyrillic_hint("Light from the moon covers the garden. An old friend sings: домой.",Some("eng")),CyrillicHint::Defer));
    }
    #[test]
    fn source_language_matrix(){
        for (code,line) in [("en","We could see the stars shining in the sky tonight"),
            ("ja","僕らは夜空の下で夢を見る"),("zh","夜空中最亮的星星"),("bg","Тази вечер ще бъдем заедно и ще се разхождаме по улиците на града")] {
            let src=parse_lrc(&format!("[00:01]{line}"));
            assert_eq!(Options{mode:1,target:0,sources:0, online:true}.pair(&src),Some((code,"ru")));
        }
    }

    #[test]
    fn exhausted_worker_can_recover_without_a_track_change() {
        let src = Arc::new(parse_lrc("[00:01]明日は雨が降るでしょう"));
        let opt = Options {
            mode: 1,
            target: 0,
            sources: 0, online:true,
        };
        let (tx, rx) = channel();
        drop(tx);
        let mut t = Translator::default();
        t.eligible = true;
        t.job = Some((src.clone(), opt, Arc::new(Queue::auxiliary()), rx));
        let current = Lookup::Synced(src.clone());
        assert!(t.poll(Some(&current), opt).is_some());
        assert_eq!(t.status(&src, opt), Some(true));
        assert!(t.retry.is_some());
        t.retry = Some(Instant::now());
        assert!(t.poll(Some(&current), opt).is_some());
        assert_eq!(t.status(&src, opt), Some(false));
        t.clear();
        assert_eq!(t.status(&src, opt), None);
        assert!(!plausible("The original words", "ru"));
    }
    #[test]
    fn repeat_original_restores_a_completed_translation() {
        let source = Arc::new(parse_lrc("[00:01]あしたの朝は海へ行こう"));
        let opt = Options {
            mode: 1,
            target: 0,
            sources: 0, online:true,
        };
        let (tx, rx) = channel();
        let mut t = Translator::default();
        t.job = Some((source.clone(), opt, Arc::new(Queue::auxiliary()), rx));
        let result = Arc::new(parse_lrc("[00:01]Завтра утром пойдём на море"));
        tx.send(Ok(Success::full(result))).unwrap();
        let same = Some(Lookup::Synced(source.clone()));
        assert!(t.poll(same.as_ref(), opt).is_some());
        assert!(t.poll(same.as_ref(), opt).is_none());
        // The resolver can publish the exact same Arc as a provisional and final result.
        let mut displayed = t.view(same.unwrap(), opt);
        if let Some(view) = t.poll(Some(&displayed), opt) {
            displayed = view
        }
        assert!(
            matches!(displayed,Lookup::Synced(ref l) if l.line_at(1000)==Some("Завтра утром пойдём на море"))
        );
    }
    #[test]
    fn changed_song_or_disabled_translation_rejects_pending_result() {
        let a = Arc::new(parse_lrc("[00:01.00]A clear blue sky"));
        let b = Arc::new(parse_lrc("[00:01.00]Different song"));
        let queue = Arc::new(Queue::auxiliary());
        let opts = Options {
            mode: 2,
            target: 0,
            sources: 6, online:true,
        };
        for current in [&a, &b] {
            let (tx, rx) = channel();
            let mut translator = Translator {
                job: Some((a.clone(), opts, queue.clone(), rx)),
                delivered: None,
                failed: false, active:false, manual:false, deferred_upgrade:false, missing:0,
                retry: None,
                attempt: 0,
                eligible: true,
                recording: None, job_recording: None,
            };
            tx.send(Ok(Success::full(Arc::new(parse_lrc("[00:01.00]Old result")))))
                .unwrap();
            let Some(Lookup::Synced(shown)) =
                translator.poll(Some(&Lookup::Synced(current.clone())), Options::default())
            else {
                panic!()
            };
            assert!(Arc::ptr_eq(&shown, current));
            assert!(translator.job.is_none());
            assert!(queue.stopped.load(Ordering::Acquire));
        }
    }

    #[test]
    #[ignore = "Uses MyMemory with synthetic sentences"]
    fn translation_network_smoke() {
        let _init = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        // This explicitly invoked, ignored opt-in smoke sends synthetic sentences only.
        configure_online(true);
        let out = request(
            "The blue window is open.\nThe train is early.",
            "en",
            "ru",
            &Queue::auxiliary(),
        )
        .unwrap();
        assert_eq!(out.lines().count(), 2);
        assert!(out.chars().any(|c| ('а'..='я').contains(&c)));
        let ja = request("電車は駅に着きました。", "ja", "ru", &Queue::auxiliary()).unwrap();
        assert!(ja.chars().any(|c| ('а'..='я').contains(&c)));
        configure_online(false);
    }
}

#[test]
fn status_relocalizes_without_a_new_provider_request() {
    let v=Health::Error{who:"MyMemory",issue:Problem::Quota,minutes:2,kept:true};
    for &ui in &crate::loc::IDS[1..] {
        let msg=v.display(ui);
        assert!(msg.contains("MyMemory") && msg.contains('2'));
        if ui!=2 { assert_ne!(msg,v.display(2)); }
        assert!(!msg.contains('{'));
    }
    assert!(v.display(5).contains("Kontingent"));
    assert!(v.display(6).contains("额度"));
}
