//! Opt-in native regressions: open isolated QA windows, never change saved settings.
use super::*;

#[test]
#[ignore = "Checks a visible settings footer on a private Windows desktop"]
fn footer_name_changes_never_paint_the_system_multiline_static() {
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    unsafe extern "system" fn spy(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM,id:usize,data:usize)->LRESULT {
        if msg==WM_CTLCOLORSTATIC && GetDlgCtrlID(HWND(lp.0 as _))==STATUS_INFO { *(data as *mut usize)+=1; }
        if msg==WM_NCDESTROY { let _=RemoveWindowSubclass(hwnd,Some(spy),id); }
        DefSubclassProc(hwnd,msg,wp,lp)
    }
    unsafe {
        let hwnd=create_panel(HWND::default()).unwrap();
        SetWindowPos(hwnd,None,-28000,-28000,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
        let _=ShowWindow(hwnd,SW_SHOWNOACTIVATE);
        repaint(hwnd);
        let status=GetDlgItem(Some(hwnd),STATUS_INFO).unwrap();
        let mut legacy=0usize;
        assert!(SetWindowSubclass(hwnd,Some(spy),345,&mut legacy as *mut _ as usize).as_bool());
        for text in ["QA title\nQA artist\nWord Sync · 0 ms","QA title\nQA artist"].into_iter().cycle().take(12) {
            SetWindowTextW(status,&HSTRING::from(text)).unwrap();
            assert_eq!(window_text(status),text);
            let mut rc=RECT::default();GetClientRect(status,&mut rc).unwrap();
            let frame=Surface::new(rc.right,rc.bottom).unwrap();
            send(status,WM_PRINTCLIENT,WPARAM(frame.dc.0 as usize),LPARAM(0));
            let _=GdiFlush();
            let (r,g,b)=ui_palette().surface;
            assert_eq!(*frame.bits.add((rc.right-1) as usize)&0xffffff,(r as u32)<<16|(g as u32)<<8|b as u32);
        }
        let _=RemoveWindowSubclass(hwnd,Some(spy),345);
        DestroyWindow(hwnd).unwrap();
        assert_eq!(legacy,0,"system STATIC painted raw multiline text over the custom footer");
    }
}

#[test]
#[ignore = "Exercises child HWND painting and animation cancellation on a private desktop"]
fn widget_switch_can_reverse_under_opaque_veil_and_finish_once() {
    unsafe {
        let hwnd=create_panel(HWND::default()).unwrap();
        SetWindowPos(hwnd,None,-28000,-28000,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE).unwrap();
        let _=ShowWindow(hwnd,SW_SHOWNOACTIVATE);
        repaint(hwnd);
        let page=||PANEL.with(|p|p.borrow().as_ref().unwrap().page);
        let press=|target| {
            let id=GROUP_START+page_group(target) as i32;
            let button=GetDlgItem(Some(hwnd),id).expect("Widget/Card sidebar button must exist");
            assert!(IsWindowVisible(button).as_bool(),"sidebar button {id} must be visible");
            send(button,BM_CLICK,WPARAM(0),LPARAM(0));
        };
        // Advance the actual timer through its boundaries without wall-clock sleeps.
        for expected in [CARD,0,CARD,0] {
            press(expected);
            if animating() {
                FADE.with(|s|s.borrow_mut().as_mut().unwrap().start=Instant::now()-COVER);
                tick(hwnd);
                assert!(FADE.with(|s|s.borrow().as_ref().is_some_and(|f| f.widget_pair&&f.revealed&&f.reveal_start.is_none())));
            }
            assert_eq!(page(),expected);
        }
        if animating() {
            tick(hwnd);
            FADE.with(|s| s.borrow_mut().as_mut().unwrap().reveal_start=Some(Instant::now()-REVEAL));
            tick(hwnd);
        }
        assert!(!animating());assert_eq!(page(),0);
        DestroyWindow(hwnd).unwrap();
    }
}

