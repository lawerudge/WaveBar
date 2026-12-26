//! Explicit, size-disclosed bulk action. The preflight reads local receipts on
//! a worker, never touches the network, and is tied to this window instance.
use super::*;
use std::sync::{atomic::{AtomicUsize,Ordering as O},mpsc::{channel,Receiver}};

pub(super) const BUTTON:i32=7148;
pub(super) const RESULT:u32=WM_APP+185;
type Scan=Option<lyrics::translate::FullPlanPreview>;
static NEXT:AtomicUsize=AtomicUsize::new(1);
thread_local!{static WAIT:RefCell<Option<(HWND,usize,Receiver<Scan>)>>=const{RefCell::new(None)};}
const NAME:&str="Загрузить все языковые пакеты";
const OFF:&str="Сначала включите перевод, отключите режим только локальных текстов и примените изменения.";
const ERROR:&str="Не удалось проверить пакеты или свободное место. Загрузка не начата.";

fn here(hwnd:HWND)->bool{PANEL.with(|p|p.try_borrow().ok().is_some_and(|p|p.as_ref()
    .is_some_and(|p|p.hwnd==hwnd && p.page==MODELS_PAGE && !p.diff_open)))}
pub(super) fn allowed(saved:Settings,draft:Settings)->bool{
    [saved,draft].iter().all(|s|s.translation.mode!=0 && !s.local_only)
}
fn enabled()->bool{allowed(values().0,draft_values().0)}
pub(super) fn pending()->bool{WAIT.with(|w|w.borrow().is_some())}
pub(super) fn clear(){WAIT.with(|w|{w.borrow_mut().take();});}
unsafe fn busy(hwnd:HWND,wait:bool){
    if let Ok(button)=GetDlgItem(Some(hwnd),BUTTON){
        let _=SetWindowTextW(button,&HSTRING::from(loc::tr(if wait{"Проверка пакетов…"}else{NAME})));
        enable(button,!wait);
    }
}
pub(super) unsafe fn start(hwnd:HWND){
    if !here(hwnd) || model_storage::busy() || WAIT.with(|w|w.borrow().is_some()){return;}
    if !enabled(){message(hwnd,OFF);return;}
    let id=NEXT.fetch_add(1,O::Relaxed);
    let(raw,(tx,rx))=(hwnd.0 as usize,channel::<Scan>());
    WAIT.with(|w|*w.borrow_mut()=Some((hwnd,id,rx)));
    busy(hwnd,true);model_storage::refresh(hwnd);
    if std::thread::Builder::new().name("wavebar-pack-preview".into()).spawn(move||{
        let result=lyrics::translate::full_plan_preview();
        if tx.send(result).is_ok() {unsafe{let _=PostMessageW(Some(HWND(raw as *mut c_void)),RESULT,WPARAM(id),LPARAM(0));}}
    }).is_err(){clear();busy(hwnd,false);message(hwnd,ERROR);}
}
pub(super) unsafe fn finish(hwnd:HWND,id:usize){
    let msg=WAIT.with(|w|{
        let mut w=w.borrow_mut();
        let(h,seq,rx)=w.as_ref()?;
        if *h!=hwnd || *seq!=id{return None}
        let result=rx.try_recv().ok()?;w.take();Some(result)
    });
    let Some(scan)=msg else{return;};busy(hwnd,false);model_storage::refresh(hwnd);
    if !here(hwnd){return}
    if !enabled(){message(hwnd,OFF);return;}
    let Some(p)=scan else{message(hwnd,ERROR);return};
    if p.total>0 && p.ready==p.total{message(hwnd,"Все языковые пакеты уже готовы.");return;}
    let Some(available)=p.available_free_bytes else{message(hwnd,ERROR);return};
    let text=loc::tr("Пакеты: {ready}/{total}. Загрузка: до {mb} МБ. Нужно свободно с запасом: {disk} МБ. Доступно: {free} МБ.")
        .replace("{ready}",&p.ready.to_string()).replace("{total}",&p.total.to_string())
        .replace("{mb}",&p.archive_bytes.div_ceil(1_000_000).to_string())
        .replace("{disk}",&p.required_free_bytes.div_ceil(1_000_000).to_string())
        .replace("{free}",&(available/1_000_000).to_string());
    if available<p.required_free_bytes{
        popup::info(hwnd,loc::tr(NAME),&format!("{text}\n\n{}",loc::tr("Недостаточно места. Загрузка не начата.")));
        return;
    }
    let body=format!("{text}\n\n{}",loc::tr("Выбрать полный набор и загрузить недостающее? Другие изменения не применятся."));
    if popup::ask(hwnd,loc::tr(NAME),&body,false)!=IDYES || !here(hwnd){return;}
    if !enabled(){message(hwnd,OFF);return;}
    if !draft::commit_full_pack_only(){message(hwnd,"Не удалось сохранить выбор пакетов. Загрузка не начата.");}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn keyboard_action_has_its_own_row_at_every_layout_scale(){
        let hwnd=create_panel(HWND::default()).unwrap();
        unsafe {
            let button=GetDlgItem(Some(hwnd),BUTTON).unwrap();
            assert_ne!(GetWindowLongW(button,GWL_STYLE) as u32 & WS_TABSTOP.0,0);
            PANEL.with(|state|{
                let s=state.borrow();let p=s.as_ref().unwrap();
                let b=p.bounds.iter().find(|b|b.hwnd==button).unwrap();
                assert_eq!(b.page,Some(MODELS_PAGE as usize));
                for scale in [0.65f32,1.,1.25,1.5,2.]{
                    let px=|v:i32|(v as f32*scale).round() as i32;
                    let overlaps=p.bounds.iter().filter(|o|o.hwnd!=button && o.page==b.page).any(|o|{
                        let h=if o.combo_height>0{o.combo_height}else{o.h};
                        px(o.x)<px(b.x+b.w) && px(b.x)<px(o.x+o.w) &&
                        px(o.y)<px(b.y+b.h) && px(b.y)<px(o.y+h)
                    });
                    assert!(!overlaps,"full-download button overlaps another control at {scale}");
                    assert!(px(b.y+b.h)<px(FOOTER_Y));
                }
            });
            DestroyWindow(hwnd).unwrap();
        }
    }
}
