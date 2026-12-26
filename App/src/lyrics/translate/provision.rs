//! First-use installation of the pinned, free, on-device language models.
//! Never pass song information, credentials, command strings or user paths
//! to the preparer. A song skip cancels its waiter, not a shared download.
use super::*;
use std::fs::{File,OpenOptions};
use std::io::{BufRead,BufReader,Read,Write};
use std::os::windows::{fs::OpenOptionsExt,process::CommandExt};
use std::path::{Path,PathBuf};
use std::process::{Command,Stdio};
use std::sync::atomic::{AtomicU8,Ordering};

mod preload;
/// Read-only, on explicit Details only. Reuse the real planner (including its 500-MB cap).
pub(super) fn selection_legs(mode:u32,target:Option<&str>)->Vec<routes::Leg>{
    let set=if mode==0{STATE.lock().ok().and_then(|s|s.focus).into_iter().collect()}
            else{preload::selection_catalog(mode,target)};
    let mut out=Vec::new();for r in set{for leg in r.legs(){if !out.contains(&leg){out.push(leg);}}}out
}
pub(super) fn compact_sources(to:&str)->&'static [&'static str]{preload::compact_sources(to)}

const HELPER:&[u8]=include_bytes!(concat!(env!("OUT_DIR"),"/wavebar-prepare.exe"));
const LIMIT:Duration=Duration::from_secs(30*60);
const RETRY_DELAY:Duration=Duration::from_secs(60);
const BEFORE:&str="Офлайн-перевод бесплатный: выберите загрузку для песни, набор для выбранного языка (до 500 МБ) или 9 языков (до 1,94 ГБ). Для распаковки нужно больше места.";
static MAINTENANCE:AtomicBool=AtomicBool::new(false);
pub(super) fn maintenance_active()->bool{MAINTENANCE.load(Ordering::Acquire)}
// Local install discriminator; other copies, profiles and translation preferences remain unchanged.
static PAUSED:AtomicU8=AtomicU8::new(0);
fn pause_key()->Option<String>{let e=std::env::current_exe().ok()?;Some(format!("ModelDownloadPauseV1_{:016x}",crate::registration::tag(e.parent()?.to_str()?)))}
fn paused()->bool{
   let cached=PAUSED.load(Ordering::Acquire);if cached!=0{return cached==2;}
   #[cfg(test)] return false;
   #[cfg(not(test))] {let p=pause_key().and_then(|k|crate::registration::get_setting(&k)).unwrap_or(0)!=0;
      let _=PAUSED.compare_exchange(0,if p{2}else{1},Ordering::AcqRel,Ordering::Acquire);PAUSED.load(Ordering::Acquire)==2}
}
pub(super) fn set_paused(on:bool)->bool{
  if on==paused(){return true;}
  #[cfg(not(test))] {let Some(k)=pause_key()else{return false;};if !crate::registration::set_setting(&k,on as u32){return false;}}
  PAUSED.store(if on{2}else{1},Ordering::Release);true
}
static ENABLED:AtomicBool=AtomicBool::new(false);
static EPOCH:AtomicU64=AtomicU64::new(0);
static TASK:AtomicU64=AtomicU64::new(0);
static ACTIVE_LEG:AtomicU8=AtomicU8::new(0);
// UI telemetry only; the worker's task token prevents a delayed line from
// an old helper from changing the current plan or claiming a known percent.
#[derive(Clone,Copy,PartialEq,Eq)]
struct Readout {task:u64,planned:u64,percent:Option<u8>}
static READOUT:Mutex<Readout>=Mutex::new(Readout{task:0,planned:0,percent:None});
fn readout()->Readout{READOUT.lock().map_or(Readout{task:0,planned:0,percent:None},|v|*v)}
fn report_readout(task:u64,change:impl FnOnce(&mut Readout)){
    if let Ok(mut v)=READOUT.lock(){if v.task==task{
        let old=*v;change(&mut v);if old!=*v{REV.fetch_add(1,Ordering::AcqRel);}
    }}
}
static REV:AtomicU64=AtomicU64::new(0);
static NOTIFY:AtomicBool=AtomicBool::new(false);
static SEQ:AtomicU64=AtomicU64::new(0);
#[cfg(test)]
static REAL_QA:AtomicBool=AtomicBool::new(false);

#[derive(Copy,Clone,Debug,PartialEq,Eq)]
enum Resource { Runtime, Edge(routes::Leg) }
#[derive(Copy,Clone)]
struct Setback{resource:Resource,at:Instant,code:u8}
struct Manager{
    running:Option<routes::Route>,background:bool,focus:Option<routes::Route>,last_notice:Option<routes::Route>,
    failed:Option<(routes::Route,u8)>,setbacks:Vec<Setback>,
    ui_epoch:u64,ui_session:Option<u64>,ui_ready:Option<(u64,routes::Route)>,
}
impl Manager{
    const fn new()->Self{Self{running:None,background:false,focus:None,last_notice:None,failed:None,setbacks:Vec::new(),ui_epoch:0,ui_session:None,ui_ready:None}}
    fn blocked(&self,need:&portable::Missing,manual:bool,now:Instant)->Option<u8>{
        self.setbacks.iter().find(|f|{
            let relevant=match f.resource{Resource::Runtime=>need.runtime,Resource::Edge(e)=>need.legs.contains(&e)};
            relevant && now.saturating_duration_since(f.at)<retry_wait(manual)
        }).map(|f|f.code)
    }
    fn setback(&mut self,need:&portable::Missing,stage:Option<routes::Leg>,code:u8)->Option<Resource>{
        // A missing shared runtime is one failure across all songs. A failed
        // language leg does not block unrelated already-usable or new pairs.
        let now=Instant::now();
        // The helper installs edges sequentially in route order. A failure on
        // the first edge cannot also mark an unattempted second edge as failed.
        let resource=if need.runtime{Some(Resource::Runtime)}else{stage.filter(|e|need.legs.contains(e))
            .or_else(||need.legs.first().copied()).map(Resource::Edge)};
        if let Some(resource)=resource{
            self.setbacks.retain(|f|f.resource!=resource);
            self.setbacks.push(Setback{resource,at:now,code});
        }resource
    }
}
// An application-owned, bounded receipt under the already verified runtime.
// Contains a timestamp and public error code only, never track information.
// A different model digest gets a different receipt; unrelated data is never overwritten.
fn retry_name(edge:routes::Leg)->Option<String>{
    edge.quality().then_some(())?;let m=edge.model()?;
    Some(format!(".wavebar-quality-retry-v1-{}-{}.txt",edge.code(),m.digest))
}
fn parse_retry(bytes:&[u8])->Option<(u64,u8)>{
    let t=std::str::from_utf8(bytes).ok()?.strip_prefix("wavebar-model-retry-v1\n")?.strip_suffix('\n')?;
    let (a,b)=t.split_once(' ')?;let ts=a.parse().ok()?;let code=b.parse().ok()?;
    (matches!(code,2..=12)).then_some((ts,code))
}
fn unix_seconds()->u64{std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0,|t|t.as_secs())}
fn retry_wait(manual:bool)->Duration{if manual{RETRY_DELAY}else{Duration::from_secs(30*60)}}
fn retry_due(record:(u64,u8),manual:bool,now:u64)->Option<u8>{
    (record.0<=now.saturating_add(300) && now.saturating_sub(record.0)<retry_wait(manual).as_secs()).then_some(record.1)
}
fn read_stamped(f:&mut File)->Option<(u64,u8)>{
    use std::os::windows::fs::MetadataExt;
    let m=f.metadata().ok()?;if !m.is_file() || m.file_attributes()&0x400!=0 || m.len()>80{return None;}
    let mut bytes=Vec::new();f.take(81).read_to_end(&mut bytes).ok()?;parse_retry(&bytes)
}
fn saved_block(root:&Path,need:&portable::Missing,manual:bool)->Option<u8>{
    let (dir,_,_)=portable::valid_bundle(root)?;let now=unix_seconds();
    need.legs.iter().find_map(|&e|{
        let p=portable::inside(&dir,&retry_name(e)?)?;
        let mut f=OpenOptions::new().read(true).share_mode(1).custom_flags(0x0020_0000).open(p).ok()?;
        retry_due(read_stamped(&mut f)?,manual,now)
    })
}
fn save_setback(root:&Path,edge:routes::Leg,code:u8){
    use std::io::{Seek,SeekFrom};
    let Some(name)=retry_name(edge)else{return;};let Some((dir,_,_))=portable::valid_bundle(root)else{return;};
    let now=unix_seconds();if now==0{return;}
    let record=format!("wavebar-model-retry-v1\n{now} {code}\n");let path=dir.join(&name);
    if let Ok(mut f)=OpenOptions::new().write(true).create_new(true).share_mode(0).open(&path){
        let _=f.write_all(record.as_bytes());return;
    }
    let Some(p)=portable::inside(&dir,&name)else{return;};
    let Ok(mut f)=OpenOptions::new().read(true).write(true).share_mode(0).custom_flags(0x0020_0000).open(p)else{return;};
    if read_stamped(&mut f).is_some()&&f.seek(SeekFrom::Start(0)).is_ok(){
        if f.write_all(record.as_bytes()).is_ok(){let _=f.set_len(record.len() as u64);}
    }
}
static STATE:Mutex<Manager>=Mutex::new(Manager::new());
static WAKE:Condvar=Condvar::new();
pub(super) fn full_plan_preview()->Option<FullPlanPreview>{Some(preload::full_preview_in(&root()?))}
pub(super) fn retry_full_preparation(){preload::retry_failed_full();}
pub(super) fn configure(on:bool,preset:u32,target:Option<&str>){
    if ENABLED.swap(on,Ordering::AcqRel)!=on {EPOCH.fetch_add(1,Ordering::AcqRel);if !on{NOTIFY.store(false,Ordering::Release);}WAKE.notify_all();}
    preload::configure(if on && allowed(){preset}else{0},target);
}
fn allowed()->bool{
    #[cfg(test)]
    if !REAL_QA.load(Ordering::Acquire){return false;}
    !maintenance_active() && !paused() && ENABLED.load(Ordering::Acquire) && !local_only() &&
        std::env::var("WAVEBAR_OFFLINE_AUTODOWNLOAD").as_deref()!=Ok("0")
}
fn supports(pair:(&str,&str))->bool{routes::Route::parse(pair).is_some_and(|r|r.released())}
fn failure(code:u8)->&'static str{match code{
    2=>"Проверьте сеть, свободное место и право записи в папке WaveBar.",
    3=>"Установка уже выполняется другим экземпляром.",
    4=>"Офлайн-перевод требует Windows 10/11 x64.",
    5=>"Не хватает Microsoft Visual C++ x64; системные компоненты не устанавливались.",
    6=>"Найдена неизвестная папка translator-v2 или пакета. WaveBar её не заменил.",
    7=>"Проверка локального движка/модели не прошла. Проверьте Microsoft Visual C++ x64 и совместимость процессора.",
    10=>"Истекло время подготовки. Нажмите Translate для повторной попытки.",
    11=>"Для этой пары нет проверенной бесплатной модели.",
    12=>crate::loc::tr("Не хватает свободного места на диске с WaveBar. Освободите место и повторите поиск перевода."),
    8=>"Нужны Windows x64, .NET Framework 4.7.2+ и доступная для записи папка WaveBar.",
    _=>"Загруженные файлы не прошли проверку.",
}}
fn ui_bytes_label(ui:u32,b:u64)->String{
    if b==0{crate::loc::local(ui,"из проверенного локального кэша").into()}
    else{crate::loc::local(ui,"до {mb} МБ").replace("{mb}",&b.div_ceil(1_000_000).to_string())}
}
pub(super) fn focus(pair:(&str,&str)){
    if let Ok(mut m)=STATE.lock(){let r=routes::Route::parse(pair);if m.focus!=r{m.focus=r;REV.fetch_add(1,Ordering::AcqRel);}}
}
fn route_progress(task:u64,known:bool,percent:u8)->ModelProgress{
    ModelProgress::Active{key:task.wrapping_mul(2),percent:known.then_some(percent.min(100))}
}
fn preparation_label(ui:u32,route:&str,size:&str,percent:Option<u8>)->String{
    let key=match percent{
        None=>"Подготовка {route}: {size}. Проверяем данные… Чтобы отменить, выключите перевод.",
        Some(100)=>"Подготовка {route}: {size}, 100%. Проверка и установка ещё идут.",
        _=>"Подготовка {route}: {size}, {percent}%. Чтобы отменить, выключите перевод.",
    };
    crate::loc::local(ui,key).replace("{route}",route).replace("{size}",size)
        .replace("{percent}",&percent.unwrap_or(0).to_string())
}
/// Text and bar share this one display-only snapshot. An old canceled worker
/// cannot lend its percentage to a new package selection or a disabled route.
pub(super) fn display()->(Option<String>,ModelProgress,bool){
    if !allowed(){return (None,ModelProgress::Hidden,false)}
    let Ok(s)=STATE.lock()else{return (None,ModelProgress::Hidden,false)};
    let epoch=EPOCH.load(Ordering::Acquire);
    let live=s.running.filter(|_|s.ui_epoch==epoch&&s.ui_session.is_none_or(preload::active));
    let current=readout();
    let progress=route_progress(current.task,current.percent.is_some(),current.percent.unwrap_or(0));
    let operation=if let Some(r)=live{
        let ModelProgress::Active{percent,..}=progress else{unreachable!()};
        Some((preparation_label(crate::loc::current(),&r.label(),&ui_bytes_label(crate::loc::current(),current.planned),percent),progress))
    }else if s.running.is_none(){
        s.failed.filter(|(r,_)|s.focus.is_some_and(|f|r.pair()==f.pair())).map(|(r,code)|
            (crate::loc::tr("Офлайн {route}: {reason}").replace("{route}",&r.label()).replace("{reason}",crate::loc::tr(failure(code))),ModelProgress::Hidden))
    }else{None};
    // Keep the existing foreground-before-plan precedence.
    let chosen=if !s.background && operation.is_some(){operation}else{
        preload::display(live.map(|r|(r,progress))).or(operation)
    };
    if let Some((text,bar))=chosen{return (Some(text),bar,live.is_some());}
    if s.ui_ready.is_some_and(|(e,r)|e==epoch&&s.focus.is_some_and(|f|f.pair()==r.pair())){
        return (Some(crate::loc::tr("Подготовка моделей завершена.").into()),ModelProgress::Ready,false)
    }
    (None,ModelProgress::Hidden,live.is_some())
}
pub(super) fn first_hint()->&'static str{crate::loc::tr(BEFORE)}

#[test]
fn offline_hint_is_localized_for_every_interface() {
    for &id in &crate::loc::IDS[1..] {
        let text = crate::loc::local(id, BEFORE);
        if id != 2 {
            assert_ne!(text, BEFORE);
            assert_ne!(crate::loc::local(id, "Перевод выключен"), "Перевод выключен");
        }
        assert!(text.contains("500") && text.replace(',', ".").contains("1.94"));
    }
}
pub(super) fn revision()->u64{REV.load(Ordering::Acquire)}
pub(super) fn take_start_notice()->Option<String>{
    if !NOTIFY.swap(false,Ordering::AcqRel){return None;}
    let r=STATE.lock().ok()?.last_notice?;
    let ui=crate::loc::current();
    Some(crate::loc::local(ui,"Модели {route}: {size}. Бесплатно. Чтобы отменить, выключите перевод в настройках.")
        .replace("{route}",&r.label()).replace("{size}",&ui_bytes_label(ui,readout().planned)))
}
pub(super) fn preparing()->bool{STATE.lock().is_ok_and(|s|s.running.is_some())}
fn installed(root:&Path,r:routes::Route)->bool{portable::missing(root,r).empty()}
fn root()->Option<PathBuf>{std::env::current_exe().ok()?.canonicalize().ok()?.parent().map(Path::to_owned)}

struct Artifact{path:PathBuf,lock:Option<File>}
impl Drop for Artifact{fn drop(&mut self){drop(self.lock.take());let _=std::fs::remove_file(&self.path);}}
fn stage_helper(root:&Path)->Result<Artifact,u8>{
    let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let path=root.join(format!(".WaveBar-Prepare-v2-{}-{stamp}-{}.exe",std::process::id(),SEQ.fetch_add(1,Ordering::AcqRel)));
    let mut f=OpenOptions::new().create_new(true).write(true).share_mode(0).open(&path).map_err(|_|2u8)?;
    let mut a=Artifact{path,lock:None};
    f.write_all(HELPER).and_then(|_|f.sync_all()).map_err(|_|2u8)?;
    drop(f);
    // Keep an open read-only handle that denies new writes, rename and deletion
    // between our byte-for-byte verification and child exit.
    let mut hold=OpenOptions::new().read(true).share_mode(1).open(&a.path).map_err(|_|8u8)?;
    if hold.metadata().map_err(|_|8u8)?.len()!=HELPER.len() as u64{return Err(9);}
    let mut bytes=Vec::new();hold.read_to_end(&mut bytes).map_err(|_|8u8)?;
    if bytes!=HELPER{return Err(9);}
    a.lock=Some(hold);Ok(a)
}

fn run(epoch:u64,route:routes::Route,task:u64,background:Option<u64>)->Result<(),u8>{
    let active=||allowed() && EPOCH.load(Ordering::Acquire)==epoch && background.is_none_or(preload::active);
    if !active(){return Err(0);}
    let root=root().ok_or(8u8)?;
    if installed(&root,route){return Ok(());}
    let a=stage_helper(&root)?;
    if !active(){return Err(0);}
    let image=portable::native_path(&a.path).ok_or(8u8)?;
    let cwd=portable::native_path(&root).ok_or(8u8)?;
    let mut cmd=Command::new(image);
    let (from,to)=route.pair();
    cmd.args(["--source",from,"--target",to,"--route",route.mode()]).current_dir(cwd)
        .creation_flags(0x0800_0000 | if background.is_some(){0x0000_4000}else{0}).env_clear()
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    for name in ["SystemRoot","WINDIR","TEMP","TMP"]{
        if let Some(v)=std::env::var_os(name){cmd.env(name,v);}
    }
    if background.is_some(){cmd.env("WAVEBAR_INSTALL_BACKGROUND","1");}
    let mut child=cmd.spawn().map_err(|_|8u8)?;
    if let Some(pipe)=child.stdout.take(){
        let _=std::thread::Builder::new().name("offline-setup-progress".into()).spawn(move||{
            for line in BufReader::new(pipe.take(64*1024)).lines().map_while(Result::ok){
                if let Some(code)=line.strip_prefix("stage "){
                    let ordinal=route.legs().position(|edge|edge.stage()==code).map_or(0,|i|i as u8+1);
                    if TASK.load(Ordering::Acquire)==task && EPOCH.load(Ordering::Acquire)==epoch {ACTIVE_LEG.store(ordinal,Ordering::Release);}
                }
                if let Some(n)=line.strip_prefix("plan ").and_then(|v|v.parse::<u64>().ok()).filter(|n|*n<=3*1024*1024*1024){
                    if TASK.load(Ordering::Acquire)==task && EPOCH.load(Ordering::Acquire)==epoch{report_readout(task,|v|v.planned=n);}
                }
                if let Some(p)=line.strip_prefix("progress ").and_then(|x|x.trim().parse::<u8>().ok()).filter(|p|*p<=100){
                    if TASK.load(Ordering::Acquire)==task && EPOCH.load(Ordering::Acquire)==epoch {report_readout(task,|v|v.percent=Some(p));}
                }
            }
        });
    }
    let end=Instant::now()+LIMIT;
    loop{
        let code=if !active(){Some(0)}else if Instant::now()>=end{Some(10)}else{None};
        if let Some(code)=code{let _=child.kill();let _=child.wait();return Err(code);}
        match child.try_wait(){
            Ok(Some(s))=>{let code=s.code().unwrap_or(-1);return if code==0 && installed(&root,route){Ok(())}else{Err(match code{0=>9,2..=7|11|12=>code as u8,_=>8})};}
            Ok(None)=>std::thread::sleep(Duration::from_millis(100)),
            Err(_)=>{let _=child.kill();let _=child.wait();return Err(8);}
        }
    }
}
fn start(slot:&mut Manager,route:routes::Route,need:portable::Missing,background:Option<u64>){
    slot.running=Some(route);slot.background=background.is_some();if background.is_none(){slot.last_notice=Some(route);}slot.failed=None;
    // The new readout is installed with the task token below.
    if background.is_none(){NOTIFY.store(true,Ordering::Release);}
    REV.fetch_add(1,Ordering::AcqRel);
    let epoch=EPOCH.load(Ordering::Acquire);
    slot.ui_epoch=epoch;slot.ui_session=background;slot.ui_ready=None;
    let task=TASK.fetch_add(1,Ordering::AcqRel)+1;
    if let Ok(mut v)=READOUT.lock(){*v=Readout{task,planned:need.upper_bytes(),percent:None};}
    ACTIVE_LEG.store(0,Ordering::Release);
    let for_worker=need.clone();
    if std::thread::Builder::new().name("offline-translation-setup".into()).spawn(move||{
        let result=run(epoch,route,task,background);
        let remaining=root().map(|base|portable::missing(&base,route)).unwrap_or_else(||for_worker.clone());
        if let Ok(mut s)=STATE.lock(){
            s.running=None;
            match result{
                Ok(())=>{
                    s.setbacks.retain(|v|match v.resource{Resource::Runtime=>false,Resource::Edge(e)=>!route.legs().any(|a|a==e)});
                    s.failed=None;s.ui_ready=Some((epoch,route));log("offline route ready");
                }
                Err(0)=>(),
                Err(code)=>{let stage=ACTIVE_LEG.load(Ordering::Acquire).checked_sub(1).and_then(|i|route.legs().nth(i as usize));
                    let resource=s.setback(&remaining,stage,code);
                    if let (Some(Resource::Edge(e)),Some(root))=(resource,root()){save_setback(&root,e,code);}
                    s.failed=Some((route,code));log(failure(code));}
            }
            REV.fetch_add(1,Ordering::AcqRel);WAKE.notify_all();
        }
    }).is_err(){slot.running=None;slot.setback(&need,None,8);slot.failed=Some((route,8));REV.fetch_add(1,Ordering::AcqRel);WAKE.notify_all();}
}
pub(super) fn skip_prefetch(pair:(&str,&str))->bool{
    // Prefetch must not download packs for a song the user may never play.
    allowed() && supports(pair) && !portable::available(pair)
}
pub(super) fn ensure(pair:(&str,&str),q:&Queue,manual:bool)->Result<(),Problem>{
    if cancelled(q,0) || local_only(){return Err(Problem::Cancelled);}
    if !allowed(){return Ok(());}
    let dir=root().ok_or(Problem::Unavailable)?;
    for route in routes::Route::options(pair){
        ensure_route(route,q,manual)?;
        if installed(&dir,route){break;}
    }Ok(())
}
pub(super) fn ensure_route(route:routes::Route,q:&Queue,manual:bool)->Result<(),Problem>{
    if cancelled(q,0)||local_only(){return Err(Problem::Cancelled);}
    if !allowed()||!route.released(){return Ok(());}
    let dir=root().ok_or(Problem::Unavailable)?;
    if installed(&dir,route){return Ok(());}
    let _priority=preload::Foreground::acquire();
    let mut slot=STATE.lock().map_err(|_|Problem::Unavailable)?;
    loop{
        if cancelled(q,0) || local_only() || !ENABLED.load(Ordering::Acquire){return Err(Problem::Cancelled);}
        if slot.running.is_some(){
            // All waiters share one installer. Cancelled tracks never queue a
            // subsequent download. A remaining waiter rechecks its own legs.
            slot=WAKE.wait_timeout(slot,Duration::from_millis(100)).map_err(|_|Problem::Unavailable)?.0;continue;
        }
        let need=portable::missing(&dir,route);
        if need.empty(){return Ok(());}
        if let Some(code)=slot.blocked(&need,manual,Instant::now()).or_else(||saved_block(&dir,&need,manual)){
            slot.background=false;slot.failed=Some((route,code));return Ok(());
        }
        start(&mut slot,route,need,None);
    }
}
/// Run only after an explicit UI confirmation, on a worker, never on WM_COMMAND's UI thread.
/// The UI should turn automatic preparation off before starting and offer re-download afterwards.
pub(super) fn remove_language_packs()->Result<(u64,u64), &'static str>{
    if MAINTENANCE.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).is_err(){return Err("busy");}
    struct Hold;impl Drop for Hold{fn drop(&mut self){MAINTENANCE.store(false,Ordering::Release);REV.fetch_add(1,Ordering::AcqRel);WAKE.notify_all();}}
    let _hold=Hold;
    if !set_paused(true){return Err("pause");}
    shutdown();
    if preparing(){return Err("busy");}
    let end=Instant::now()+Duration::from_secs(3);
    while portable::worker_busy(){if Instant::now()>=end{return Err("busy");}std::thread::sleep(Duration::from_millis(20));}
    let base=root().ok_or("path")?;let artifact=stage_helper(&base).map_err(|_|"helper")?;
    let image=portable::native_path(&artifact.path).ok_or("path")?;
    let cwd=portable::native_path(&base).ok_or("path")?;
    let mut cmd=Command::new(image);cmd.arg("--remove-language-packs").current_dir(cwd).env_clear().creation_flags(0x0800_0000)
       .stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped());
    for name in ["SystemRoot","WINDIR","TEMP","TMP"]{if let Some(v)=std::env::var_os(name){cmd.env(name,v);}}
    let output=cmd.output().map_err(|_|"helper")?;
    if !output.status.success(){return Err(if output.status.code()==Some(3){"busy"}else{"incomplete"});}
    let txt=std::str::from_utf8(&output.stdout).map_err(|_|"reply")?;
    let mut fields=txt.split_whitespace();
    if fields.next()!=Some("removed"){return Err("reply");}
    let n=fields.next().and_then(|v|v.parse().ok()).ok_or("reply")?;
    let bytes=fields.next().and_then(|v|v.parse().ok()).ok_or("reply")?;
    if fields.next().is_some(){return Err("reply");}
    if let Ok(mut s)=STATE.lock(){s.ui_ready=None;s.failed=None;s.setbacks.clear();}
    Ok((n,bytes))
}
pub(super) fn shutdown(){
    configure(false,0,None);
    if let Ok(s)=STATE.lock(){let _unused=WAKE.wait_timeout_while(s,Duration::from_secs(2),|s|s.running.is_some());}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn preferred_download_retry_survives_restart_and_is_bounded(){
        let t=1_000_000;let r=parse_retry(b"wavebar-model-retry-v1\n1000000 2\n").unwrap();
        assert_eq!(retry_due(r,false,t+120),Some(2));assert_eq!(retry_due(r,true,t+120),None);
        assert_eq!(retry_due(r,false,t+1801),None);assert_eq!(retry_due(r,false,t-1000),None);
        assert!(parse_retry(b"unowned file").is_none());
        let high=routes::Route::parse(("en","zh")).unwrap().legs().next().unwrap();
        assert!(retry_name(high).unwrap().contains(high.model().unwrap().digest));
    }
    #[test]
    fn released_english_edges_reuse_dependencies_and_scope_retry_cooldowns(){
        let now=Instant::now();
        let en_fr=routes::Route::parse(("en","fr")).unwrap().legs().next().unwrap();
        let ja_en=routes::Route::parse(("ja","en")).unwrap().legs().next().unwrap();
        let fr_en=routes::Route::parse(("fr","en")).unwrap().legs().next().unwrap();
        let pivot=portable::Missing{runtime:false,legs:vec![ja_en,en_fr]};
        let unrelated=portable::Missing{runtime:false,legs:vec![fr_en]};
        let mut state=Manager::new();
        assert_eq!(state.blocked(&pivot,false,now),None);
        state.setback(&pivot,Some(ja_en),2);
        assert_eq!(state.blocked(&portable::Missing{runtime:false,legs:vec![en_fr]},false,now),None);
        assert_eq!(state.blocked(&pivot,false,now+RETRY_DELAY),Some(2));
        assert_eq!(state.blocked(&unrelated,false,now),None);
        assert_eq!(state.blocked(&pivot,true,now),Some(2));
        assert_eq!(state.blocked(&pivot,true,now+RETRY_DELAY+Duration::from_secs(1)),None);
        let runtime=portable::Missing{runtime:true,legs:vec![fr_en]};
        state.setback(&runtime,None,5);
        assert_eq!(state.blocked(&runtime,false,now),Some(5));
        assert_eq!(state.blocked(&unrelated,false,now),None);
        assert_ne!(failure(7),failure(10));assert!(!failure(12).is_empty());
        assert!(!allowed(),"ordinary tests must not start a package download");
    }
    #[test]
    fn preparer_uses_only_embedded_verified_new_file_never_a_neighboring_program(){
        let dir=std::env::temp_dir().join(format!("wb-helper-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let other=dir.join("WaveBar-Prepare.exe");
        std::fs::write(&other,b"existing fixture, never run").unwrap();
        let h=stage_helper(&dir).unwrap();
        assert_ne!(h.path,other);
        assert!(HELPER.starts_with(b"MZ"));
        assert_eq!(std::fs::read(&h.path).unwrap().as_slice(),HELPER);
        assert!(std::fs::write(&h.path,b"replaced").is_err(),"the verified image is locked until its process exits");
        let p=h.path.clone();drop(h);
        assert!(!p.exists());
        assert_eq!(std::fs::read(&other).unwrap(),b"existing fixture, never run");
        std::fs::remove_file(other).unwrap();std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    #[ignore="May fetch pinned official assets; needs explicit opt-in and a clean, marked private QA directory"]
    fn native_on_demand_coalesces_en_fr_then_adds_only_ja_en_for_french_pivot(){
        assert_eq!(std::env::var("WAVEBAR_QA_ALLOW_FIRST_USE").as_deref(),Ok("1"));
        let dir=root().unwrap();
        assert_eq!(std::fs::read(dir.join("wavebar-first-use-test.ok")).unwrap().as_slice(),b"private synthetic first-use check\n");
        assert!(!dir.join("translator-v2").exists(),"use a clean private QA staging directory");
        REAL_QA.store(true,Ordering::Release);configure(true,0,None);
        let q=Queue::auxiliary();
        let route=routes::Route::parse(("en","fr")).unwrap();
        let pivot=routes::Route::parse(("ja","fr")).unwrap();
        assert!(route.released() && pivot.released());
        let seq=SEQ.load(Ordering::Acquire);
        std::thread::scope(|s|{
            let a=s.spawn(||ensure(route.pair(),&q,false));
            let b=s.spawn(||ensure(route.pair(),&q,false));
            assert!(a.join().unwrap().is_ok() && b.join().unwrap().is_ok());
        });
        assert!(installed(&dir,route),"{}",display().0.unwrap_or_default());
        assert_eq!(SEQ.load(Ordering::Acquire)-seq,1,"duplicate helper invocation");
        let models=dir.join("translator-v2").join("models");
        let list=||{
            let mut out:Vec<String>=std::fs::read_dir(&models).unwrap().flatten()
                .filter(|f| f.file_type().is_ok_and(|t|t.is_dir())).map(|f|f.file_name().to_string_lossy().into_owned()).collect();
            out.sort();out
        };
        assert_eq!(list(),["en-fr"],"first launch installed unrelated models");
        let marker=models.join("en-fr").join("ready");
        let before_time=std::fs::metadata(&marker).unwrap().modified().unwrap();
        let before_marker=std::fs::read(&marker).unwrap();
        assert_eq!(portable::missing(&dir,pivot).legs.len(),1);
        ensure(pivot.pair(),&q,false).unwrap();
        assert!(installed(&dir,pivot),"{}",display().0.unwrap_or_default());
        assert_eq!(SEQ.load(Ordering::Acquire)-seq,2);
        assert_eq!(list(),["en-fr","ja-en"]);
        assert_eq!(std::fs::metadata(&marker).unwrap().modified().unwrap(),before_time);
        assert_eq!(std::fs::read(&marker).unwrap(),before_marker);
        ensure(pivot.pair(),&q,false).unwrap();
        assert_eq!(SEQ.load(Ordering::Acquire)-seq,2,"already-installed route started a helper");
        let before=HTTP_SEND_COUNT.load(Ordering::Acquire);
        let src=parse_lrc("[00:01]青い窓が開いています。\n[00:03]電車は早く着きました。");
        let local=portable::translate(&src,pivot.pair(),&q).unwrap().unwrap();
        assert_eq!(local.view.translated_by,Some("Argos (local)"));assert_eq!(local.missing,0);
        assert_ne!(local.view.lines[0].text,src.lines[0].text);
        assert!(local.view.lines[0].text.chars().any(|c|c.is_ascii_alphabetic()));
        assert_eq!(HTTP_SEND_COUNT.load(Ordering::Acquire),before);
        configure(false,0,None);REAL_QA.store(false,Ordering::Release);
    }
}

#[test]
fn model_indicator_uses_reported_percent_and_localized_preparation_status(){
    assert_eq!(route_progress(7,false,0),ModelProgress::Active{key:14,percent:None});
    assert_eq!(route_progress(7,true,0),ModelProgress::Active{key:14,percent:Some(0)});
    assert_eq!(route_progress(7,true,58),ModelProgress::Active{key:14,percent:Some(58)});
    let ru=preparation_label(2,"JA → EN → RU","до 206 МБ",Some(58));
    let en=preparation_label(1,"JA → EN → RU","up to 206 MB",Some(58));
    assert!(ru.contains("58%")&&ru.contains("до 206 МБ"));
    assert!(en.contains("58%")&&en.contains("up to 206 MB")&&en.contains("Turn off translation"));
    assert!(!preparation_label(1,"JA → EN → RU","up to 206 MB",None).contains('%'));
    assert!(preparation_label(1,"JA → EN → RU","up to 206 MB",Some(100)).contains("still in progress"));
}
