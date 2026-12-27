//! Public release metadata only. The main UI thread owns process-wide state;
//! no worker touches HWNDs or installs files.
use super::*;
use std::sync::mpsc::{self, TryRecvError};
use windows::Win32::Networking::WinHttp::*;

pub(super) const NOTICE: i32 = 7153;
const CHECK: &str = "Проверить обновления";
const BUSY: &str = "Проверяем обновления…";
const LATEST: &str = "У вас последняя версия WaveBar.";
const AVAILABLE: &str = "Доступно обновление";
const UNAVAILABLE: &str = "Нет доступных публичных выпусков WaveBar.";
const RETRY: &str = "Не удалось связаться с GitHub. Проверьте подключение и повторите попытку.";
const LIMITED: &str = "GitHub временно ограничил запросы. Попробуйте позже.";
const INVALID: &str = "Не удалось определить версию выпуска на GitHub.";
const OPEN_ERROR: &str = "Не удалось открыть страницу выпуска в браузере.";
const LIMIT: usize = 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(18);
const TAG_URL: &str = "https://github.com/lawerudge/WaveBar/releases/tag/";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Check {
    Current,
    New(String),
    Unavailable,
    Limited,
    Invalid,
    Failed,
}

// Accept only stable numeric tags. Never pass an API-supplied URL to the shell.
fn version(tag: &str) -> Option<[u32; 3]> {
    let digits = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let mut fields = digits.split('.');
    let number = |part: &str| {
        if part.is_empty() || part.len() > 5 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        part.parse::<u32>().ok()
    };
    let major = number(fields.next()?)?;
    let minor = number(fields.next()?)?;
    let patch = match fields.next() { Some(p) => number(p)?, None => 0 };
    fields.next().is_none().then_some([major, minor, patch])
}

fn evaluate(code: u32, body: &[u8]) -> Check {
    match code {
        403 | 429 => return Check::Limited,
        404 => return Check::Unavailable,
        200 => {}
        _ => return Check::Failed,
    }
    if body.len() > LIMIT { return Check::Invalid; }
    let Ok(text) = std::str::from_utf8(body) else { return Check::Invalid; };
    // GitHub returns a JSON object. Use the existing Serde reader for its
    // flow mapping, without activating a WinRT JSON object on worker threads.
    #[derive(serde::Deserialize)]
    struct Release { tag_name: String, draft: bool, prerelease: bool }
    if !text.trim_start().starts_with('{') || !text.trim_end().ends_with('}') {
        return Check::Invalid;
    }
    let Ok(release) = serde_saphyr::from_str::<Release>(text) else { return Check::Invalid; };
    if release.draft || release.prerelease { return Check::Unavailable; }
    let tag = release.tag_name;
    let (Some(next), Some(installed)) = (version(&tag), version(env!("CARGO_PKG_VERSION"))) else {
        return Check::Invalid;
    };
    if next > installed { Check::New(tag) } else { Check::Current }
}

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        if raw.is_null() { None } else { Some(Self(raw)) }
    }
}
impl Drop for Handle {
    fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.0); } }
}

fn request() -> Option<Check> {
    let began = Instant::now();
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("WaveBar-Update-Check"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 3000, 4000, 4000, 5000).ok()?;
        let host = Handle::new(WinHttpConnect(session.0, w!("api.github.com"), 443, 0))?;
        let req = Handle::new(WinHttpOpenRequest(host.0, w!("GET"),
            w!("/repos/lawerudge/WaveBar/releases/latest"), PCWSTR::null(), PCWSTR::null(),
            std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSetOption(Some(req.0.cast_const()), WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes())).ok()?;
        let headers: Vec<u16> = "Accept: application/vnd.github+json\r\nCache-Control: no-cache\r\n"
            .encode_utf16().collect();
        WinHttpSendRequest(req.0, Some(&headers), None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).ok()?;
        let (mut code, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(), Some((&mut code as *mut u32).cast()), &mut size, std::ptr::null_mut()).ok()?;
        if code != 200 { return Some(evaluate(code, &[])); }
        let mut bytes = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            if began.elapsed() >= DEADLINE { return None; }
            let mut used = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut used).ok()?;
            if used == 0 { break; }
            if bytes.len() + used as usize > LIMIT { return Some(Check::Invalid); }
            bytes.extend_from_slice(buf.get(..used as usize)?);
        }
        Some(evaluate(code, &bytes))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin { Automatic, Card, Detailed }

struct Pending {
    result: mpsc::Receiver<Check>,
    began: Instant,
    origin: Origin,
}

const AUTO_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const FLASH: Duration = Duration::from_secs(7);
const OPEN_RELEASE: &str = "Открыть обновление";
const NO_NEW: &str = "Обновлений нет";
const NO_RELEASES: &str = "Нет открытых выпусков";
const CHECK_FAILED: &str = "Проверка недоступна";
const TRY_LATER: &str = "Попробуйте позже";

#[derive(Default)]
struct State {
    pending: Option<Pending>,
    // A native request may finish just after our UI deadline; don't start a
    // second worker while the first is still unwinding. Never join on the UI.
    worker: Option<std::thread::JoinHandle<()>>,
    tag: Option<String>,
    retry_at: Option<Instant>,
    last_started: Option<Instant>,
    flash: Option<(&'static str, Instant)>,
}
thread_local! { static STATE: RefCell<State> = RefCell::new(State::default()); }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gate { Ready, Busy, Cached, Limited }

impl State {
    fn gate(&self, now: Instant, origin: Origin) -> Gate {
        if self.pending.is_some() || self.worker.as_ref().is_some_and(|job| !job.is_finished()) {
            return Gate::Busy;
        }
        if self.retry_at.is_some_and(|at| now < at) { return Gate::Limited; }
        if origin == Origin::Automatic &&
            self.last_started.is_some_and(|at| now.saturating_duration_since(at) < AUTO_INTERVAL) {
            return Gate::Cached;
        }
        Gate::Ready
    }
    fn receive(&mut self, status: &Check, origin: Origin, now: Instant) {
        match status {
            Check::New(tag) => self.tag = Some(tag.clone()),
            Check::Current | Check::Unavailable => self.tag = None,
            Check::Limited => self.retry_at = Some(now + Duration::from_secs(60)),
            _ => {}
        }
        let hint = match status {
            Check::New(_) => None,
            Check::Current => Some(NO_NEW),
            Check::Unavailable => Some(NO_RELEASES),
            Check::Limited => Some(TRY_LATER),
            Check::Failed | Check::Invalid => Some(CHECK_FAILED),
        };
        self.flash = if origin == Origin::Automatic { None } else { hint.map(|key| (key,now+FLASH)) };
    }
    fn card(&self) -> Card {
        let local = installed_label();
        if let Some(tag) = &self.tag {
            let remote = tag.trim_start_matches(['v','V']);
            return Card { title: format!("{local} → v{remote}"), action: OPEN_RELEASE, new: true };
        }
        Card { title: local, action: if self.pending.is_some() { BUSY }
            else { self.flash.map_or(CHECK, |(key,_)| key) }, new: false }
    }
}

struct Card { title: String, action: &'static str, new: bool }

fn installed_label() -> String {
    let v = env!("CARGO_PKG_VERSION");
    let display = match version(v) {
        Some([_,_,0]) if v.split('.').count() == 3 => v.rsplit_once('.').map_or(v, |(head,_)| head),
        _ => v,
    };
    format!("v{display}")
}

fn label(tag: &str) -> String {
    format!("WaveBar {}", tag.strip_prefix(['v','V']).unwrap_or(tag))
}

// Geometry belongs to the existing 200x60 DIP native BUTTON. Both lines use
// exactly the same left edge; the trailing arrow never borrows label space.
pub(super) unsafe fn paint(dc:HDC, rc:RECT, scale:f32, p:appearance::Palette, down:bool, press:f32) {
    let card = STATE.with(|s| s.borrow().card());
    let px = |dip:i32| (dip as f32 * scale).round() as i32;
    let frame = RECT { left:rc.left+px(2), top:rc.top+px(2), right:rc.right-px(2), bottom:rc.bottom-px(2) };
    let tint = if card.new { mix(p.surface,p.accent,if p.light {0.07} else {0.11}) }
        else { mix(p.surface,p.text,0.065) };
    let pressed_tint=if down {0.075} else {(press*0.84).clamp(0.,0.075)};
    let bg=mix(tint,p.accent,pressed_tint);
    let muted=mix(p.muted,p.text,pressed_tint*1.6);
    let stroke = if card.new { mix(p.surface,p.accent,0.60) } else { p.border };
    design::box_bg(dc,frame,bg,stroke,px(10));
    let mid = (rc.top+rc.bottom)/2;
    let left = frame.left+px(14);
    let right = frame.right-px(if card.new {32} else {13});
    let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX;
    for (mut value,top,bottom,weight,mut size,ink) in [
        (card.title.as_str(),mid-px(24),mid+px(1),600,px(15),if card.new {p.accent} else {p.text}),
        (loc::tr(card.action),mid+px(1),mid+px(25),400,px(13),if card.new {p.text} else {muted}),
    ] {
        let font = loop {
            let f = design::font(size,weight);
            if mask_text_width(f,value) <= right-left-px(1) { break f; }
            if size <= px(10).max(8) {
                // Very long numeric tags at minimum DPI: show the complete new
                // version instead of clipping it; accessibility retains both.
                if card.new && value==card.title.as_str() {
                    if let Some((_,remote))=value.rsplit_once(" → ") { value=remote; }
                }
                break f;
            }
            del_font(f);
            size -= 1;
        };
        let old=SelectObject(dc,HGDIOBJ(font.0));
        label_dc(dc,value,RECT {left,top,right,bottom},ink,flags);
        SelectObject(dc,old);
        del_font(font);
    }
    if card.new {
        design::icon(dc,Icon::OpenRelease,frame.right-px(25),mid-px(6),px(12).max(1),p.accent);
    }
}

pub(super) unsafe fn sync(hwnd: HWND) {
    let (card,busy) = STATE.with(|s| {let s=s.borrow(); (s.card(),s.pending.is_some())});
    if let Ok(button) = GetDlgItem(Some(hwnd), NOTICE) {
        let text = if card.new {format!("{} · {} · {}",loc::tr(AVAILABLE),card.title,loc::tr(card.action))}
            else {format!("{} · {}",card.title,loc::tr(card.action))};
        if window_text(button)!=text {let _ = SetWindowTextW(button,&HSTRING::from(text));}
        let _ = InvalidateRect(Some(button),None,false);
    }
    if let Ok(button) = GetDlgItem(Some(hwnd), CHECK_UPDATE) {
        let _ = SetWindowTextW(button, &HSTRING::from(loc::tr(if busy { BUSY } else { CHECK })));
        enable(button,!busy);
    }
}

fn release_page(tag: &str) -> Option<String> {
    version(tag)?;
    Some(format!("{TAG_URL}{tag}"))
}

unsafe fn open(hwnd: HWND) {
    let tag = STATE.with(|s| s.borrow().tag.clone());
    if let Some(address) = tag.as_deref().and_then(release_page) {
        let page = HSTRING::from(address);
        if ShellExecuteW(Some(hwnd), w!("open"), &page, None, None, SW_SHOWNORMAL).0 as isize <= 32 {
            message(hwnd, OPEN_ERROR);
        }
    }
}

pub(super) unsafe fn activate(hwnd: HWND) {
    if STATE.with(|s| s.borrow().tag.is_some()) { open(hwnd); }
    else { start(Some(hwnd),Origin::Card); }
}

pub(super) unsafe fn manual(hwnd: HWND) { start(Some(hwnd),Origin::Detailed); }

// Do not make a release request on native messaging, duplicate launches,
// automated previews or during tests. A normal process uses the UI thread's
// shared reusable state, whether or not its settings HWND exists yet.
fn automatic_enabled() -> bool {
    !cfg!(test) && !std::env::args_os().any(|a| a == "--preview-build")
}

pub(super) fn launch() {
    if automatic_enabled() { unsafe { start(None, Origin::Automatic); } }
}

pub(super) unsafe fn opened(hwnd: HWND) {
    poll(hwnd);
    if automatic_enabled() { start(Some(hwnd),Origin::Automatic); }
}

unsafe fn start(hwnd: Option<HWND>, origin: Origin) {
    let now=Instant::now();
    match STATE.with(|s|s.borrow().gate(now,origin)) {
        Gate::Ready => {},
        Gate::Limited => {
            if let Some(hwnd) = hwnd {
                match origin {
                    Origin::Detailed => message(hwnd,LIMITED),
                    Origin::Card => {
                        STATE.with(|s|s.borrow_mut().flash=Some((TRY_LATER,now+FLASH)));
                        sync(hwnd);
                    }
                    Origin::Automatic => {}
                }
            }
            return;
        }
        Gate::Busy => {
            // A click can adopt the pending automatic check, never start another.
            if origin!=Origin::Automatic {
                STATE.with(|s| {
                    if let Some(p)=s.borrow_mut().pending.as_mut() {
                        if p.origin==Origin::Automatic {p.origin=origin;}
                    }
                });
            }
            return;
        }
        Gate::Cached => return,
    }
    let (send,result)=mpsc::channel();
    let worker=std::thread::Builder::new().name("wavebar-releases".into()).spawn(move || {
        let _ = send.send(request().unwrap_or(Check::Failed));
    });
    let launched=worker.is_ok();
    STATE.with(|s| {
        let mut s=s.borrow_mut();
        s.last_started=Some(now);
        s.flash=None;
        match worker {
            Ok(job) => {
                s.worker=Some(job);
                s.pending=Some(Pending {result,began:now,origin});
            }
            Err(_) => s.receive(&Check::Failed,origin,now),
        }
    });
    if let Some(hwnd)=hwnd {
        sync(hwnd);
        if !launched && origin==Origin::Detailed { message(hwnd,RETRY); }
    }
}

// Reopening can collect a background result immediately. A result for a
// previously closed window must never open a modal dialog in the next one.
pub(super) fn closed() {
    STATE.with(|s| {
        if let Some(p) = s.borrow_mut().pending.as_mut() { p.origin = Origin::Automatic; }
    });
}

pub(super) unsafe fn poll(hwnd: HWND) {
    let now=Instant::now();
    let (reply,expired)=STATE.with(|s| {
        let mut s=s.borrow_mut();
        let expired=s.flash.is_some_and(|(_,until)|now>=until);
        if expired {s.flash=None;}
        let Some(p)=s.pending.as_ref() else { return (None,expired); };
        let status=match p.result.try_recv() {
            Ok(check)=>check,
            Err(TryRecvError::Empty) if now.saturating_duration_since(p.began)<DEADLINE=>return (None,expired),
            _=>Check::Failed,
        };
        let origin=p.origin;
        s.pending=None;
        s.receive(&status,origin,now);
        (Some((status,origin)),expired)
    });
    if reply.is_some() || expired {sync(hwnd);}
    let Some((status,Origin::Detailed))=reply else {return;};
    let key=match status {
        Check::New(tag) => {
            let body = format!("{}\n{}\n\n{}", loc::tr(AVAILABLE), label(&tag), loc::tr("Открыть выпуск на GitHub?"));
            if popup::ask(hwnd, loc::tr(CHECK), &body, false) == IDYES { open(hwnd); }
            return;
        }
        Check::Current => LATEST,
        Check::Unavailable => UNAVAILABLE,
        Check::Limited => LIMITED,
        Check::Invalid => INVALID,
        Check::Failed => RETRY,
    };
    popup::info(hwnd, loc::tr(CHECK), &format!("{DISPLAY_RELEASE_NAME}\n{}",loc::tr(key)));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(tag: &str, draft: bool, pre: bool) -> Check {
        let data = format!(r#"{{"tag_name":"{tag}","draft":{draft},"prerelease":{pre},"html_url":"https://example.invalid","name":"ignore"}}"#);
        evaluate(200, data.as_bytes())
    }
    #[test]
    fn compares_release_parts_as_numbers() {
        assert!(version("v1.10") > version("1.9.9"));
        assert_eq!(version("v1.0"), version("1.0.0"));
        assert_eq!(version("V2.3.8"), Some([2,3,8]));
        assert_eq!(version("v0.9.4"), Some([0,9,4]));
        assert_eq!(sample(env!("CARGO_PKG_VERSION"),false,false),Check::Current);
        assert_eq!(sample("v0.9",false,false),Check::Current);
        assert_eq!(sample("v99.1",false,false),Check::New("v99.1".into()));
    }
    #[test]
    fn rejects_drafts_previews_and_untrusted_tags() {
        assert_eq!(sample("v99.1",true,false),Check::Unavailable);
        assert_eq!(sample("v99.1",false,true),Check::Unavailable);
        for input in ["", "v2", "2..1", "v2.0.0.1", "V2.0-beta", "2.0#test",
            "v2.0?x", "v2.0/../", "v2.0 --flag", "https://example.invalid", "2.0.999999", "+2.3", "2.０"] {
            assert_eq!(version(input),None,"{input}");
            assert_eq!(sample(input,false,false),Check::Invalid,"{input}");
        }
    }
    #[test]
    fn unavailable_or_incomplete_is_never_an_update() {
        assert_eq!(evaluate(404, b""),Check::Unavailable);
        for code in [403,429] { assert_eq!(evaluate(code,b""),Check::Limited); }
        for code in [301,302,500,502,503] { assert_eq!(evaluate(code,b""),Check::Failed); }
        assert_eq!(evaluate(200,&[0xff]),Check::Invalid);
        assert_eq!(evaluate(200,&vec![0u8;LIMIT+1]),Check::Invalid);
        for s in ["{}", "not-json", r#"{"tag_name":"v2.1"}"#,r#"{"tag_name":2,"draft":false,"prerelease":false}"#] {
            assert_eq!(evaluate(200,s.as_bytes()),Check::Invalid);
        }
    }
    #[test]
    fn only_the_confirmed_repository_can_open() {
        assert_eq!(release_page("v1.1").as_deref(), Some("https://github.com/lawerudge/WaveBar/releases/tag/v1.1"));
        assert!(release_page("v1.1/../../../another-project").is_none());
        let reply = r#"{"url":"https://api.github.com/repos/lawerudge/WaveBar/releases/12","author":{"id":12},"assets":[{"name":"test.zip"}],"draft":false,"prerelease":false,"tag_name":"v99.1","body":"Markdown: \\n# Test"}"#;
        assert_eq!(evaluate(200,reply.as_bytes()),Check::New("v99.1".into()));
    }
    #[test]
    fn background_and_manual_checks_share_one_gate_and_distinguish_404() {
        let now=Instant::now();
        let mut s=State::default();
        assert_eq!(s.gate(now,Origin::Automatic),Gate::Ready);
        s.last_started=Some(now);
        assert_eq!(s.gate(now,Origin::Automatic),Gate::Cached);
        assert_eq!(s.gate(now,Origin::Card),Gate::Ready);
        assert_eq!(s.gate(now+AUTO_INTERVAL,Origin::Automatic),Gate::Ready);
        let (_tx,result)=mpsc::channel();
        s.pending=Some(Pending{result,began:now,origin:Origin::Automatic});
        assert_eq!(s.gate(now,Origin::Card),Gate::Busy);
        assert_eq!(s.card().action,BUSY);
        s.pending=None;
        s.receive(&Check::New("v99.1".into()),Origin::Automatic,now);
        assert!(s.card().new);
        assert!(s.card().title.ends_with(" → v99.1"));
        assert_eq!(s.card().action,OPEN_RELEASE);
        s.receive(&Check::Failed,Origin::Automatic,now);
        assert!(s.card().new); // An offline check doesn't invalidate a verified release.
        s.receive(&Check::Unavailable,Origin::Automatic,now);
        assert!(!s.card().new);
        assert_eq!(s.card().action,CHECK);
        s.receive(&Check::Unavailable,Origin::Card,now);
        assert_eq!(s.card().action,NO_RELEASES);
        s.receive(&Check::Current,Origin::Card,now);
        assert_eq!(s.card().action,NO_NEW);
        s.receive(&Check::Limited,Origin::Card,now);
        assert_eq!(s.card().action,TRY_LATER);
        assert_eq!(s.gate(now,Origin::Card),Gate::Limited);
        assert_eq!(s.gate(now+Duration::from_secs(60),Origin::Card),Gate::Ready);
    }
    #[test]
    fn native_update_card_is_visible_and_keeps_feedback_in_place() {
        unsafe {
            let hwnd=create_panel(HWND::default()).unwrap();
            let child=|id|GetDlgItem(Some(hwnd),id).unwrap();
            let shown=||GetWindowLongW(child(NOTICE),GWL_STYLE) as u32 & WS_VISIBLE.0!=0;
            let bounds=|id|{
                let mut r=RECT::default();
                GetWindowRect(child(id),&mut r).unwrap();
                (r.left,r.top,r.right,r.bottom)
            };
            let deliver=|check,origin|{
                let (tx,result)=mpsc::channel();
                STATE.with(|s|s.borrow_mut().pending=Some(Pending{result,began:Instant::now(),origin}));
                tx.send(check).unwrap();
                poll(hwnd);
            };
            // Emulate app launch before a settings HWND exists. Opening the UI
            // adopts that request; a click promotes it rather than duplicating it.
            STATE.with(|s|*s.borrow_mut()=State::default());
            let (tx,result)=mpsc::channel();
            STATE.with(|s|s.borrow_mut().pending=Some(Pending{result,began:Instant::now(),origin:Origin::Automatic}));
            opened(hwnd);
            activate(hwnd);
            assert!(STATE.with(|s|s.borrow().pending.as_ref().is_some_and(|p|p.origin==Origin::Card)));
            closed();
            tx.send(Check::New("v99.1".into())).unwrap();
            opened(hwnd);
            assert!(window_text(child(NOTICE)).contains(loc::tr(OPEN_RELEASE)));
            let before=bounds(FEEDBACK);
            let b=bounds(NOTICE);
            assert_eq!((b.0,b.2),(before.0,before.2));
            assert!(b.3<before.1 && b.1>bounds(GROUP_START+6).3);
            assert_ne!(GetWindowLongW(child(NOTICE),GWL_STYLE) as u32 & WS_TABSTOP.0,0);
            let lang=LANG.load(Ordering::Relaxed);
            for check in [Check::Current,Check::Unavailable,Check::Failed,Check::New("v99.1".into())] {
                let key=if matches!(&check,Check::New(_)) {OPEN_RELEASE} else {CHECK};
                deliver(check,Origin::Automatic);
                for &id in &loc::IDS[1..] {
                    LANG.store(id,Ordering::Relaxed);
                    sync(hwnd);
                    assert!(shown());
                    assert!(window_text(child(NOTICE)).contains(loc::tr(key)));
                    assert_eq!(bounds(NOTICE),b);
                    assert_eq!(bounds(FEEDBACK),before);
                    for theme in [2,10] {
                        for scale in [0.67f32,1.,1.25,1.5,2.] {
                            let (w,h)=((200.*scale).round() as i32,(60.*scale).round() as i32);
                            let surface=Surface::new(w,h).unwrap();
                            let rect=RECT{left:0,top:0,right:w,bottom:h};
                            let palette=appearance::palette(theme);
                            fill(surface.dc,rect,palette.surface);
                            SetBkMode(surface.dc,TRANSPARENT);
                            paint(surface.dc,rect,scale,palette,false,0.);
                            let _=GdiFlush();
                            let pixels=std::slice::from_raw_parts(surface.bits,(w*h) as usize);
                            assert!(pixels.iter().copied().collect::<std::collections::HashSet<_>>().len()>10);
                        }
                    }
                }
            }
            LANG.store(lang,Ordering::Relaxed);
            rebuild();
            assert!(shown());
            deliver(Check::Failed,Origin::Card); // Cached release remains actionable.
            assert!(window_text(child(NOTICE)).contains(loc::tr(OPEN_RELEASE)));
            deliver(Check::Unavailable,Origin::Card);
            assert!(window_text(child(NOTICE)).contains(loc::tr(NO_RELEASES)));
            STATE.with(|s|s.borrow_mut().flash=Some((NO_RELEASES,Instant::now())));
            poll(hwnd);
            assert!(window_text(child(NOTICE)).contains(loc::tr(CHECK)));
            assert_eq!(bounds(NOTICE),b);
            DestroyWindow(hwnd).unwrap();
        }
    }
}
