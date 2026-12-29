//! Activate a running player. Media metadata is never treated as an executable path.
use super::*;
use windows::core::BOOL;
struct Search {
    key:String,
    best:HWND,
    score:i64,
    matches:u32,
}
impl Search {
    fn result(&self, unique: bool) -> Option<HWND> {
        (!self.best.0.is_null() && (!unique || self.matches == 1)).then_some(self.best)
    }
}

unsafe extern "system" fn inspect(hwnd:HWND,data:LPARAM)->BOOL {
    let search=&mut *(data.0 as *mut Search);
    let mut pid=0;
    GetWindowThreadProcessId(hwnd,Some(&mut pid));
    if GetWindowLongW(hwnd,GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 !=0 ||
        GetWindow(hwnd,GW_OWNER).is_ok() || GetWindowTextLengthW(hwnd)==0 ||
        !dynamics::matches_player(pid,&search.key) {return BOOL(1);}
    let mut rect=RECT::default();
    if GetWindowRect(hwnd,&mut rect).is_err(){return BOOL(1);}
    let visible=IsWindowVisible(hwnd).as_bool();
    let area=(rect.right-rect.left) as i64*(rect.bottom-rect.top) as i64;
    if !visible && area<50_000 {return BOOL(1);}
    search.matches=search.matches.saturating_add(1);
    let score=area+if visible {1<<40}else{0};
    if score>search.score {search.score=score; search.best=hwnd;}
    BOOL(1)
}
fn search(source:&str,unique:bool)->Option<HWND>{
    let mut search=Search{key:dynamics::player_key(source),best:HWND::default(),score:0,matches:0};
    if search.key.is_empty(){return None;}
    let enumerated=unsafe{EnumWindows(Some(inspect),LPARAM(&mut search as *mut Search as isize))};
    if unique && enumerated.is_err(){return None;}
    search.result(unique)
}
pub fn find(source:&str)->Option<HWND>{search(source,false)}
/// A relative transport action must not choose the "largest" of multiple player windows.
pub(crate) fn find_unique(source:&str)->Option<HWND>{search(source,true)}
pub fn open(source:&str) {
    if let Some(hwnd)=find(source) {unsafe {
        if IsIconic(hwnd).as_bool(){let _=ShowWindowAsync(hwnd,SW_RESTORE);}
        else if !IsWindowVisible(hwnd).as_bool(){let _=ShowWindowAsync(hwnd,SW_SHOW);}
        let _=SetForegroundWindow(hwnd);
    }} else if dynamics::player_key(source)=="spotify" {
        unsafe{windows::Win32::UI::Shell::ShellExecuteW(None,w!("open"),w!("spotify:"),None,None,SW_SHOWNORMAL);}
    }
}
#[cfg(test)]
mod tests{
    #[test]
    fn transport_requires_one_window_but_open_still_chooses_the_best() {
        use super::*;
        // A sentinel handle is only compared, never passed to Windows or dereferenced.
        let best = HWND(std::ptr::NonNull::<u8>::dangling().as_ptr().cast());
        let mut candidate = Search{key:"spotify".into(),best,score:1,matches:1};
        assert_eq!(candidate.result(true),Some(best));
        candidate.matches = 2;
        assert_eq!(candidate.result(true),None);
        assert_eq!(candidate.result(false),Some(best));
    }
    #[test]
    #[ignore="Read-only check with a running Spotify window"]
    fn running_spotify(){assert!(super::find("Spotify.exe").is_some());}
}
