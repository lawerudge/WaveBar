//! Public release metadata only. The settings window owns all UI state;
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

struct Pending {
    result: mpsc::Receiver<Check>,
    began: Instant,
    manual: bool,
}
#[derive(Default)]
struct State {
    pending: Option<Pending>,
    tag: Option<String>,
    retry_at: Option<Instant>,
}
thread_local! { static STATE: RefCell<State> = RefCell::new(State::default()); }

fn label(tag: &str) -> String {
    format!("WaveBar {}", tag.strip_prefix(['v','V']).unwrap_or(tag))
}
fn available() -> Option<String> {
    STATE.with(|s| s.borrow().tag.as_deref().map(label))
}

// Keep the full label accessible through the native BUTTON. Paint its two
// lines separately so a wider translation never moves the version or icon.
pub(super) unsafe fn paint(dc:HDC, rc:RECT, scale:f32, p:appearance::Palette, down:bool, press:f32) {
    let Some(release) = available() else { return };
    let px = |dip:i32| (dip as f32 * scale).round() as i32;
    let y = if down { px(1) } else { 0 };
    let bg = mix(p.surface, p.accent, if down { 0.21 } else if p.light { 0.08 } else { 0.115 });
    let stroke = mix(p.surface, p.accent, (0.70 + press).clamp(0.65, 1.0));
    let frame = RECT { left:rc.left+px(2), top:rc.top+px(2), right:rc.right-px(2), bottom:rc.bottom-px(2) };
    design::box_bg(dc, frame, bg, stroke, px(10));
    let mid = (rc.top+rc.bottom)/2 + y;
    let icon = px(21);
    design::icon(dc, Icon::Download, rc.left+px(11), mid-icon/2, icon, p.accent);
    let left = rc.left+px(40);
    let right = rc.right-px(8);
    let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX;
    for (value,top,bottom,weight,mut size,ink) in [
        (loc::tr(AVAILABLE),mid-px(21),mid+px(1),600,px(14),p.accent),
        (release.as_str(),mid+px(1),mid+px(20),400,px(13),p.muted)
    ] {
        let font = loop {
            let f = design::font(size, weight);
            if size <= px(10).max(8) || mask_text_width(f,value) <= right-left-px(1) { break f; }
            del_font(f);
            size -= 1;
        };
        let old=SelectObject(dc,HGDIOBJ(font.0));
        label_dc(dc, value, RECT { left, top, right, bottom }, ink, flags);
        SelectObject(dc,old);
        del_font(font);
    }
}
pub(super) unsafe fn sync(hwnd: HWND) {
    if let Ok(button) = GetDlgItem(Some(hwnd), NOTICE) {
        if let Some(version) = available() {
            let text = format!("{} · {version}", loc::tr(AVAILABLE));
            let _ = SetWindowTextW(button, &HSTRING::from(text));
            let _ = ShowWindow(button, SW_SHOWNA);
            let _ = InvalidateRect(Some(button), None, false);
        } else {
            let _ = ShowWindow(button, SW_HIDE);
        }
    }
    if let Ok(button) = GetDlgItem(Some(hwnd), CHECK_UPDATE) {
        let busy = STATE.with(|s| s.borrow().pending.is_some());
        let _ = SetWindowTextW(button, &HSTRING::from(loc::tr(if busy { BUSY } else { CHECK })));
        enable(button, !busy);
    }
}

fn release_page(tag: &str) -> Option<String> {
    version(tag)?;
    Some(format!("{TAG_URL}{tag}"))
}

pub(super) unsafe fn open(hwnd: HWND) {
    let tag = STATE.with(|s| s.borrow().tag.clone());
    if let Some(address) = tag.as_deref().and_then(release_page) {
        let page = HSTRING::from(address);
        if ShellExecuteW(Some(hwnd), w!("open"), &page, None, None, SW_SHOWNORMAL).0 as isize <= 32 {
            message(hwnd, OPEN_ERROR);
        }
    }
}

pub(super) unsafe fn start(hwnd: HWND, manual: bool) {
    if STATE.with(|s| s.borrow().pending.is_some()) { return; }
    if STATE.with(|s| s.borrow().retry_at.is_some_and(|time| Instant::now() < time)) {
        if manual { message(hwnd, LIMITED); }
        return;
    }
    let (send, result) = mpsc::channel();
    if std::thread::Builder::new().name("wavebar-releases".into()).spawn(move || {
        let _ = send.send(request().unwrap_or(Check::Failed));
    }).is_err() {
        if manual { message(hwnd, RETRY); }
        return;
    }
    STATE.with(|s| s.borrow_mut().pending = Some(Pending { result, began: Instant::now(), manual }));
    sync(hwnd);
}

// Reuse the settings timer. The receiver can outlive a closed window, never
// a modal request: reopening adopts the in-flight check as a silent check.
pub(super) fn closed() {
    STATE.with(|s| {
        if let Some(p) = s.borrow_mut().pending.as_mut() { p.manual = false; }
    });
}
pub(super) unsafe fn poll(hwnd: HWND) {
    let reply = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let p = s.pending.as_ref()?;
        let status = match p.result.try_recv() {
            Ok(check) => check,
            Err(TryRecvError::Empty) if p.began.elapsed() < DEADLINE => return None,
            _ => Check::Failed,
        };
        let manual = p.manual;
        s.pending = None;
        match &status {
            Check::New(tag) => s.tag = Some(tag.clone()),
            Check::Current | Check::Unavailable => s.tag = None,
            Check::Limited => s.retry_at = Some(Instant::now() + Duration::from_secs(60)),
            _ => {}
        }
        Some((status, manual))
    });
    let Some((status, manual)) = reply else { return; };
    sync(hwnd);
    if !manual { return; }
    let key = match status {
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
    fn native_update_notice_is_conditional_and_keeps_feedback_in_place() {
        unsafe {
            let hwnd = create_panel(HWND::default()).unwrap();
            let child = |id| GetDlgItem(Some(hwnd), id).unwrap();
            let shown = || GetWindowLongW(child(NOTICE), GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
            let bounds = |id| {
                let mut r = RECT::default();
                GetWindowRect(child(id), &mut r).unwrap();
                (r.left, r.top, r.right, r.bottom)
            };
            let deliver = |check| {
                let (tx,result) = mpsc::channel();
                STATE.with(|s|s.borrow_mut().pending = Some(Pending{result,began:Instant::now(),manual:false}));
                tx.send(check).unwrap();
                poll(hwnd);
            };
            let before = bounds(FEEDBACK);
            assert!(!shown());
            deliver(Check::Failed);
            assert!(!shown());
            deliver(Check::New("v1.1".into()));
            assert!(shown());
            assert!(window_text(child(NOTICE)).contains("WaveBar 1.1"));
            assert_eq!(bounds(FEEDBACK),before);
            let b=bounds(NOTICE);
            assert_eq!((b.0,b.2),(before.0,before.2));
            assert!(b.3 < before.1 && b.1 > bounds(GROUP_START+6).3);
            assert_ne!(GetWindowLongW(child(NOTICE), GWL_STYLE) as u32 & WS_TABSTOP.0,0);
            let old = LANG.load(Ordering::Relaxed);
            for &id in &loc::IDS[1..] {
                LANG.store(id, Ordering::Relaxed);
                sync(hwnd);
                assert!(window_text(child(NOTICE)).contains(loc::tr(AVAILABLE)));
                for scale in [0.67f32,1.,1.25,1.5,2.] {
                    let (w,h) = ((200.*scale).round() as i32,(60.*scale).round() as i32);
                    let surface = Surface::new(w,h).unwrap();
                    let rect=RECT{left:0,top:0,right:w,bottom:h};
                    let palette=appearance::palette(1);
                    fill(surface.dc, rect, palette.surface);
                    SetBkMode(surface.dc, TRANSPARENT);
                    paint(surface.dc,rect,scale,palette,false,0.);
                    let _=GdiFlush();
                    let pixels=std::slice::from_raw_parts(surface.bits,(w*h) as usize);
                    assert!(pixels.iter().copied().collect::<std::collections::HashSet<_>>().len()>10);
                    if id==2 && scale==2. {
                        if let Some(dir)=std::env::var_os("WAVEBAR_QA_DIR"){
                            let mut frame=Buf::new(w,h,0);
                            for (a,b) in frame.px.iter_mut().zip(pixels){*a=0xff000000|*b;}
                            crate::app_tests::save(std::path::PathBuf::from(dir).join("notice.bmp"),&frame);
                        }
                    }
                }
            }
            LANG.store(old, Ordering::Relaxed);
            rebuild();
            assert!(shown());
            deliver(Check::Current);
            assert!(!shown());
            deliver(Check::Unavailable);
            assert!(!shown());
            DestroyWindow(hwnd).unwrap();
        }
    }
}
