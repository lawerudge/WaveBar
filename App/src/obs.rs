//! Opt-in, local OBS Browser Source. Clients only receive the widget's
//! premultiplied pixels converted to straight RGBA. No audio, desktop,
//! filesystem paths, remote commands or track strings cross this boundary.
use super::*;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize},
    Mutex,
};
use windows::Win32::System::Registry::{REG_BINARY, RRF_RT_REG_BINARY};

const PORT: u16 = 17842;
const WIDTH: i32 = 1000;
const HEIGHT: i32 = 96;
pub(super) const TIMER: usize = 5;
const PAGE: &str = include_str!("obs.html");

#[derive(Default)]
struct Feed {
    stopped: AtomicBool,
    connections: AtomicUsize,
    viewers: AtomicUsize,
    latest: Mutex<Option<Arc<Buf>>>,
    changed: std::sync::Condvar,
}
struct Counter<'a>(&'a AtomicUsize);
impl Drop for Counter<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

struct Output {
    url: String,
    feed: Arc<Feed>,
    renderer: Option<Box<App>>,
    due: Option<Instant>,
}
impl Drop for Output {
    fn drop(&mut self) {
        self.feed.stopped.store(true, Ordering::Release);
        self.feed.changed.notify_all();
    }
}

thread_local! {
    static OUTPUT: RefCell<Option<Output>>=const{RefCell::new(None)};
}

fn key() -> Option<u128> {
    // Persist only after explicit enablement, so OBS keeps its URL after updates.
    let mut value = 0u128;
    let mut len = 16u32;
    unsafe {
        if RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(SKEY),
            w!("ObsKey"),
            RRF_RT_REG_BINARY,
            None,
            Some((&mut value as *mut u128).cast()),
            Some(&mut len),
        )
        .is_ok()
            && len == 16
            && value != 0
        {
            return Some(value);
        }
        value = windows::Win32::System::Com::CoCreateGuid().ok()?.to_u128();
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(SKEY),
            w!("ObsKey"),
            REG_BINARY.0,
            Some((&value as *const u128).cast()),
            16,
        )
        .is_ok()
        .then_some(value)
    }
}

fn arm(main: HWND) -> bool {
    // Only wakes the clock for new viewers when the desktop widget is idle.
    unsafe { SetTimer(Some(main), TIMER, 100, None) != 0 }
}

pub(super) fn configure(main: HWND, enabled: bool) -> bool {
    OUTPUT.with(|slot| {
        let Ok(mut state) = slot.try_borrow_mut() else {
            return false;
        };
        if !enabled {
            if state.take().is_some() {
                unsafe {
                    let _ = KillTimer(Some(main), TIMER);
                }
            }
            return true;
        }
        if state.is_some() {
            return true;
        }
        let Some(token) = key() else {
            return false;
        };
        let Ok(server) = Output::start(PORT, token) else {
            return false;
        };
        if !arm(main) {
            return false;
        }
        *state = Some(server);
        true
    })
}

pub(super) fn url() -> Option<String> {
    OUTPUT.with(|slot| slot.try_borrow().ok()?.as_ref().map(|o| o.url.clone()))
}

pub(super) fn watching() -> bool {
    OUTPUT.with(|slot| {
        slot.try_borrow().is_ok_and(|s| {
            s.as_ref()
                .is_some_and(|o| o.feed.viewers.load(Ordering::Relaxed) != 0)
        })
    })
}

pub(super) fn tick(frame: bool) {
    OUTPUT.with(|slot| {
        let Ok(mut state) = slot.try_borrow_mut() else {
            return;
        };
        let Some(out) = state.as_mut() else {
            return;
        };
        if out.feed.viewers.load(Ordering::Relaxed) == 0 {
            out.clear();
            return;
        }
        APPS.with(|apps| {
            let Ok(apps) = apps.try_borrow() else {
                return;
            };
            if let Some(app) = apps.iter().find(|a| a.set.obs) {
                if !app.snap.has_session {
                    out.clear();
                    return;
                }
                if !frame {
                    return;
                }
                let now = Instant::now();
                let period = Duration::from_secs_f64(1.0 / app.frame_hz().clamp(30, 500) as f64);
                let due = out.due.unwrap_or(now).min(now + period);
                if now + Duration::from_micros(500) >= due {
                    out.due = Some(if due + period < now {
                        now + period
                    } else {
                        due + period
                    });
                    out.render(app);
                }
            } else {
                out.clear();
            }
        });
    });
}

impl Output {
    fn start(port: u16, token: u128) -> io::Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let host = socket.local_addr()?.to_string();
        let route = format!("/{token:032x}/");
        let url = format!("http://{host}{route}");
        socket.set_nonblocking(true)?;
        let feed = Arc::new(Feed::default());
        let shared = feed.clone();
        std::thread::Builder::new()
            .name("WaveBar OBS".into())
            .spawn(move || {
                while !shared.stopped.load(Ordering::Acquire) {
                    if let Ok((client, peer)) = socket.accept() {
                        if !peer.ip().is_loopback()
                            || shared.connections.load(Ordering::Relaxed) >= 6
                        {
                            continue;
                        }
                        let (data, host, route) = (shared.clone(), host.clone(), route.clone());
                        shared.connections.fetch_add(1, Ordering::Relaxed);
                        if std::thread::Builder::new()
                            .name("OBS viewer".into())
                            .spawn(move || {
                                let _connection = Counter(&data.connections);
                                let _ = serve(client, &host, &route, &data);
                            })
                            .is_err()
                        {
                            shared.connections.fetch_sub(1, Ordering::Relaxed);
                        }
                    } else {
                        std::thread::sleep(Duration::from_millis(40));
                    }
                }
            })?;
        Ok(Self {
            url,
            feed,
            renderer: None,
            due: None,
        })
    }

    fn clear(&mut self) {
        self.due = None;
        if self.renderer.take().is_some() {
            *self.feed.latest.lock().unwrap_or_else(|e| e.into_inner()) = None;
            self.feed.changed.notify_all();
        }
    }

    fn render(&mut self, source: &App) {
        if !source.snap.has_session {
            self.clear();
            return;
        }
        // Use the same strip renderer with its own fixed canvas, even when
        // the taskbar is hidden by a game or the user disables that screen.
        let app = self.renderer.get_or_insert_with(|| Box::new(App::new()));
        let mut settings = source.set;
        settings.layout.enabled = true;
        settings.lane_fraction = 50;
        settings.frame_limit = source.frame_hz();
        if app.set != settings {
            app.set = settings;
            app.invalidate();
        }
        app.scale = 2.;
        app.strip_h = HEIGHT;
        app.direction = source.direction;
        app.next_teaser = source.next_teaser.clone();
        // The taskbar's animation scheduler can reset last_frame on a
        // new snapshot. Advance this independent clock before it does.
        let now = Instant::now();
        let dt = now.duration_since(app.last_frame).as_secs_f32().min(0.1);
        if !app.snap.has_session || app.snap_at != source.snap_at {
            let mut snap = source.snap.clone();
            snap.captured_at = Some(source.snap_at);
            app.on_snapshot(snap);
        }
        app.lookup = source.lookup.clone(); app.subtitle=source.subtitle.clone();
        app.update_text();
        app.last_frame = now;
        app.ambient_time += dt;
        app.marq_phase += dt * if app.snap.playing { 1. } else { 0.22 };
        let frame = app.frame();
        if frame.w > WIDTH || frame.h != HEIGHT {
            self.clear();
            return;
        }
        let mut latest = self.feed.latest.lock().unwrap_or_else(|e| e.into_inner());
        if latest
            .as_ref()
            .is_none_or(|b| b.w != frame.w || b.px != frame.px)
        {
            *latest = Some(Arc::new(frame));
            self.feed.changed.notify_all();
        }
    }
}

fn encode(frame: &Buf, packet: &mut Vec<u8>) {
    packet.clear();
    packet.extend_from_slice(&(frame.w as u32).to_le_bytes());
    for &pixel in &frame.px {
        let a = pixel >> 24;
        if a <= 1 {
            packet.extend_from_slice(&[0; 4]);
            continue;
        }
        let channel = |shift: u32| (((pixel >> shift & 255) * 255 + a / 2) / a).min(255) as u8;
        packet.extend_from_slice(&[channel(16), channel(8), channel(0), a as u8]);
    }
}

fn serve(mut stream: TcpStream, host: &str, route: &str, feed: &Feed) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    stream.set_nodelay(true)?;
    let mut bytes = [0u8; 8192];
    let mut n = 0;
    let start = Instant::now();
    while n < bytes.len() && start.elapsed() < Duration::from_secs(2) {
        let count = stream.read(&mut bytes[n..])?;
        if count == 0 {
            return Ok(());
        }
        n += count;
        if bytes[..n].windows(4).any(|s| s == b"\r\n\r\n") {
            break;
        }
    }
    let Ok(input) = std::str::from_utf8(&bytes[..n]) else {
        return Ok(());
    };
    let mut headers = input.lines();
    let first = headers.next().unwrap_or("");
    let page = first == format!("GET {route} HTTP/1.1");
    let frames = first == format!("GET {route}frames HTTP/1.1");
    let hosts: Vec<_> = headers
        .filter_map(|line| line.split_once(':'))
        .filter(|(k, _)| k.eq_ignore_ascii_case("host"))
        .map(|(_, v)| v.trim())
        .collect();
    if hosts != [host] || !input.ends_with("\r\n\r\n") || !(page || frames) {
        return stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        );
    }
    let mime = if page {
        "text/html; charset=utf-8"
    } else {
        "application/octet-stream"
    };
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'\r\n\r\n")?;
    if page {
        return stream.write_all(PAGE.as_bytes());
    }
    feed.viewers.fetch_add(1, Ordering::Relaxed);
    let _viewer = Counter(&feed.viewers);
    let mut sent: Option<Arc<Buf>> = None;
    let mut packet = Vec::new();
    let mut heartbeat = Instant::now();
    while !feed.stopped.load(Ordering::Acquire) {
        // A slow reader skips stale frames. No polling delay or growing queue.
        let next = {
            let frame = feed.latest.lock().unwrap_or_else(|e| e.into_inner());
            let timeout = Duration::from_secs(1).saturating_sub(heartbeat.elapsed());
            let (latest, _) = feed
                .changed
                .wait_timeout_while(frame, timeout, |value| {
                    !feed.stopped.load(Ordering::Acquire)
                        && match (&sent, value.as_ref()) {
                            (None, None) => true,
                            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                            _ => false,
                        }
                })
                .unwrap_or_else(|e| e.into_inner());
            latest.clone()
        };
        if feed.stopped.load(Ordering::Acquire) {
            break;
        }
        match &next {
            Some(frame) if sent.as_ref().is_none_or(|prev| !Arc::ptr_eq(frame, prev)) => {
                encode(frame, &mut packet);
                stream.write_all(&packet)?;
                heartbeat = Instant::now();
            }
            None if sent.is_some() => stream.write_all(&0u32.to_le_bytes())?,
            _ if heartbeat.elapsed() >= Duration::from_secs(1) => {
                stream.write_all(&u32::MAX.to_le_bytes())?;
                heartbeat = Instant::now();
            }
            _ => {}
        }
        sent = next;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> App {
        let mut a = SettingsPreview::new().app;
        a.set.text_mode = 0;
        a.set.text_font = 24;
        a.set.obs = true;
        a.set.layout.enabled = false;
        a.set.plate = false;
        a.set.ambient = 5;
        a.set.cover = true;
        a.snap.title = "Midnight City".into();
        a.snap.artist = "M83".into();
        a.snap.art = Some(brand_art());
        a.snap.playing = true;
        a
    }

    #[test]
    #[ignore = "Measures actual loopback frames with a synthetic player and a private Windows event loop"]
    fn measure_output_fps() {
        use std::io::{BufRead, BufReader};
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        };
        let out = Output::start(0, 1234).unwrap();
        let feed = out.feed.clone();
        let demo = std::env::var_os("WAVEBAR_QA_OBS_URL").map(std::path::PathBuf::from);
        if let Some(path) = &demo {
            std::fs::write(path, &out.url).unwrap();
        }
        let (host, path) = out
            .url
            .strip_prefix("http://")
            .unwrap()
            .split_once('/')
            .unwrap();
        let mut socket = TcpStream::connect(host).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        write!(socket, "GET /{path}frames HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut input = BufReader::new(socket);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert!(input.read_line(&mut headers).unwrap() > 0);
        }
        let count = Arc::new(AtomicUsize::new(0));
        let counter = count.clone();
        let reader = std::thread::spawn(move || {
            let mut size = [0; 4];
            let mut bytes = vec![0; WIDTH as usize * HEIGHT as usize * 4];
            while input.read_exact(&mut size).is_ok() {
                let w = u32::from_le_bytes(size);
                if w > 0 && w <= WIDTH as u32 {
                    input
                        .read_exact(&mut bytes[..w as usize * HEIGHT as usize * 4])
                        .unwrap();
                    counter.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
        let mut source = session();
        source.set.frame_limit = 60;
        APPS.with(|v| v.borrow_mut().push(source));
        CLOCK.with(|v| *v.borrow_mut() = Some(frame_clock::FrameClock::new(hwnd, WM_FRAME)));
        OUTPUT.with(|v| *v.borrow_mut() = Some(out));
        assert!(arm(hwnd));
        refresh_clock();
        let start = Instant::now();
        let mut msg = MSG::default();
        while start.elapsed() < Duration::from_secs(if demo.is_some() { 14 } else { 3 }) {
            unsafe {
                if PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
                    if matches!(msg.message, WM_FRAME | WM_TIMER) {
                        main_proc_inner(hwnd, msg.message, msg.wParam, msg.lParam);
                    }
                } else {
                    std::thread::sleep(Duration::from_micros(450));
                }
            }
        }
        let fps = count.load(Ordering::Relaxed) as f32 / start.elapsed().as_secs_f32();
        eprintln!("OBS stream: {fps:.1} frames/s, 60 requested");
        assert!(feed.viewers.load(Ordering::Relaxed) > 0);
        // When the clock goes idle the low-frequency observer must remove the last frame.
        APPS.with(|v| v.borrow_mut()[0].snap.has_session = false);
        tick(false);
        assert!(feed.latest.lock().unwrap().is_none());
        configure(hwnd, false);
        CLOCK.with(|v| v.borrow_mut().take());
        APPS.with(|v| v.borrow_mut().clear());
        unsafe {
            DestroyWindow(hwnd).unwrap();
        }
        reader.join().unwrap();
        assert!(fps > 50., "OBS missed the 60 FPS target: {fps}");
    }

    #[test]
    fn transparent_rgba_and_idle_source() {
        let mut packet = Vec::new();
        encode(
            &Buf {
                w: 3,
                h: 1,
                px: vec![0x01000000, 0x80804000, 0xff204080],
            },
            &mut packet,
        );
        assert_eq!(
            packet,
            [3, 0, 0, 0, 0, 0, 0, 0, 255, 128, 0, 128, 32, 64, 128, 255]
        );
        let mut source = session();
        let mut out = Output {
            url: String::new(),
            feed: Arc::default(),
            renderer: None,
            due: None,
        };
        out.render(&source);
        let widget = out.feed.latest.lock().unwrap().clone().unwrap();
        assert_eq!(widget.h, HEIGHT);
        out.renderer.as_mut().unwrap().last_frame = Instant::now() - Duration::from_millis(50);
        let before = out.renderer.as_ref().unwrap().ambient_time;
        source.snap_at = Instant::now();
        out.render(&source);
        assert!(out.renderer.as_ref().unwrap().ambient_time >= before + 0.049);
        assert!(widget.w > 0 && widget.w <= WIDTH);
        assert!(out
            .renderer
            .as_ref()
            .unwrap()
            .text
            .contains("Midnight City"));
        source.snap.has_session = false;
        out.render(&source);
        assert!(out.feed.latest.lock().unwrap().is_none());
    }

    #[test]
    fn local_source_only_serves_the_requested_widget() {
        use std::io::{BufRead, BufReader};
        let mut out = Output::start(0, 1234).unwrap();
        let (host, path) = out
            .url
            .strip_prefix("http://")
            .unwrap()
            .split_once('/')
            .unwrap();
        let request = |name: &str, path: &str| {
            let mut socket = TcpStream::connect(host).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            write!(socket, "GET /{path} HTTP/1.1\r\nHost: {name}\r\n\r\n").unwrap();
            let mut reader = BufReader::new(socket);
            let mut response = String::new();
            while !response.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut response).unwrap() > 0);
            }
            (reader, response)
        };
        assert!(request("localhost.invalid", path)
            .1
            .starts_with("HTTP/1.1 404"));
        assert!(request(host, "").1.starts_with("HTTP/1.1 404"));
        let (mut page, status) = request(host, path);
        assert!(status.starts_with("HTTP/1.1 200"));
        let mut html = String::new();
        page.read_to_string(&mut html).unwrap();
        assert_eq!(html, PAGE);
        let (mut live, header) = request(host, &format!("{path}frames"));
        assert!(header.contains("application/octet-stream"));
        let mut source = session();
        out.render(&source);
        let mut bytes = [0; 4];
        live.read_exact(&mut bytes).unwrap();
        let w = u32::from_le_bytes(bytes);
        assert!(w > 0 && w <= WIDTH as u32);
        let mut pixels = vec![0; 4 * w as usize * HEIGHT as usize];
        live.read_exact(&mut pixels).unwrap();
        source.snap.has_session = false;
        out.render(&source);
        live.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, [0; 4]);
        drop(out);
        assert_eq!(live.read(&mut bytes).unwrap(), 0);
    }

    #[test]
    #[ignore = "Short-lived isolated browser source with a demo track"]
    fn export_obs_source() {
        let dir = std::path::PathBuf::from(std::env::var("WAVEBAR_QA_DIR").unwrap());
        let mut out = Output::start(0, 1234).unwrap();
        let source = session();
        std::fs::write(dir.join("test-source.url.txt"), &out.url).unwrap();
        let mut sent = 0;
        let mut start = None;
        let mut peak = 0;
        for _ in 0..1800 {
            let viewers = out.feed.viewers.load(Ordering::Relaxed);
            if viewers > 0 {
                peak = peak.max(viewers);
                out.render(&source);
                let first = *start.get_or_insert_with(Instant::now);
                sent += 1;
                if sent == 45 {
                    let frame = out.feed.latest.lock().unwrap().clone().unwrap();
                    crate::app_tests::save(dir.join("obs-frame.bmp"), &frame);
                }
                if first.elapsed() > Duration::from_secs(24) {
                    break;
                }
            } else if sent > 50 && start.is_some_and(|t| t.elapsed() > Duration::from_secs(18)) {
                break;
            }
            std::thread::sleep(Duration::from_secs_f64(1.0 / source.frame_hz() as f64));
        }
        println!("OBS demo frames: {sent}, peak viewers: {peak}");
        assert!(sent >= 45);
    }
}
