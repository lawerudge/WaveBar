//! Classify the actual foreground window, not the current song, its title or the
//! fact that a rectangle fills a monitor. Unknown windows keep the normal taskbar.
use super::{foreground_content, wide_string, Taskbar};
use std::cell::Cell;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{ClientToScreen, MonitorFromWindow, MONITOR_DEFAULTTONULL};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone,Copy,Debug,PartialEq)]
pub(crate) struct GameSurface { pub(crate) window:HWND, pid:u32, pub(crate) bounds:RECT }

pub(crate) const WM_GAME_FOREGROUND:u32=WM_APP+0x18b;

use windows::Win32::UI::Accessibility::{HWINEVENTHOOK,SetWinEventHook,UnhookWinEvent};
struct Watch(HWINEVENTHOOK);
impl Drop for Watch { fn drop(&mut self){unsafe{let _=UnhookWinEvent(self.0);}} }
thread_local! {
    static WATCH:std::cell::RefCell<Option<Watch>>=const{std::cell::RefCell::new(None)};
    static REQUESTED_HOST:Cell<isize>=const{Cell::new(0)};
    static HOST:Cell<isize>=const{Cell::new(0)};
    static QUEUED:Cell<bool>=const{Cell::new(false)};
}
unsafe extern "system" fn on_foreground(_:HWINEVENTHOOK,_:u32,_:HWND,_:i32,_:i32,_:u32,_:u32){
    // OUTOFCONTEXT: delivered to the installing UI thread, not to the game.
    // The event HWND is intentionally ignored: focus can change before delivery.
    let target=HOST.get();
    if target!=0 && !QUEUED.replace(true) &&
       PostMessageW(Some(HWND(target as *mut _)),WM_GAME_FOREGROUND,windows::Win32::Foundation::WPARAM(0),windows::Win32::Foundation::LPARAM(0)).is_err(){
        QUEUED.set(false);
    }
}
pub(crate) fn configure_game_focus(hwnd:HWND,enabled:bool){
    let target=if enabled {hwnd.0 as isize} else {0};
    if REQUESTED_HOST.replace(target)==target {return;}
    HOST.set(0); QUEUED.set(false);
    WATCH.with(|slot|{slot.borrow_mut().take();});
    if target==0 {return;}
    unsafe {
        let hook=SetWinEventHook(EVENT_SYSTEM_FOREGROUND,EVENT_SYSTEM_FOREGROUND,None,Some(on_foreground),0,0,WINEVENT_OUTOFCONTEXT);
        if !hook.0.is_null(){HOST.set(target);WATCH.with(|slot|{slot.replace(Some(Watch(hook)));});}
    }
    // A denied hook leaves the 80 ms foreground/geometry polling fallback intact.
}
pub(crate) fn take_game_focus_message(hwnd:HWND)->bool{
    HOST.get()==hwnd.0 as isize && QUEUED.replace(false)
}

pub(crate) unsafe fn still_foreground(target:GameSurface)->bool{
    if GetForegroundWindow()!=target.window {return false;}
    let mut pid=0; GetWindowThreadProcessId(target.window,Some(&mut pid));
    pid!=0 && pid==target.pid
}



thread_local! {
    static LAST:Cell<Option<(isize,u32,bool)>>=const {Cell::new(None)};
}

fn is_game(path:&str, class:&str)->bool {
    let path=path.to_ascii_lowercase().replace('/',"\\");
    let exe=path.rsplit('\\').next().unwrap_or("");
    let class=class.to_ascii_lowercase();
    // Windows/browser native fullscreen video/permission/continue popups are not games.
    // Includes Chromium forks and Firefox forks without having to inspect browser tabs.
    if class.starts_with("chrome_") || class.starts_with("mozilla") || class.starts_with("webkit")
        || matches!(class.as_str(),"applicationframewindow"|"windows.ui.core.corewindow"|"#32770"|"mpc-be"|"mpc-hc"|"mpv")
        || matches!(exe,"chrome.exe"|"chromium.exe"|"msedge.exe"|"firefox.exe"|"browser.exe"|"opera.exe"|"brave.exe"|
            "vivaldi.exe"|"waterfox.exe"|"iexplore.exe"|"vlc.exe"|"mpv.exe"|"mpvnet.exe"|"wmplayer.exe"|
            "microsoft.media.player.exe"|"video.ui.exe"|"mpc-hc.exe"|"mpc-hc64.exe"|"mpc-be.exe"|"mpc-be64.exe"|
            "potplayermini64.exe"|"potplayermini.exe"|"kodi.exe"|"steam.exe"|"steamwebhelper.exe"|"epicgameslauncher.exe"|"unrealeditor.exe")
    {return false;}
    if matches!(exe,"dyinglightgame.exe"|"dyinglightgame_x64_rwdi.exe") ||
       matches!(class.as_str(),"poewindowclass"|"unitywndclass"|"unrealwindow"|"launchunrealuwindowsclient"|"valve001"|"respawn001") {return true;}
    // Non-Steam packaged Unreal titles use the same binary convention. Do not
    // turn the mere presence of Steam on disk into evidence that every app is a game.
    if (exe.ends_with("-win64-shipping.exe") && path.contains("\\binaries\\win64\\")) ||
       (exe.ends_with("-win32-shipping.exe") && path.contains("\\binaries\\win32\\")) {return true;}
    // These rendering libraries also power desktop software. Require both the
    // render window and a game-library title folder; ignore tool executables.
    if !matches!(class.as_str(), "sdl_app" | "sdl3app" | "glfw30" | "sfml_window") { return false; }
    let Some(stem) = exe.strip_suffix(".exe") else { return false; };
    let family = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    if ["launcher","editor","updater","uninstaller","crashhandler","crashreporter"]
        .iter().any(|suffix| family.ends_with(suffix))
        || matches!(stem, "setup" | "uninstall" | "helper" | "vconsole2" | "blender" | "upc" | "eadesktop") { return false; }
    [r"\steamapps\common\", r"\xboxgames\", r"\gog games\", r"\epic games\",
     r"\ubisoft game launcher\games\", r"\ea games\", r"\origin games\"].iter()
        .filter_map(|root| path.split_once(root).map(|(_, relative)| relative))
        .any(|rel| rel.split_once('\\').is_some_and(|(title, rest)| {
            !title.is_empty() && !rest.is_empty() &&
            !rel.split('\\').any(|p| matches!(p, "tools" | "sdk" | "_commonredist" | "redist" | "launcher" | "editor"))
        }))
}

unsafe fn inspect_game(front:HWND,pid:u32)->bool {
    if pid==0 {return false;}
    let key=front.0 as isize;
    LAST.with(|cache|{
        if let Some((w,pid_cached,game))=cache.get() { if (w,pid_cached)==(key,pid) {return game;} }
        let mut class=[0u16;128]; GetClassNameW(front,&mut class);
        let mut path=[0u16;4096]; let mut n=path.len() as u32;
        let got=if let Ok(h)=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid) {
            let got=QueryFullProcessImageNameW(h,Default::default(),PWSTR(path.as_mut_ptr()),&mut n).is_ok();
            let _=CloseHandle(h); got
        }else{false};
        let image=if got{String::from_utf16_lossy(&path[..n as usize])}else{String::new()};
        let game=is_game(&image,&wide_string(&class));
        cache.set(Some((key,pid,game))); game
    })
}

fn local_surface(client:RECT,monitor:RECT)->Option<RECT>{
    let bounds=RECT{left:client.left.max(monitor.left),top:client.top.max(monitor.top),
        right:client.right.min(monitor.right),bottom:client.bottom.min(monitor.bottom)};
    (bounds.right-bounds.left>=160 && bounds.bottom-bounds.top>=90).then_some(bounds)
}

pub(crate) fn game_surface(bar:&Taskbar)->Option<GameSurface>{
    unsafe {
        let front=foreground_content(bar)?;
        let monitor=MonitorFromWindow(front,MONITOR_DEFAULTTONULL);
        let mut pid=0; GetWindowThreadProcessId(front,Some(&mut pid));
        if monitor.0.is_null() || monitor!=MonitorFromWindow(bar.hwnd,MONITOR_DEFAULTTONULL) || !inspect_game(front,pid) {return None;}
        let mut r=RECT::default(); GetClientRect(front,&mut r).ok()?;
        let mut origin=POINT::default();
        if !ClientToScreen(front,&mut origin).as_bool() {return None;}
        let client=RECT {left:origin.x,top:origin.y,right:origin.x+r.right-r.left,bottom:origin.y+r.bottom-r.top};
        local_surface(client,bar.monitor).map(|bounds|GameSurface{window:front,pid,bounds})
    }
}

// A different topmost game may overtake an already-visible widget, or re-order
// its window after a mode switch. Only restore after observing that inversion;
// never take input focus or raise the widget above a newly selected browser.
pub(crate) unsafe fn restore_order(strip:HWND,target:GameSurface) {
    let game=target.window;
    if !still_foreground(target) || GetWindowLongW(game,GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0==0 {return;}
    let mut above=strip;
    for _ in 0..24 {
        let Ok(next)=GetWindow(above,GW_HWNDPREV) else {break;};
        if next==game {
            let _=SetWindowPos(strip,Some(HWND_TOPMOST),0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_NOOWNERZORDER);
            break;
        }
        if next==above || next.0.is_null(){break;} above=next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn fullscreen_v12_foreground_policy_is_not_window_size_or_song_source(){
        for (path,class) in [(r"D:\Games\Dying Light\DyingLightGame.exe","LegacyRenderer"),
            (r"D:\Steam\steamapps\common\T\bin\a.exe","SDL_app"),(r"D:\Indie\x.exe","UnityWndClass"),
            (r"D:\Indie\Binaries\Win64\Example-Win64-Shipping.exe","GameWindow")]{
            assert!(is_game(path,class),"{path} / {class}");
        }
        for (path,class) in [("browser.exe","Chrome_WidgetWin_1"),("msedge.exe","Chrome_WidgetWin_1"),
            ("unknown-fork.exe","MozillaWindowClass"),("unknown-fork.exe","Chrome_WidgetWin_0"),
            ("vlc.exe","Qt5QWindowIcon"),("other-player.exe","unknown"),("editor.exe","SDL_app"),
            (r"D:\Steam\steamapps\common\V\vlc.exe","SDL_app"),("","ApplicationFrameWindow")]{
            assert!(!is_game(path,class),"{path} / {class}");
        }
        assert!(!is_game("DyingLightGame.exe","#32770")); // config dialog, not the game client
    }

    #[test]
    fn poe2_and_deadlock_are_games_but_dialogs_and_video_are_not() {
        for (path, class) in [
            (r"D:\SteamLibrary\steamapps\common\Path of Exile 2\PathOfExileSteam.exe", "POEWindowClass"),
            (r"D:\Games\PoE2\PathOfExile.exe", "POEWindowClass"),
            (r"C:\Steam\steamapps\common\Deadlock\game\bin\win64\deadlock.exe", "SDL_app"),
            ("deadlock.exe", "Valve001"),
        ] { assert!(is_game(path, class), "{path} / {class}"); }
        for (path, class) in [
            ("PathOfExileSteam.exe", "#32770"), ("PathOfExileSteam.exe", "Chrome_WidgetWin_1"),
            ("chrome.exe", "POEWindowClass"), ("vlc.exe", "POEWindowClass"),
            ("unknown.exe", "POEWindowClassDialog"), ("PathOfExileSteam.exe", "Launcher"),
        ] { assert!(!is_game(path, class), "{path} / {class}"); }
    }

    #[test]
    fn ambiguous_renderer_needs_a_game_package_and_excludes_helpers() {
        for (path, class) in [
            (r"C:\Games\SteamApps\Common\New Title\bin\Sample.exe", "SFML_Window"),
            ("D:/Library/Ubisoft Game Launcher/games/New Title/x64/client.exe", "SDL_app"),
            (r"F:\EA Games\New Title\client.exe", "GLFW30"),
            (r"F:\Origin Games\New Title\client.exe", "SDL3App"),
        ] { assert!(is_game(path, class), "{path} / {class}"); }
        for (path, class) in [
            (r"D:\Tools\video.exe", "SFML_Window"), (r"D:\EA Games\Title\Client.exe","UnknownFullscreen"),
            (r"D:\EA Games\Title\Launcher.exe","SDL_app"), (r"D:\EA Games\Title\Tools\Widget.exe","SFML_Window"),
            (r"D:\steamapps\common\Title\ToolEditor64.exe","GLFW30"), (r"D:\EA Games\helper.exe","SFML_Window"),
            (r"D:\EA Games\Title\chrome.exe","SFML_Window"), (r"D:\EA Games\Title\Client.exe","Chrome_WidgetWin_1"),
            (r"D:\EA Games\Title\vlc.exe","SFML_Window"), (r"D:\EA Games\Title\Client.exe","#32770"),
            (r"D:\EA Games Copy\Title\Client.exe","SDL_app"), ("", "SFML_Window"),
        ] { assert!(!is_game(path, class), "{path} / {class}"); }
    }

    #[test]
    fn fullscreen_v12_real_hidden_win32_window_identity_changes_without_touching_desktop(){
        use windows::core::w;
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        unsafe extern "system" fn hidden_proc(h:HWND,m:u32,w:windows::Win32::Foundation::WPARAM,l:windows::Win32::Foundation::LPARAM)->windows::Win32::Foundation::LRESULT {DefWindowProcW(h,m,w,l)}
        struct Hidden { hwnd:HWND, class:windows::core::PCWSTR, instance:windows::Win32::Foundation::HINSTANCE }
        impl Drop for Hidden { fn drop(&mut self){unsafe{
            let _=DestroyWindow(self.hwnd); let _=UnregisterClassW(self.class,Some(self.instance));
        }}}
        unsafe {
            let instance=GetModuleHandleW(None).unwrap().into();
            let make=|class:windows::core::PCWSTR| {
                let wc=WNDCLASSW{lpfnWndProc:Some(hidden_proc),hInstance:instance,lpszClassName:class,..Default::default()};
                assert_ne!(RegisterClassW(&wc),0);
                let hwnd=CreateWindowExW(WS_EX_NOACTIVATE,class,w!(""),WS_POPUP,200,100,640,360,None,None,Some(instance),None).unwrap();
                Hidden{hwnd,class,instance}
            };
            let game=make(w!("UnityWndClass"));
            let poe=make(w!("POEWindowClass"));
            let browser=make(w!("MozillaWindowClass"));
            // Deliberately never show or focus either HWND. Exercise the same
            // PID/class/limited-handle/cache path that follows real focus changes.
            assert!(!IsWindowVisible(game.hwnd).as_bool() && !IsWindowVisible(browser.hwnd).as_bool());
            for front in [poe.hwnd,browser.hwnd,game.hwnd,poe.hwnd] {assert_eq!(inspect_game(front,std::process::id()),front!=browser.hwnd);}
            // Exercise the local sink directly; no need to change the user's focus
            // or rely on a system-wide native notification in CI.
            HOST.set(game.hwnd.0 as isize); QUEUED.set(false);
            for _ in 0..3 {on_foreground(HWINEVENTHOOK::default(),EVENT_SYSTEM_FOREGROUND,browser.hwnd,0,0,0,0);}
            let mut msg=MSG::default();
            assert!(PeekMessageW(&mut msg,Some(game.hwnd),WM_GAME_FOREGROUND,WM_GAME_FOREGROUND,PM_REMOVE).as_bool());
            assert!(!PeekMessageW(&mut msg,Some(game.hwnd),WM_GAME_FOREGROUND,WM_GAME_FOREGROUND,PM_REMOVE).as_bool());
            assert!(take_game_focus_message(game.hwnd)); assert!(!take_game_focus_message(game.hwnd));
            HOST.set(0);
        }
    }
    #[test] fn fullscreen_v12_windowed_and_borderless_bounds_follow_monitor_not_taskbar(){
        let m=RECT{left:-1920,top:-120,right:0,bottom:960};
        assert_eq!(local_surface(m,m),Some(m));
        let c=RECT{left:-1600,top:0,right:-640,bottom:540};
        assert_eq!(local_surface(c,m),Some(c));
        assert_eq!(local_surface(RECT{right:80,..c},m),Some(RECT{right:0,..c}));
        assert_eq!(local_surface(RECT{left:0,top:0,right:1920,bottom:1080},m),None);
    }
}
