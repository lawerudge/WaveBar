//! Optional, distribution-owned CPU translator. No shell, listener, install,
//! package manager, user profile, network address, or configurable command.
use super::*;
use std::io::{Read,Write};
use std::path::{Path,PathBuf};
use std::process::{Child,Command,Stdio};
use std::os::windows::process::CommandExt;

const WORKER:&[u8]=include_bytes!("portable_worker.py");
const QUALITY_WORKER:&str=include_str!("portable_quality.py");
const OUTPUT:usize=1024*1024;
// Model inference runs in a child owned by a detached translation thread.
// On ordinary application exit cancel the active child before the process
// exits (which otherwise discards worker-thread RAII guards on Windows).
struct InferenceGate { busy: Mutex<bool>, idle: Condvar, stopping: AtomicBool }
impl InferenceGate {
    const fn new() -> Self {
        Self { busy: Mutex::new(false), idle: Condvar::new(), stopping: AtomicBool::new(false) }
    }
    fn claim(&self) -> Option<Slot<'_>> {
        let mut busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        if *busy || self.stopping.load(Ordering::Acquire) { return None; }
        *busy = true; Some(Slot(self))
    }
    fn stop(&self) {
        let _guard = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        self.stopping.store(true, Ordering::Release);
    }
    fn wait_idle(&self, timeout: Duration) -> bool {
        let busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        let (busy, _) = self.idle.wait_timeout_while(busy, timeout, |b| *b)
            .unwrap_or_else(|e| e.into_inner());
        !*busy
    }
}
struct Slot<'a>(&'a InferenceGate);
impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.busy.lock().unwrap_or_else(|e| e.into_inner()) = false;
        self.0.idle.notify_all();
    }
}
static INFERENCE: InferenceGate = InferenceGate::new();
pub(super) fn worker_busy() -> bool { *INFERENCE.busy.lock().unwrap_or_else(|e| e.into_inner()) }
pub(super) fn stop_inference() { INFERENCE.stop(); }
pub(super) fn wait_for_inference() { INFERENCE.wait_idle(Duration::from_secs(2)); }

// Canonicalize every executed component; do not allow a junction in the app
// directory to turn this into a launcher for a user-local interpreter/script.
pub(super) fn inside(dir:&Path,name:&str)->Option<PathBuf>{
    let p=dir.join(name).canonicalize().ok()?;
    (p.parent()==Some(dir) && p.file_name()==Some(std::ffi::OsStr::new(name))).then_some(p)
}
// canonicalize() yields a Windows verbatim path. Python itself opens that
// script, but SentencePiece/CT2 cannot load model files derived from a
// verbatim __file__. Convert only a verified absolute DOS/UNC path and
// re-check its identity; never substitute a relative name or PATH lookup.
pub(super) fn native_path(p:&Path)->Option<PathBuf>{
    use std::{ffi::OsString,os::windows::ffi::{OsStrExt,OsStringExt},path::{Component,Prefix}};
    let Component::Prefix(prefix)=p.components().next()? else{return None;};
    let raw:Vec<u16>=p.as_os_str().encode_wide().collect();
    let mapped=match prefix.kind(){
        Prefix::VerbatimDisk(_)=>PathBuf::from(OsString::from_wide(raw.get(4..)?)),
        Prefix::VerbatimUNC(_,_)=>{
            let mut dos=vec![92u16,92];dos.extend_from_slice(raw.get(8..)?);
            PathBuf::from(OsString::from_wide(&dos))
        }
        Prefix::Disk(_)|Prefix::UNC(_,_)=>p.to_owned(),_=>return None,
    };
    let verified=p.canonicalize().ok()?;
    (mapped.is_absolute() && mapped.canonicalize().ok().as_ref()==Some(&verified)).then_some(mapped)
}
fn bundle()->Option<(PathBuf,PathBuf,PathBuf)>{
    let exe=std::env::current_exe().ok()?.canonicalize().ok()?;
    valid_bundle(exe.parent()?)
}
fn exact_file(dir:&Path,name:&str,expected:&[u8])->bool{
    let Some(p)=inside(dir,name)else{return false;};
    std::fs::metadata(&p).ok().is_some_and(|v|v.is_file() && v.len()==expected.len() as u64) &&
        std::fs::read(p).ok().as_deref()==Some(expected)
}
fn marker_at(dir:&Path,expected:&[u8])->bool{exact_file(dir,"ready",expected)}
fn nonempty_file(dir:&Path,name:&str)->bool{
    inside(dir,name).and_then(|p|std::fs::metadata(p).ok()).is_some_and(|m|m.is_file() && m.len()>0)
}
pub(super) fn valid_bundle(root:&Path)->Option<(PathBuf,PathBuf,PathBuf)>{
    // Do not mutate or execute a previous version's translator/ or an
    // unrecognized directory. v2 has a separately marked/verified runtime.
    let dir=inside(root,"translator-v2")?;
    if !marker_at(&dir,routes::RUNTIME_MARKER) ||
        !["python.exe","python314.dll","python314.zip","UPSTREAM-SHA256.tsv"].iter().all(|n|nonempty_file(&dir,n)) ||
        !["packages","models"].iter().all(|n|inside(&dir,n).is_some_and(|p|p.is_dir())) ||
        !exact_file(&dir,"python314._pth",b"python314.zip\n.\npackages\n"){return None;}
    let python=inside(&dir,"python.exe")?;
    let worker=inside(&dir,"worker.py")?;
    if std::fs::metadata(&worker).ok()?.len()!=WORKER.len() as u64 ||
        std::fs::read(&worker).ok()?.as_slice()!=WORKER {return None;}
    Some((dir,python,worker))
}
fn has_leg(dir:&Path,edge:routes::Leg)->bool{
    let Some(model)=edge.model() else{return false;};
    let quality;let home=if edge.quality(){let Some(v)=inside(dir,"quality-v1")else{return false;};quality=v;
        if !marker_at(&quality,routes::QUALITY_MARKER){return false;}quality.as_path()}else{dir};
    let Some(models)=inside(home,"models") else{return false;};
    let Some(pack)=inside(&models,&edge.code()) else{return false;};
    let Some(ct)=inside(&pack,"model") else{return false;};
    marker_at(&pack,routes::marker(edge,model).as_bytes()) &&
        exact_file(&pack,"ARCHIVE-SHA256",format!("{}\n",model.digest).as_bytes()) &&
        nonempty_file(&ct,"model.bin") && nonempty_file(&pack,"metadata.json") && nonempty_file(&pack,"SOURCE.tsv") &&
        (nonempty_file(&pack,"sentencepiece.model") || (nonempty_file(&pack,"source.spm") && nonempty_file(&pack,"target.spm")))
}
pub(super) fn has_route(dir:&Path,route:routes::Route)->bool{route.legs().all(|edge|has_leg(dir,edge))}
fn route_evidence(route:routes::Route)->TranslationEvidence {
    if route.legs().count()==1 {TranslationEvidence::Direct}else{TranslationEvidence::Approximate}
}
fn route_title(r:routes::Route)->String{
    let provider=if r.legs().any(|e|e.quality() && e.from()=="ja"&&e.to()=="ru"){"OPUS-MT 2021"}
        else if r.specialized(){"Argos 1.9"}else{"Argos"};
    format!("{} · {}",provider,r.label())
}
pub(super) fn preferred_view(pair:(&str,&str),view:&Lyrics)->bool{
    if !matches!(view.translated_by,Some("Argos (local)"|"OPUS-MT (local)")){return false;}
    routes::Route::parse(pair).is_some_and(|r|{
        let name=route_title(r);
        view.variant==name || view.variant.strip_prefix(&name).is_some_and(|rest|rest.starts_with(" + "))
    })
}
pub(super) fn preferred_available(pair:(&str,&str))->bool{
    routes::Route::parse(pair).is_some_and(|r|bundle().is_some_and(|(d,_,_)|has_route(&d,r)))
}
pub(super) fn available(pair:(&str,&str))->bool{
    bundle().is_some_and(|(dir,_,_)|routes::Route::options(pair).into_iter().any(|r|has_route(&dir,r)))
}
#[derive(Clone,Debug)]
pub(super) struct Missing{pub(super) runtime:bool,pub(super) legs:Vec<routes::Leg>}
impl Missing{
    pub(super) fn empty(&self)->bool{!self.runtime && self.legs.is_empty()}
    pub(super) fn upper_bytes(&self)->u64 {
        u64::from(self.runtime)*routes::RUNTIME_BYTES+
            self.legs.iter().filter_map(|edge|edge.model()).map(|model|model.bytes).sum::<u64>()
    }
}
pub(super) fn missing(root:&Path,route:routes::Route)->Missing{
    let runtime=valid_bundle(root);
    Missing{runtime:runtime.is_none(),legs:route.legs().filter(|&edge|runtime.as_ref().is_none_or(|(dir,_,_)|!has_leg(dir,edge))).collect()}
}
fn payload(source:&str,target:&str,texts:&[&str])->Option<Vec<u8>>{
    if texts.is_empty() || texts.len()>512 || routes::Route::parse((source,target)).is_none(){return None;}
    let mut total=0usize;
    if texts.iter().any(|s|{total=total.saturating_add(s.len());s.len()>16*1024 || total>128*1024}){return None;}
    // Match the Python reader's character limits, while retaining the stricter
    // UTF-8 byte budget. Ordinary rows need no Unicode length scan.
    if texts.iter().any(|s|s.len()>8192 && s.chars().count()>8192) ||
        (total>130_000 && texts.iter().map(|s|s.chars().count()).sum::<usize>()>130_000){return None;}
    let list=texts.iter().map(|s|providers::json_string(s)).collect::<Vec<_>>().join(",");
    Some(format!(r#"{{"version":1,"source":{},"target":{},"texts":[{}]}}"#,
        providers::json_string(source),providers::json_string(target),list).into_bytes())
}
fn decode(buf:&[u8],count:usize)->Result<Vec<String>,Problem>{
    if buf.len()>OUTPUT{return Err(Problem::TooLarge);}
    let text=std::str::from_utf8(buf).map_err(|_|Problem::InvalidReply)?;
    let json=JsonObject::Parse(&HSTRING::from(text.trim())).map_err(|_|Problem::InvalidReply)?;
    if json.GetNamedNumber(windows::core::h!("version")).ok()!=Some(1.){return Err(Problem::InvalidReply);}
    if let Ok(error)=json.GetNamedObject(windows::core::h!("error")){
        return Err(match error.GetNamedString(windows::core::h!("code")).ok().map(|s|s.to_string()).as_deref(){
            Some("unsupported"|"unsupported_pair"|"model_missing")=>Problem::Unsupported,
            Some("too_large")=>Problem::TooLarge,_=>Problem::Unavailable,
        });
    }
    if json.GetNamedString(windows::core::h!("provider")).map(|s|s.to_string()).ok().as_deref()!=Some("Argos"){
        return Err(Problem::InvalidReply);
    }
    let arr=json.GetNamedArray(windows::core::h!("translations")).map_err(|_|Problem::InvalidReply)?;
    if arr.Size().ok()!=Some(count as u32){return Err(Problem::InvalidReply);}
    (0..count as u32).map(|i|{
        let s=arr.GetStringAt(i).map_err(|_|Problem::InvalidReply)?.to_string();
        if s.len()>32*1024 || s.chars().any(char::is_control){Err(Problem::InvalidReply)}else{Ok(s)}
    }).collect()
}
struct Process(Child);
impl Drop for Process{fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
fn call(dir:&Path,python:&Path,worker:&Path,route:routes::Route,payload:Vec<u8>,n:usize,q:&Queue)->Result<Vec<String>,Problem>{
    let deadline=Instant::now()+Duration::from_secs(90);
    let active=||if INFERENCE.stopping.load(Ordering::Acquire) || provision::maintenance_active() || cancelled(q,0) {Err(Problem::Cancelled)}
        else if Instant::now()>=deadline{Err(Problem::TimedOut)}else{Ok(())};
    let _slot=loop{
        active()?;
        if let Some(slot)=INFERENCE.claim(){break slot;}
        std::thread::sleep(Duration::from_millis(25));
    };
    active()?;
    let script=native_path(worker).ok_or(Problem::Unavailable)?;
    let mut command=Command::new(python);
    command.arg("-I").arg("-B");
    // The bridge also checks the intermediate English on ordinary two-leg
    // routes. The already-installed v4 worker and all pack markers stay valid.
    if route.specialized() || route.legs().count()==2 {
        command.arg("-c").arg(QUALITY_WORKER).arg(route.mode());
    }else{command.arg(script);}
    command.current_dir(dir)
        .env_clear().creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    for name in ["SystemRoot","WINDIR","TEMP","TMP"]{
        if let Some(value)=std::env::var_os(name){command.env(name,value);}
    }
    // Only the package and Windows DLL search path; never inherit a Python
    // path, proxy, plugin path, user's site packages or provider credentials.
    let mut paths=vec![dir.to_owned()];
    if let Some(windows)=std::env::var_os("SystemRoot"){paths.push(PathBuf::from(windows).join("System32"));}
    if let Ok(path)=std::env::join_paths(paths){command.env("PATH",path);}
    let mut child=Process(command.spawn().map_err(|_|Problem::Unavailable)?);
    let mut stdin=child.0.stdin.take().ok_or(Problem::Unavailable)?;
    let stdout=child.0.stdout.take().ok_or(Problem::Unavailable)?;
    let (tx,rx)=channel();
    std::thread::Builder::new().name("translator-stdin".into()).spawn(move||{let _=stdin.write_all(&payload);})
        .map_err(|_|Problem::Unavailable)?;
    std::thread::Builder::new().name("translator-stdout".into()).spawn(move||{
        let mut bytes=Vec::new();
        let result=stdout.take((OUTPUT+1) as u64).read_to_end(&mut bytes).map(|_|bytes);
        let _=tx.send(result);
    }).map_err(|_|Problem::Unavailable)?;
    let bytes=loop{
        active()?;
        match rx.recv_timeout(Duration::from_millis(30)){
            Ok(Ok(bytes))=>break bytes,Ok(Err(_))|Err(std::sync::mpsc::RecvTimeoutError::Disconnected)=>return Err(Problem::Unavailable),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)=>(),
        }
    };
    if bytes.len()>OUTPUT{return Err(Problem::TooLarge);}
    loop{active()?;if child.0.try_wait().map_err(|_|Problem::Unavailable)?.is_some(){break;}std::thread::sleep(Duration::from_millis(15));}
    decode(&bytes,n)
}

pub(super) fn translate(original:&Lyrics,pair:(&str,&str),q:&Queue)->Option<Result<Success,Problem>>{
    translate_with_policy(original,pair,q,false,false)
}
// Row references map back to occurrences, not timestamps: a repeated chorus
// consumes one inference per missing text, but still occupies its own slot.
// Never resubmit a higher-priority success or ask the engine to translate a URL.
fn pending_rows<'a>(original:&'a Lyrics,prior:Option<&Success>,to:&str)->(Vec<&'a str>,Vec<Option<usize>>){
    let prior=prior.filter(|v|v.view.lines.len()==original.lines.len());
    let mut ids=HashMap::new();let mut rows=Vec::new();
    let slots=original.lines.iter().enumerate().map(|(i,l)|{
        let s=l.text.trim();
        if s.is_empty() || neutral_literal(s) ||
            prior.is_some_and(|p|translated_row_ok(s,&p.view.lines[i].text,to)){return None;}
        Some(*ids.entry(s).or_insert_with(||{let j=rows.len();rows.push(s);j}))
    }).collect();
    (rows,slots)
}
pub(super) fn translate_with_policy(original:&Lyrics,pair:(&str,&str),q:&Queue,foreground:bool,manual:bool)->Option<Result<Success,Problem>>{
    let choices=routes::Route::options(pair);
    let (dir,python,worker)=bundle()?;
    let mut best:Option<Success>=None;let mut error=None;
    let mut tried=false;
    for (i,route) in choices.into_iter().enumerate(){
        if cancelled(q,0){return Some(Err(Problem::Cancelled));}
        let (texts,slots)=pending_rows(original,best.as_ref(),pair.1);
        if texts.is_empty(){break;}
        let Some(body)=payload(pair.0,pair.1,&texts) else{error=Some(Problem::TooLarge);break;};
        if !has_route(&dir,route){
            // Passive/background checks never fetch data. A failed/incomplete
            // foreground direct attempt may prepare an independently pinned fallback.
            // Foreground resolve prepares the preferred route first; at this stage
            // we may prepare an independently pinned secondary route.
            if !(foreground && ((tried && i>0)||(manual && i==0))){continue;}
            if let Err(e)=provision::ensure_route(route,q,manual){if e==Problem::Cancelled{return Some(Err(e));}error=Some(e);continue;}
            if !has_route(&dir,route){continue;}
        }
        tried=true;
        match call(&dir,&python,&worker,route,body,texts.len(),q){
            Err(Problem::Cancelled)=>return Some(Err(Problem::Cancelled)),
            Err(e)=>{error=Some(e);continue;},
            Ok(out)=>{
                let mut view=original.clone();let mut missing=0;let mut changed=false;
                for (line,slot) in view.lines.iter_mut().zip(slots){
                    let Some(j)=slot else{continue;};let s=line.text.trim();let t=out[j].trim();
                    if !translated_row_ok(s,t,pair.1){missing+=1;continue;}
                    changed|=!same_text(s,t);line.text=t.to_owned();line.words.clear();line.word_ends.clear();line.estimated=estimate_tokens(&line.text);
                }
                if !changed{error=Some(Problem::NoResult);continue;}
                let provider=if route.legs().any(|e|e.quality() && e.from()=="ja"&&e.to()=="ru"){"OPUS-MT (local)"}else{"Argos (local)"};
                // Stamp the successful worker route, not Route::parse(pair),
                // which reports preference rather than the path actually used.
                view.translation_evidence=route_evidence(route);
                view.translated_by=Some(provider);
                view.variant=route_title(route);
                let result=Success{view:Arc::new(view),missing};
                if let Some(mut merged)=combine(original,pair.1,best.as_ref(),result){
                    if let Some(prior)=best.as_ref().filter(|v|merged.missing<v.missing){
                        Arc::make_mut(&mut merged.view).variant=format!("{} + {}",prior.view.variant,route_title(route));
                    }
                    if merged.missing==0{return Some(Ok(merged));}
                    if best.as_ref().is_none_or(|b|merged.missing<b.missing){best=Some(merged);}
                }
            }
        }
    }
    best.map(Ok).or_else(||error.map(Err))
}

#[cfg(test)]
mod tests{
    #[test]
    fn local_worker_payload_matches_character_and_utf8_byte_boundaries() {
        let row = "a".repeat(8192);
        let too_long = format!("{row}x");
        assert!(payload("en","ru",&[&row]).is_some());
        assert!(payload("en","ru",&[&too_long]).is_none());
        let dual = "\u{044f}".repeat(8192);
        assert!(payload("en","ru",&[&dual]).is_some());
        assert!(payload("en","ru",&[&format!("{dual}x")]).is_none());
        let near = "a".repeat(7120);
        let mut rows = vec![row.as_str();15]; rows.push(&near); // 130000
        assert!(payload("en","ru",&rows).is_some());
        let over = format!("{near}a"); rows.pop(); rows.push(&over);
        assert!(payload("en","ru",&rows).is_none());
        assert!(payload("en","ru",&["\u{044f}".repeat(8100).as_str();8]).is_some());
    }

    #[test]
    fn shutdown_blocks_new_inference_and_drains_only_after_release() {
        let gate = InferenceGate::new();
        let slot = gate.claim().unwrap();
        assert!(gate.claim().is_none());
        gate.stop();
        assert!(!gate.wait_idle(Duration::from_millis(2)));
        drop(slot);
        assert!(gate.wait_idle(Duration::from_secs(1)));
        assert!(gate.claim().is_none());
    }
    #[test]
    fn normal_model_disposal_permits_the_next_source() {
        let gate = InferenceGate::new();
        drop(gate.claim().unwrap());
        assert!(gate.claim().is_some());
        assert!(gate.wait_idle(Duration::from_millis(50)));
    }

    #[test]fn returned_route_and_mixed_rows_determine_hover_provenance(){
        let mut routes=routes::Route::options(("ja","ru")).into_iter();
        let direct=routes.find(|r|r.legs().count()==1).unwrap();
        let pivot=routes::Route::options(("ja","ru")).into_iter().find(|r|r.legs().count()==2).unwrap();
        assert_eq!(route_evidence(direct),TranslationEvidence::Direct);
        assert_eq!(route_evidence(pivot),TranslationEvidence::Approximate);
        // Same requested pair, not the preferred model. Validate actual kept rows.
        let source=parse_lrc("[00:01]静かな青い海\n[00:04]夜空に星が輝く");
        let mut left=source.clone();left.lines[0].text="Тихое синее море".into();left.translation_evidence=route_evidence(direct);
        let mut right=source.clone();right.lines[1].text="В ночном небе сияют звёзды".into();right.translation_evidence=route_evidence(pivot);
        let a=Success{view:Arc::new(left),missing:1};
        let b=Success{view:Arc::new(right),missing:1};
        let partial=combine(&source,"ru",None,a.clone()).unwrap();
        assert_eq!((partial.missing,partial.view.translation_evidence),(1,TranslationEvidence::Approximate));
        // Old per-row cache + successful direct model is still a mixed output.
        let mut unknown_cache=a.clone();
        let cache=Arc::make_mut(&mut unknown_cache.view);
        cache.translation_evidence=TranslationEvidence::Unknown;cache.translated_by=Some("Translation cache");
        let mut new_direct=b.clone();
        let newest=Arc::make_mut(&mut new_direct.view);
        newest.translation_evidence=route_evidence(direct);newest.translated_by=Some("OPUS-MT (local)");
        let mixed=combine(&source,"ru",Some(&unknown_cache),new_direct).unwrap();
        assert_eq!((mixed.missing,mixed.view.translation_evidence,mixed.view.translated_by),
            (0,TranslationEvidence::Approximate,Some("OPUS-MT (local)")));
        let full=combine(&source,"ru",Some(&a),b).unwrap();
        assert_eq!((full.missing,full.view.translation_evidence),(0,TranslationEvidence::Approximate));
        assert_eq!(retime(&full.view,&source).translation_evidence,TranslationEvidence::Approximate);
        let old=parse_lrc("[00:01]Старый кэш без маршрута");
        assert_eq!(retime(&old,&old).translation_evidence,TranslationEvidence::Unknown);
    }

    use super::*;
    #[test]
    fn lower_local_route_gets_only_missing_rows_and_respects_occurrence_order(){
        let src=parse_lrc("[00:01]The first row\n[00:02]The second row\n[00:03]The first row\n[00:04]The second row\n[00:05]2024");
        let (all,slots)=pending_rows(&src,None,"ru");
        assert_eq!(all,["The first row","The second row"]);assert_eq!(slots,[Some(0),Some(1),Some(0),Some(1),None]);
        let mut partial=src.clone();partial.lines[0].text="Первая строка".into();partial.lines[2].text="Первая строка".into();
        let held=Success{view:Arc::new(partial),missing:2};
        let (left,map)=pending_rows(&src,Some(&held),"ru");
        assert_eq!(left,["The second row"]);assert_eq!(map,[None,Some(0),None,Some(0),None]);
    }
    #[test]
    #[ignore="Needs all released converter packs in translator-v2/ next to this test EXE; synthetic rows only, no downloads or HTTP"]
    fn all_72_installed_directions_use_the_real_wavebar_private_pipe(){
        let _init=unsafe{RoInitialize(RO_INIT_MULTITHREADED)};
        let before=HTTP_SEND_COUNT.load(Ordering::Acquire);
        let samples=[
            ("ru","Красная лодка плывёт по реке.","Ветер стих к вечеру."),
            ("en","The red boat is floating on the river.","The wind stopped in the evening."),
            ("ja","赤い船が川に浮かんでいます。","夕方には風がやみました。"),
            ("uk","Червоний човен пливе річкою.","Увечері вітер стих."),
            ("pl","Czerwona łódź płynie po rzece.","Wieczorem wiatr ucichł."),
            ("de","Das rote Boot treibt auf dem Fluss.","Am Abend hat der Wind nachgelassen."),
            ("zh","红色的小船漂浮在河上。","傍晚时风停了。"),
            ("es","El barco rojo flota en el río.","El viento paró al atardecer."),
            ("fr","Le bateau rouge flotte sur la rivière.","Le vent est tombé dans la soirée."),
        ];
        let q=Queue::auxiliary();let mut done=0usize;
        for (from,first,second) in samples{for to in routes::LANGS{
            if from==to{continue;}
            let source=parse_lrc(&format!("[00:01]{first}\n[00:03]{second}\n[00:05]{second}\n[00:06]"));
            let start=Instant::now();
            let ready=translate(&source,(from,to),&q).unwrap_or_else(||panic!("missing verified {from} -> {to} packs")).unwrap().for_target(&source,to);
            assert!(matches!(ready.view.translated_by,Some("Argos (local)"|"OPUS-MT (local)")));assert_eq!(ready.missing,0);
            assert_eq!(ready.view.lines.len(),source.lines.len());assert!(!ready.view.has_words());
            assert_eq!(ready.view.lines[1].text,ready.view.lines[2].text);
            assert!(ready.view.lines.iter().zip(&source.lines).all(|(a,b)|a.at_ms==b.at_ms));
            assert!(!same_lines(&source,&ready.view),"unchanged {from} -> {to}");
            assert!(plausible(&ready.view.lines[0].text,to));
            if to=="zh"{assert!(ready.view.lines.iter().all(|l|simplified_chinese(&l.text).as_deref()==Some(l.text.as_str())));}
            done+=1;eprintln!("Verified synthetic {from} -> {to} via private pipe: {:.2}s",start.elapsed().as_secs_f32());
        }}
        assert_eq!(done,72);assert_eq!(HTTP_SEND_COUNT.load(Ordering::Acquire),before);
    }
    #[test]
    fn portable_protocol_validates_batch_and_rejects_misaligned_or_oversized_replies(){
        let _init=unsafe{RoInitialize(RO_INIT_MULTITHREADED)};
        let src=["First","Second"];
        let json=payload("en","ru",&src).unwrap();
        let o=JsonObject::Parse(&HSTRING::from(std::str::from_utf8(&json).unwrap())).unwrap();
        assert_eq!(o.GetNamedNumber(windows::core::h!("version")).unwrap(),1.);
        assert_eq!(o.GetNamedArray(windows::core::h!("texts")).unwrap().Size().unwrap(),2);
        let valid=r#"{"version":1,"provider":"Argos","translations":["Первая","Вторая"]}"#.as_bytes();
        assert_eq!(decode(valid,2).unwrap(),["Первая","Вторая"]);
        assert_eq!(decode(valid,1),Err(Problem::InvalidReply));
        assert_eq!(decode(br#"{"version":1,"error":{"code":"unsupported","message":"ignored"}}"#,2),Err(Problem::Unsupported));
        assert_eq!(decode(&vec![0;OUTPUT+1],2),Err(Problem::TooLarge));
        assert!(payload("en","ru",&vec!["x";513]).is_none());
        assert!(payload("auto","ru",&src).is_none());
    }
}
