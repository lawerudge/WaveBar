//! Optional whole-catalog installation. No song data, remote catalogs or extra
//! executors: one background planner hands one *existing* signed-off route at a
//! time to the same manager/verified helper used by a foreground translation.
use super::*;
use std::os::windows::ffi::OsStrExt;
use routes::Route;

static PRESET:AtomicU8=AtomicU8::new(0);
const COMPACT_CAP:u64=500_000_000;
const FULL_KEY:u8=10; // compact keys are 1..=LANGS.len()
static SESSION:AtomicU64=AtomicU64::new(0);
static WAITERS:AtomicU64=AtomicU64::new(0);
static PROGRESS:Mutex<Option<(u64,Progress)>>=Mutex::new(None);
const RETRY:Duration=Duration::from_secs(30*60);
const MAX_PASSES:u8=3;

pub(super) struct Foreground;
impl Foreground{pub(super) fn acquire()->Self{WAITERS.fetch_add(1,Ordering::AcqRel);WAKE.notify_all();Self}}
impl Drop for Foreground{fn drop(&mut self){WAITERS.fetch_sub(1,Ordering::AcqRel);WAKE.notify_all();}}
pub(super) fn active(session:u64)->bool{PRESET.load(Ordering::Acquire)!=0 && SESSION.load(Ordering::Acquire)==session && allowed()}
#[derive(Copy,Clone,PartialEq,Eq)]
enum Phase{Scan,Working,Done,Failed(u8,bool)}
#[derive(Copy,Clone,PartialEq,Eq)]
struct Progress{phase:Phase,ready:usize,total:usize,remaining:u64,space:u64}
impl Progress{const NEW:Self=Self{phase:Phase::Scan,ready:0,total:0,remaining:0,space:0};}
fn report(session:u64,p:Progress){
    if let Ok(mut g)=PROGRESS.lock(){if active(session)&&*g!=Some((session,p)){*g=Some((session,p));REV.fetch_add(1,Ordering::AcqRel);}}
}
fn phase_progress(session:u64,phase:Phase,current:Option<ModelProgress>)->ModelProgress{
    match phase{
        Phase::Scan=>ModelProgress::Active{key:session.wrapping_mul(2)|1,percent:None},
        Phase::Working=>current.unwrap_or(ModelProgress::Active{key:session.wrapping_mul(2)|1,percent:None}),
        Phase::Done=>ModelProgress::Ready,
        Phase::Failed(..)=>ModelProgress::Hidden,
    }
}
pub(super) fn display(current:Option<(Route,ModelProgress)>)->Option<(String,ModelProgress)>{
    let session=SESSION.load(Ordering::Acquire);if !active(session){return None;}
    let p=PROGRESS.lock().ok()?.filter(|v|v.0==session).map(|v|v.1).unwrap_or(Progress::NEW);
    let tr=crate::loc::tr;
    let progress=phase_progress(session,p.phase,current.map(|(_,bar)|bar));
    let counts=|s:String|s.replace("{ready}",&p.ready.to_string()).replace("{total}",&p.total.to_string());
    let text=match p.phase{
        Phase::Scan=>tr("Офлайн-перевод: проверяем готовые пакеты…").into(),
        Phase::Done=>{
            let label=target(PRESET.load(Ordering::Acquire)).map_or_else(||tr("Все 9 языков").to_owned(),|t|tr("Компактный набор → {lang}").replace("{lang}",&t.to_ascii_uppercase()));
            counts(tr("{label}: готово {ready}/{total} пакетов.").replace("{label}",&label))
        },
        Phase::Working=>{
            let detail=match current{
                Some((r,ModelProgress::Active{percent:Some(p),..}))=>format!("{} · {}%",r.label(),p),
                Some((r,_))=>format!("{} · {}",r.label(),tr("проверяем данные")),
                None=>tr("проверяем пакеты").into()
            };
            counts(tr("Офлайн {ready}/{total} · {detail}. Осталось до {mb} МБ.").replace("{detail}",&detail).replace("{mb}",&p.remaining.div_ceil(1_000_000).to_string()))
        },
        Phase::Failed(code,again)=>{
            let what=if code==13{tr("Нет проверенного комплекта до 500 МБ; загрузка не началась.").into()}
            else if code==12{tr("Для продолжения освободите место: нужно около {mb} МБ с запасом.").replace("{mb}",&p.space.div_ceil(1_000_000).to_string())}
            else{tr(failure(code)).to_owned()};
            counts(tr("Офлайн {ready}/{total}. {reason} {retry}").replace("{reason}",&what).replace("{retry}",tr(if again{"Повтор через 30 мин."}else{"Чтобы повторить, выберите загрузку для песни, затем снова выберите набор."})))
        }
    };
    Some((text,progress))
}
fn selection(mode:u32,language:Option<&str>)->u8{match mode{
    1=>language.and_then(|t|routes::LANGS.iter().position(|v|*v==t)).map_or(0,|i|i as u8+1),
    2=>FULL_KEY,_=>0,
}}
fn target(key:u8)->Option<&'static str>{key.checked_sub(1).and_then(|i|routes::LANGS.get(i as usize).copied())}
pub(super) fn configure(mode:u32,language:Option<&str>){
    let preset=selection(mode,language);
    if PRESET.swap(preset,Ordering::AcqRel)==preset{return;}
    let session=SESSION.fetch_add(1,Ordering::AcqRel)+1;
    REV.fetch_add(1,Ordering::AcqRel);WAKE.notify_all();
    if preset!=0{launch(session,preset);}
}
fn launch(session:u64,preset:u8){
    if std::thread::Builder::new().name("offline-language-library".into()).spawn(move||driver(session,preset)).is_err(){
        report(session,Progress{phase:Phase::Failed(8,false),..Progress::NEW});
    }
}
fn may_retry_full(key:u8,session:u64,last:Option<(u64,Progress)>)->bool{
    key==FULL_KEY && last.is_some_and(|(s,p)|s==session && matches!(p.phase,Phase::Failed(..)))
}
/// Explicit confirmation only. Re-arm a *failed* session, not a healthy one.
/// Never touch the current-song helper or clear resource/setback cooldowns.
pub(super) fn retry_failed_full(){
    let session=SESSION.load(Ordering::Acquire);
    let Ok(mut g)=PROGRESS.lock()else{return;};
    if !active(session) || !may_retry_full(PRESET.load(Ordering::Acquire),session,*g){return;}
    let next=session.wrapping_add(1);
    if SESSION.compare_exchange(session,next,Ordering::AcqRel,Ordering::Acquire).is_err(){return;}
    *g=Some((next,Progress::NEW));drop(g);
    REV.fetch_add(1,Ordering::AcqRel);WAKE.notify_all();launch(next,FULL_KEY);
}

// Honest preflight estimate from *missing* catalog sizes only. Allow 2x for
// installed content, 2x the largest in-flight archive for extraction/conversion,
// and 128 MiB of headroom. It is not a measurement of installed files. The
// preparer separately checks exact ZIP output lengths + free bytes during writes.
fn budget(runtime:bool,sizes:impl Iterator<Item=u64>)->(u64,u64){
    let mut total=if runtime{routes::RUNTIME_BYTES}else{0};
    let mut largest=total;
    for n in sizes{total=total.saturating_add(n);largest=largest.max(n);}
    (total,if total==0{0}else{total.saturating_mul(2).saturating_add(largest.saturating_mul(2)).saturating_add(128*1024*1024)})
}
#[link(name="kernel32")]
extern "system"{fn GetDiskFreeSpaceExW(directory:*const u16,available:*mut u64,total:*mut u64,free:*mut u64)->i32;}
fn disk_available(path:&Path)->Option<u64>{
    let p:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();let mut available=0;
    (unsafe{GetDiskFreeSpaceExW(p.as_ptr(),&mut available,std::ptr::null_mut(),std::ptr::null_mut())}!=0).then_some(available)
}
fn fits(space:Option<u64>,need:u64)->bool{need==0 || space.is_some_and(|s|s>=need)}
struct Scan{pending:Vec<Route>,p:Progress}
fn scan_with(catalog:&[Route],runtime_ready:bool,mut ready:impl FnMut(Route)->bool)->Scan{
    let pending:Vec<_>=catalog.iter().copied().filter(|r|!runtime_ready || !ready(*r)).collect();
    let (remaining,space)=budget(!runtime_ready,pending.iter().flat_map(|r|r.legs()).filter_map(|e|e.model()).map(|m|m.bytes));
    let p=Progress{phase:if pending.is_empty(){Phase::Done}else{Phase::Working},ready:catalog.len()-pending.len(),total:catalog.len(),remaining,space};
    Scan{pending,p}
}
fn scan_at(dir:&Path,catalog:&[Route])->Scan{
    let bundle=portable::valid_bundle(dir);
    scan_with(catalog,bundle.is_some(),|r|bundle.as_ref().is_some_and(|(home,_,_)|portable::has_route(home,r)))
}
pub(super) fn full_preview_in(dir:&Path)->FullPlanPreview{
    // Same receipts and same budget used by the installer. No helper, realtime
    // service, registry, cache write, stream hashing or change to scheduler state.
    let p=scan_at(dir,&library(FULL_KEY)).p;
    FullPlanPreview{ready:p.ready,total:p.total,archive_bytes:p.remaining,
        required_free_bytes:p.space,available_free_bytes:disk_available(dir)}
}
fn prefer(pending:&[Route],focus:Option<Route>)->Option<Route>{
    focus.and_then(|f|f.legs().find_map(|leg|pending.iter().copied().find(|r|r.legs().next()==Some(leg)))).or_else(||pending.first().copied())
}
fn can_schedule(in_flight:bool,waiting:u64)->bool{!in_flight && waiting==0}

// A foreground waiter must get its turn before the next background package.
// Never interrupt an already-verified pack, or keep a queue of skipped tracks.
fn transfer_bytes(plan:&[Route])->u64{
    routes::RUNTIME_BYTES+plan.iter().flat_map(|r|r.legs()).filter_map(|e|e.model()).map(|m|m.bytes).sum::<u64>()
}
/// Pack the preferred route, not a cheap substitute or an isolated half of a
/// pivot. Budget counts even already-installed legs: two identical fresh plans
/// produce the same result, no surprise replan on each startup.
pub(super) fn selection_catalog(mode:u32,to:Option<&str>)->Vec<Route>{library(selection(mode,to))}
fn library(key:u8)->Vec<Route>{
    let all=routes::full_catalog();if key==FULL_KEY{return all;}
    let Some(to)=target(key)else{return vec![];};let mut plan=Vec::new();
    for from in ["en","ja","ru","zh"]{
        let Some(route)=Route::parse((from,to))else{continue;};
        let mut candidate=plan.clone();
        let complete=route.legs().all(|edge|all.iter().find(|r|r.legs().next()==Some(edge)).is_some_and(|r|{
            if !candidate.contains(r){candidate.push(*r);}true
        }));
        if complete && transfer_bytes(&candidate)<=COMPACT_CAP{plan=candidate;}
    }plan
}
/// Display the original languages whose entire preferred route is covered by
/// this exact compact plan. Reading the catalog never schedules an install,
/// inspects receipts, or counts a shared pivot as another source language.
fn covered_sources(plan:&[Route],to:&str)->Vec<&'static str>{
    let mut result=Vec::new();
    for physical in plan {
        let from=physical.pair().0;
        if !result.contains(&from) && Route::parse((from,to)).is_some_and(|r|
            r.legs().all(|leg|plan.iter().any(|p|p.legs().next()==Some(leg)))){
            result.push(from);
        }
    }
    result
}
pub(super) fn compact_sources(to:&str)->&'static [&'static str]{
    // One immutable calculation per destination, not on each UI refresh.
    static CACHE:[std::sync::OnceLock<Vec<&'static str>>;routes::LANGS.len()]=
        [const{std::sync::OnceLock::new()};routes::LANGS.len()];
    let key=selection(1,Some(to));
    let Some(index)=key.checked_sub(1)else{return &[];};
    CACHE[index as usize].get_or_init(||covered_sources(&library(key),to)).as_slice()
}

fn driver(session:u64,preset:u8){
    let Some(dir)=root() else{report(session,Progress{phase:Phase::Failed(8,false),..Progress::NEW});return;};
    let catalog=library(preset);
    // Fail closed on catalog drift. The default may never quietly grow above
    // 500 decimal MB of unique verified archive bytes, even on an empty install.
    if preset!=FULL_KEY && (catalog.is_empty() || transfer_bytes(&catalog)>COMPACT_CAP){
        report(session,Progress{phase:Phase::Failed(13,false),total:catalog.len(),..Progress::NEW});return;
    }
    let mut passes=0;
    while active(session){
        let scan=scan_at(&dir,&catalog);
        report(session,scan.p);if scan.pending.is_empty(){return;}
        let attempt=(||->Result<(),u8>{
            if !fits(disk_available(&dir),scan.p.space){return Err(12);}
            let mut slot=STATE.lock().map_err(|_|8u8)?;
            while active(session) && !can_schedule(slot.running.is_some(),WAITERS.load(Ordering::Acquire)){
                slot=WAKE.wait_timeout(slot,Duration::from_secs(1)).map_err(|_|8u8)?.0;
            }
            if !active(session){return Ok(());}
            let Some(route)=prefer(&scan.pending,slot.focus)else{return Ok(());};
            // Recheck because a waiting foreground operation may have installed it.
            let need=portable::missing(&dir,route);if need.empty(){return Ok(());}
            if let Some(code)=slot.blocked(&need,false,Instant::now()).or_else(||saved_block(&dir,&need,false)){
                return Err(code);
            }
            start(&mut slot,route,need,Some(session));
            while active(session) && slot.running==Some(route){
                slot=WAKE.wait_timeout(slot,Duration::from_secs(1)).map_err(|_|8u8)?.0;
            }
            // A foreground request may have already reclaimed the manager. The
            // next pass rescans files and checks resource-scoped setbacks either way.
            if let Some((r,code))=slot.failed{if r==route{return Err(code);}}
            Ok(())
        })();
        if let Err(code)=attempt{
            passes+=1;
            let again=passes<MAX_PASSES && matches!(code,2|3|10|12);
            report(session,Progress{phase:Phase::Failed(code,again),..scan.p});
            if !again{return;}
            let end=Instant::now()+RETRY;
            let Ok(mut slot)=STATE.lock()else{return;};
            while active(session) && Instant::now()<end{
                let Ok((m,_))=WAKE.wait_timeout(slot,end.saturating_duration_since(Instant::now()))else{return;};slot=m;
            }
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn full_library_is_18_artifacts_not_72_routes_and_counts_runtime_once(){
        let all=routes::full_catalog();let unique=all.iter().flat_map(|r|r.legs()).collect::<std::collections::HashSet<_>>();
        assert_eq!((all.len(),unique.len()),(18,18));
        assert_eq!(unique.iter().filter(|e|e.quality()).count(),2);
        for a in routes::LANGS{for b in routes::LANGS{if a!=b{for r in Route::options((a,b)){assert!(r.legs().all(|e|unique.contains(&e)));}}}}
        let clean=scan_with(&all,false,|_|panic!("missing runtime must not trust a model directory"));
        assert_eq!((clean.p.ready,clean.p.total,clean.p.remaining),(0,18,1_931_839_427));
        assert_eq!(clean.p.space,4_575_132_756);
    }
    #[test]fn compact_for_nine_targets_keeps_preferred_whole_routes_and_fits_500_decimal_mb(){
        for dest in routes::LANGS{
            let plan=library(selection(1,Some(dest)));
            assert!(!plan.is_empty());assert!(transfer_bytes(&plan)<=COMPACT_CAP);
            assert_eq!(plan.iter().collect::<std::collections::HashSet<_>>().len(),plan.len());
            let mut used=std::collections::HashSet::new();
            for src in ["en","ja","ru","zh"]{if let Some(r)=Route::parse((src,dest)){
                let legs=r.legs().collect::<Vec<_>>();
                if legs.iter().all(|leg|plan.iter().any(|p|p.legs().next()==Some(*leg))){used.extend(legs);}
            }}
            assert_eq!(used.len(),plan.len(),"no stranded partial pivot for {dest}");
        }
        let ru=library(selection(1,Some("ru")));let s=scan_with(&ru,false,|_|false);
        assert_eq!((ru.len(),s.p.remaining,s.p.space),(2,428_166_423,1_567_786_748));
        assert!(ru.contains(&Route::parse(("ja","ru")).unwrap()));
        assert!(ru.contains(&Route::parse(("en","ru")).unwrap()));
        assert!(ru.iter().all(|r|r.pair()!=("zh","en")));
        assert_eq!(selection(1,Some("xx")),0);assert!(library(0).is_empty());assert_eq!(library(FULL_KEY),routes::full_catalog());
    }
    #[test]fn compact_description_matches_installer_routes_even_when_already_ready(){
        for dest in routes::LANGS{
            let plan=library(selection(1,Some(dest)));
            let names=compact_sources(dest);
            for src in routes::LANGS{
                let covered=Route::parse((src,dest)).is_some_and(|r|r.legs().all(|l|
                    plan.iter().any(|pack|pack.legs().next()==Some(l))));
                assert_eq!(covered,names.contains(&src),"{src} → {dest}");
            }
            assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(),names.len());
            assert!(scan_with(&plan,true,|_|true).pending.is_empty());
            assert_eq!(names,compact_sources(dest),"ready disk packages still belong to the preset");
        }
        assert_eq!(compact_sources("ru"),["en","ja"]); // ZH does not fit the real budget.
        assert_eq!(compact_sources("en"),["ja","ru","zh"]);
        assert!(compact_sources("xx").is_empty());
        assert!(covered_sources(&[],"fr").is_empty());
        assert!(covered_sources(&[Route::parse(("ja","en")).unwrap()],"fr").is_empty(),"partial pivot is not French coverage");
    }
    #[test]fn resume_reuses_ready_pack_and_preserves_base_preferred_distinction(){
        let all=routes::full_catalog();
        let same=Route::options(("en","zh"));let ready=same[0];
        let partial=scan_with(&all,true,|r|r==ready);
        assert_eq!(partial.p.ready,1);assert!(!partial.pending.contains(&ready));assert!(partial.pending.contains(&same[1]));
        let expected=1_931_839_427-routes::RUNTIME_BYTES-ready.legs().next().unwrap().model().unwrap().bytes;
        assert_eq!(partial.p.remaining,expected);
        let done=scan_with(&all,true,|_|true);
        assert!(done.pending.is_empty());assert_eq!((done.p.ready,done.p.remaining,done.p.space),(18,0,0));
    }
    #[test]fn owned_disk_fixture_recovers_whole_partial_and_corrupt_packs_without_fetch_or_execution(){
        use std::fs;
        let temp=std::env::temp_dir().join(format!("wb-preload-fixture-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&temp).unwrap();let root=temp.canonicalize().unwrap();
        struct Owned(PathBuf);impl Drop for Owned{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _owned=Owned(root.clone());
        let all=library(FULL_KEY);let core=library(selection(1,Some("ru")));
        let state=|catalog:&[Route]|scan_at(&root,catalog).p;
        let empty=full_preview_in(&root);
        assert_eq!((empty.ready,empty.total,empty.archive_bytes,empty.required_free_bytes),(0,18,1_931_839_427,4_575_132_756));
        assert_eq!(fs::read_dir(&root).unwrap().count(),0,"preview must never create files");
        assert_eq!(state(&core).ready,0);let home=root.join("translator-v2");
        fs::create_dir_all(home.join("models")).unwrap();fs::create_dir(home.join("packages")).unwrap();
        for n in ["python.exe","python314.dll","python314.zip","UPSTREAM-SHA256.tsv"]{fs::write(home.join(n),b"synthetic: never executed").unwrap();}
        fs::write(home.join("worker.py"),include_bytes!("../portable_worker.py")).unwrap();
        fs::write(home.join("ready"),routes::RUNTIME_MARKER).unwrap();
        fs::write(home.join("python314._pth"),b"python314.zip\n.\npackages\n").unwrap();
        let qual=home.join("quality-v1");fs::create_dir_all(qual.join("models")).unwrap();
        fs::write(qual.join("ready"),routes::QUALITY_MARKER).unwrap();
        for (i,&r) in all.iter().enumerate(){
            let e=r.legs().next().unwrap();let m=e.model().unwrap();
            let d=if e.quality(){&qual}else{&home}.join("models").join(e.code());
            fs::create_dir_all(d.join("model")).unwrap();fs::write(d.join("model/model.bin"),b"fixture").unwrap();
            for n in ["metadata.json","SOURCE.tsv","sentencepiece.model"]{fs::write(d.join(n),b"fixture").unwrap();}
            fs::write(d.join("ARCHIVE-SHA256"),format!("{}\n",m.digest)).unwrap();
            assert_eq!(state(&all).ready,i,"stage without a ready marker must not count");
            fs::write(d.join("ready"),routes::marker(e,m)).unwrap();assert_eq!(state(&all).ready,i+1);
        }
        let ready=state(&core);assert_eq!((ready.ready,ready.total,ready.remaining),(2,2,0));
        assert_eq!(state(&all).remaining,0);assert_eq!(state(&all).remaining,0,"fresh scan must reuse disk state");
        let done=full_preview_in(&root);assert_eq!((done.ready,done.total,done.archive_bytes,done.required_free_bytes),(18,18,0,0));
        let bad=qual.join("models/ja-ru");fs::write(bad.join("ARCHIVE-SHA256"),b"bad hash\n").unwrap();
        assert_eq!((state(&core).ready,state(&all).remaining),(1,288_618_087));
        let partial=full_preview_in(&root);
        assert_eq!((partial.ready,partial.total,partial.archive_bytes,partial.required_free_bytes),(17,18,288_618_087,1_288_690_076));
        let e=Route::parse(("ja","ru")).unwrap().legs().next().unwrap();
        fs::write(bad.join("ARCHIVE-SHA256"),format!("{}\n",e.model().unwrap().digest)).unwrap();
        fs::write(bad.join("model/model.bin"),b"").unwrap();assert_eq!(state(&core).ready,1);
        fs::write(home.join("python314._pth"),b"wrong path").unwrap();assert_eq!(state(&all).ready,0);
    }
    #[test]fn explicit_full_retry_does_not_restart_a_live_session_or_override_consent(){
        let failed=Progress{phase:Phase::Failed(12,true),..Progress::NEW};
        assert!(may_retry_full(FULL_KEY,7,Some((7,failed))));
        assert!(!may_retry_full(1,7,Some((7,failed))));assert!(!may_retry_full(0,7,Some((7,failed))));
        assert!(!may_retry_full(FULL_KEY,8,Some((7,failed))));assert!(!may_retry_full(FULL_KEY,7,None));
        for phase in [Phase::Scan,Phase::Working,Phase::Done]{assert!(!may_retry_full(FULL_KEY,7,Some((7,Progress{phase,..failed}))));}
    }
    #[test]fn session_gives_foreground_priority_coalesces_work_and_fails_closed_on_space(){
        let all=routes::full_catalog();let f=Route::parse(("uk","de")).unwrap();
        assert_eq!(prefer(&all,Some(f)).unwrap().pair(),("uk","en"));
        let rest=all.into_iter().filter(|r|r.pair()!=("uk","en")).collect::<Vec<_>>();
        assert_eq!(prefer(&rest,Some(f)).unwrap().pair(),("en","de"));
        assert!(can_schedule(false,0));assert!(!can_schedule(true,0));assert!(!can_schedule(false,1));
        assert!(!fits(None,100));assert!(!fits(Some(99),100));assert!(fits(Some(100),100));assert!(fits(None,0));
        assert!(!active(SESSION.load(Ordering::Acquire)),"unit tests never dispatch a real full download");
    }
}

#[test]
fn pack_progress_resets_for_scan_and_never_treats_failed_as_ready(){
    let helper=ModelProgress::Active{key:18,percent:Some(58)};
    assert_eq!(phase_progress(7,Phase::Scan,Some(helper)),ModelProgress::Active{key:15,percent:None});
    assert_eq!(phase_progress(7,Phase::Working,Some(helper)),helper);
    assert_eq!(phase_progress(8,Phase::Working,None),ModelProgress::Active{key:17,percent:None});
    assert_eq!(phase_progress(8,Phase::Failed(2,true),Some(helper)),ModelProgress::Hidden);
    assert_eq!(phase_progress(8,Phase::Done,None),ModelProgress::Ready);
}
