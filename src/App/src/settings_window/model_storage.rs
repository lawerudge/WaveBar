//! Variant A: deletion is explicit. Never enumerate or hash model files on the UI thread.
use super::*;
use lyrics::translate::storage_inventory::{Storage,PackState};
use std::sync::{atomic::{AtomicUsize,Ordering as O},mpsc::{channel,Receiver}};
pub(super) const REMOVE:i32=7151;
pub(super) const DETAILS:i32=7152;
pub(super) const RESULT:u32=WM_APP+186;
const REMOVE_NAME:&str="Удалить все языковые пакеты";
const DETAILS_NAME:&str="Установленные пакеты";
const SCANNING:&str="Проверяем установленные пакеты…";
const ERROR:&str="Не удалось проверить все файлы. Неизвестные данные не удаляются.";
const CONFIRM:&str="Удалить загруженные модели и их кэш из этой версии WaveBar? Движок, настройки и профили останутся. Автозагрузка возобновится, когда вы снова выберете загрузку.";
const DONE:&str="Удалено: {size} МБ.";
const FAILED:&str="Не все файлы удалось удалить. Закройте другие экземпляры WaveBar и повторите. Изменённые и посторонние файлы сохраняются.";
static NEXT:AtomicUsize=AtomicUsize::new(1);
enum Job{Scan(Result<Storage,()>),Remove(Result<(u64,u64), &'static str>)}
#[derive(Default)] struct View{owner:usize,id:usize,rx:Option<Receiver<Job>>,data:Option<Storage>,busy:bool,stale:bool,error:bool,last_active:bool,at:Option<std::time::Instant>}
thread_local!{static VIEW:RefCell<View>=RefCell::new(View::default());}
pub(super) fn clear(){VIEW.with(|v|*v.borrow_mut()=View::default());}
pub(super) fn busy()->bool{VIEW.with(|v|v.borrow().busy)}
fn here(hwnd:HWND)->bool{PANEL.with(|p|p.try_borrow().ok().is_some_and(|p|p.as_ref().is_some_and(|p|p.hwnd==hwnd && p.page==MODELS_PAGE && !p.diff_open)))}
fn size(b:u64)->String{if b==0{"0".into()}else if b<100_000{"<0.1".into()}else{format!("{:.1}",b as f64/1e6)}}
fn counts(d:&Storage)->(usize,u64){(d.packs.iter().filter(|p|p.state==PackState::Installed).count(),d.packs.iter().map(|p|p.bytes).sum())}
fn short(d:&Storage)->String{let(n,b)=counts(d);loc::tr("Пакеты: {n} из {total} · {size} МБ · Подробнее").replace("{n}",&n.to_string()).replace("{total}",&d.packs.len().to_string()).replace("{size}",&size(b))}
fn details(d:&Storage)->String{
    let mut s=draft_values().0;PANEL.with(|p|{if let Ok(state)=p.try_borrow(){if let Some(panel)=state.as_ref(){draft::accept_preparation_choice(&mut s,panel.draft.value(Field::TranslateMode,"").is_some(),panel.draft.value(Field::TranslationPack,"").is_some(),panel.draft.value(Field::TranslateTarget,"").is_some());}}});
    let target=s.translation_pack_target.unwrap_or_else(||lyrics::translate::target_for_app(s.translation.target,s.lang));
    let modes=["Для текущей песни","Приоритетные · до 500 МБ","Все 9 языков · до 1,94 ГБ"];let mut by_mode=Vec::new();
    for(i,name)in modes.iter().enumerate(){let(n,total,b)=lyrics::translate::storage_inventory::plan_coverage(d,i as u32,target);
       let stats=if total==0||(i==0&&(s.song_key.is_none()||s.translation.mode==0)){"—".to_string()}else{format!("{n}/{total} · {} {}",size(b),loc::tr("МБ"))};
       by_mode.push(format!("{}: {stats}",loc::tr(name)));}
    let mut groups=vec![by_mode.join("\n")];for quality in [false,true]{
       let mut entries:Vec<String>=Vec::new();let mut absent:Vec<String>=Vec::new();
       for p in d.packs.iter().filter(|p|p.quality==quality){
           let code=format!("{} → {}",p.from.to_uppercase(),p.to.to_uppercase());
           if p.state==PackState::Absent{absent.push(code);}else{
             entries.push(format!("{} · {} {}{}",code,size(p.bytes),loc::tr("МБ"),if p.state==PackState::Partial{" *"}else{""}));
           }
       }
       let mut block=loc::tr(if quality{"Улучшенные модели"}else{"Базовые модели"}).to_string();
       for pair in entries.chunks(2){block.push_str("\n");block.push_str(&pair.join("     |     "));}
       if !absent.is_empty(){block.push_str(&format!("\n{}: {}",loc::tr("Не установлены"),absent.join(", ")));}
       groups.push(block);
    }
    groups.push(loc::tr("Комплектность проверяется по списку и размерам файлов и отметкам установки, без повторного чтения всего содержимого.").into());
    if d.packs.iter().any(|p|p.retained){groups.push(loc::tr("Есть изменённые или неизвестные файлы в папках пакетов. Они сохраняются и могут помешать повторной загрузке.").into());}
    let rt=loc::tr("Движок перевода: {size} МБ").replace("{size}",&size(d.runtime_bytes));
    groups.push(format!("{}{}\n{}",rt,if d.runtime_ready{""}else{" *"},loc::tr("* Неполные файлы или нет подтверждения готовности.")));
    if d.cache_bytes>0{groups.push(loc::tr("Архивы загрузок: {size} МБ").replace("{size}",&size(d.cache_bytes)));}
    if d.runtime_cache_bytes>0{groups.push(loc::tr("Кэш движка: {size} МБ").replace("{size}",&size(d.runtime_cache_bytes)));}
    if d.staged{groups.push(loc::tr("Есть прерванная загрузка.").into());}
    if d.unknown_folders>0||d.unknown_model_bytes>0{groups.push(loc::tr("Неизвестные папки: {n} · {size} МБ").replace("{n}",&d.unknown_folders.to_string()).replace("{size}",&size(d.unknown_model_bytes)));}
    if d.unreadable{groups.push(loc::tr(ERROR).into());}groups.join("\n\n")
}
unsafe fn draw(hwnd:HWND){
    let (label,can_remove,can_show,deleting)=VIEW.with(|v|{let v=v.borrow();let d=v.data.as_ref();
        (d.map(short).unwrap_or_else(||loc::tr(if v.error{ERROR}else{SCANNING}).into()),d.is_some_and(|d|d.packs.iter().any(|p|p.state!=PackState::Absent)||d.cache_bytes>0||d.staged),d.is_some(),v.busy)
    });
    if let Ok(b)=GetDlgItem(Some(hwnd),DETAILS){if window_text(b)!=label{let _=SetWindowTextW(b,&HSTRING::from(label));}enable(b,can_show&&!deleting);}
    if let Ok(b)=GetDlgItem(Some(hwnd),REMOVE){enable(b,can_remove&&!deleting&&!full_download::pending());}
    if let Ok(b)=GetDlgItem(Some(hwnd),full_download::BUTTON){enable(b,!deleting&&!full_download::pending());}
}
unsafe fn launch(hwnd:HWND,remove:bool){
    let(h,id)=(hwnd.0 as usize,NEXT.fetch_add(1,O::Relaxed));let(tx,rx)=channel();
    let accepted=VIEW.with(|v|{let mut v=v.borrow_mut();if v.owner!=h{*v=View{owner:h,..Default::default()};}
        if v.rx.is_some(){return false;}v.id=id;v.rx=Some(rx);v.busy=remove;v.stale=false;v.error=false;v.at=Some(std::time::Instant::now());true});
    if !accepted{return;}
    if std::thread::Builder::new().name("wavebar-model-storage".into()).spawn(move||{
        let r=if remove{Job::Remove(lyrics::translate::remove_language_packs())}else{Job::Scan(lyrics::translate::storage_inventory::snapshot().map_err(|_|()))};
        if tx.send(r).is_ok(){unsafe{let _=PostMessageW(Some(HWND(h as *mut c_void)),RESULT,WPARAM(id),LPARAM(0));}}
    }).is_err(){VIEW.with(|v|{let mut v=v.borrow_mut();v.rx=None;v.busy=false;v.error=true;});if remove&&here(hwnd){message(hwnd,FAILED);}}
    draw(hwnd);
}
pub(super) unsafe fn refresh(hwnd:HWND){
    let h=hwnd.0 as usize;
    let needed=VIEW.with(|v|{let v=v.borrow();v.owner!=h||v.rx.is_none()&&(v.stale||v.at.is_none()||v.at.is_some_and(|t|t.elapsed().as_secs()>=45))});
    if needed{launch(hwnd,false);}else{draw(hwnd);}
}
pub(super) unsafe fn progress(hwnd:HWND,p:lyrics::translate::ModelProgress){
    let active=matches!(p,lyrics::translate::ModelProgress::Active{..});
    let done=VIEW.with(|v|{let mut v=v.borrow_mut();if v.owner!=hwnd.0 as usize{return false;}let done=v.last_active&&!active;v.last_active=active;if done{v.stale=true;}done});
    if done{refresh(hwnd);}
}
pub(super) unsafe fn finish(hwnd:HWND,id:usize){
    let result=VIEW.with(|v|{let mut v=v.borrow_mut();if v.owner!=hwnd.0 as usize||v.id!=id{return None;}
       let job=v.rx.as_ref()?.try_recv().ok()?;v.rx=None;v.busy=false;Some(job)});
    match result{
      Some(Job::Scan(r))=>{VIEW.with(|v|{let mut v=v.borrow_mut();v.error=r.is_err();v.data=r.ok();});if here(hwnd){refresh(hwnd);}}
      Some(Job::Remove(r))=>{VIEW.with(|v|{let mut v=v.borrow_mut();v.data=None;v.stale=true;});if here(hwnd){refresh(hwnd);let body=match r{Ok((_,bytes))=>loc::tr(DONE).replace("{size}",&size(bytes)),Err(_)=>loc::tr(FAILED).to_string()};popup::info(hwnd,loc::tr(REMOVE_NAME),&body);}}
      None=>{}
    }
}
pub(super) unsafe fn command(hwnd:HWND,id:i32)->bool{
  if id!=DETAILS&&id!=REMOVE{return false;} if !here(hwnd)||busy(){return true;}
  if id==DETAILS{let text=VIEW.with(|v|v.borrow().data.as_ref().map(details));if let Some(s)=text{popup::info(hwnd,loc::tr(DETAILS_NAME),&s);}return true;}
  if full_download::pending()||VIEW.with(|v|{let v=v.borrow();v.rx.is_some()||v.data.is_none()}){return true;}
  if popup::ask(hwnd,loc::tr(REMOVE_NAME),loc::tr(CONFIRM),false)==IDYES && here(hwnd)&&!full_download::pending(){launch(hwnd,true);}
  true
}
