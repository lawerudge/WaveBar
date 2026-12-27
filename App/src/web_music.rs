//! Native messaging host. Only short-lived now-playing hints, no browsing history.
use super::*;
use std::io::Read;
use std::sync::Mutex;
use windows::Data::Json::JsonObject;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
const ORIGIN: &str = "chrome-extension://fjcnlgjiijcbmlcfpddbdiloihcmedjd/";
const TAG: usize = 0x57424d;
struct Hint {
    tab: String,
    host: String,
    title: String,
    artist: String,
    seen: Instant,
}
static HINTS: Mutex<Vec<Hint>> = Mutex::new(Vec::new());
const MUSIC_HOSTS: &[&str] = &[
    "music.youtube.com",
    "music.apple.com",
    "soundcloud.com",
    "www.soundcloud.com",
    "vk.com",
    "m.vk.com",
    "www.vk.com",
    "vk.ru",
    "open.spotify.com",
    "www.deezer.com",
    "music.yandex.ru",
    "music.yandex.by",
    "music.yandex.kz",
    "music.yandex.com",
    "music.yandex.uz",
    "tidal.com",
    "listen.tidal.com",
    "play.qobuz.com",
    "music.amazon.com",
    "music.amazon.co.uk",
    "music.amazon.de",
    "music.amazon.fr",
    "music.amazon.es",
    "music.amazon.it",
    "music.amazon.ca",
    "music.amazon.co.jp",
    "music.amazon.in",
    "music.amazon.com.au",
    "y.qq.com",
    "music.163.com",
    "music.line.me",
    "zvuk.com",
];
fn allowed(h: &str, opted_in: bool) -> bool {
    if MUSIC_HOSTS.contains(&h) {return true;}
    opted_in
        && h.len() < 254
        && h.contains('.')
        && h.split('.')
            .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        && ![
            "youtube.com",
            "youtu.be",
            "youtube-nocookie.com",
            "vkvideo.ru",
            "vkvideo.com",
        ]
        .iter()
        .any(|d| h == *d || h.ends_with(&format!(".{d}")))
}
pub fn active() -> bool {
    HINTS
        .lock()
        .is_ok_and(|v| v.iter().any(|e| e.seen.elapsed() < Duration::from_secs(5)))
}
pub fn confirm(title: &str, artist: &str) -> Option<String> {
    if title.trim().is_empty() {
        return None;
    }
    HINTS
        .lock()
        .ok()?
        .iter()
        .rev()
        .find(|e| {
            e.seen.elapsed() < Duration::from_secs(5)
                && title.trim() == e.title
                && (artist.is_empty() || e.artist.is_empty() || e.artist == artist.trim())
        })
        .map(|e| e.host.clone())
}
fn accept(data: &str, process: usize) -> Option<()> {
    let v = JsonObject::Parse(&HSTRING::from(data)).ok()?;
    let field = |k: &str| {
        v.GetNamedString(&HSTRING::from(k))
            .ok()
            .map(|x| x.to_string().trim().to_owned())
    };
    let host = field("host")?;
    if !allowed(
        &host,
        v.GetNamedBoolean(&HSTRING::from("custom")).unwrap_or(false),
    ) {
        return None;
    }
    let tab = format!("{}:{}", process, field("tab")?);
    let title = field("title")?;
    let artist = field("artist")?;
    let mut list = HINTS.lock().ok()?;
    list.retain(|e| e.tab != tab && e.seen.elapsed() < Duration::from_secs(5));
    if !title.is_empty() && list.len() < 32 {
        list.push(Hint {
            tab,
            title,
            artist,
            host,
            seen: Instant::now(),
        });
    }
    Some(())
}
pub unsafe fn receive(wp: WPARAM, lp: LPARAM) -> LRESULT {
    if lp.0 == 0 {
        return LRESULT(0);
    }
    let packet = &*(lp.0 as *const COPYDATASTRUCT);
    if packet.dwData == TAG && (1..=8192).contains(&packet.cbData) && !packet.lpData.is_null() {
        let bytes = std::slice::from_raw_parts(packet.lpData as *const u8, packet.cbData as usize);
        if let Ok(data) = std::str::from_utf8(bytes) {
            let _ = accept(data, wp.0);
        }
    }
    LRESULT(1)
}
pub fn host() -> bool {
    let mut args = std::env::args().skip(1);
    let first = args.next().unwrap_or_default();
    if first != ORIGIN
        && !(first.ends_with("WaveBar-firefox.json")
            && args.next().as_deref() == Some("music@wavebar.local"))
    {
        return false;
    }
    let mut input = std::io::stdin().lock();
    let mut buf = [0u8; 8192];
    let mut size = [0u8; 4];
    while input.read_exact(&mut size).is_ok() {
        let len = u32::from_le_bytes(size) as usize;
        if len == 0 || len > buf.len() || input.read_exact(&mut buf[..len]).is_err() {
            break;
        }
        unsafe {
            if let Ok(hwnd) = FindWindowW(w!("NowPlayingMain"), None) {
                let packet = COPYDATASTRUCT {
                    dwData: TAG,
                    cbData: len as u32,
                    lpData: buf.as_mut_ptr().cast(),
                };
                let _ = SendMessageTimeoutW(
                    hwnd,
                    WM_COPYDATA,
                    WPARAM(std::process::id() as usize),
                    LPARAM(&packet as *const _ as isize),
                    SMTO_ABORTIFHUNG,
                    500,
                    None,
                );
            }
        }
    }
    true
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Browser {
    Chrome,
    Edge,
    Yandex,
    Opera,
    Firefox,
    Brave,
}
impl Browser {
    const ALL: [Self; 6] = [
        Self::Chrome,
        Self::Edge,
        Self::Yandex,
        Self::Opera,
        Self::Firefox,
        Self::Brave,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
            Self::Yandex => "Yandex",
            Self::Opera => "Opera",
            Self::Firefox => "Firefox",
            Self::Brave => "Brave",
        }
    }
    fn page(self) -> &'static str {
        match self {
            Self::Chrome => "chrome://extensions/",
            Self::Edge => "edge://extensions/",
            Self::Yandex => "browser://extensions/",
            Self::Opera => "opera://extensions/",
            Self::Firefox => "about:debugging#/runtime/this-firefox",
            Self::Brave => "brave://extensions/",
        }
    }
    fn vendor(self) -> &'static str {
        match self {
            Self::Edge => r"Microsoft\Edge",
            Self::Firefox => "Mozilla",
            _ => r"Google\Chrome",
        }
    }
    fn paths(self) -> &'static [&'static str] {
        match self {
            Self::Chrome => &[r"Google\Chrome\Application\chrome.exe"],
            Self::Edge => &[r"Microsoft\Edge\Application\msedge.exe"],
            Self::Yandex => &[r"Yandex\YandexBrowser\Application\browser.exe"],
            Self::Opera => &[
                r"Programs\Opera\opera.exe",
                r"Opera\opera.exe",
                r"Programs\Opera\launcher.exe",
                r"Opera\launcher.exe",
            ],
            Self::Firefox => &[r"Mozilla Firefox\firefox.exe"],
            Self::Brave => &[r"BraveSoftware\Brave-Browser\Application\brave.exe"],
        }
    }
    fn path(self) -> Option<std::path::PathBuf> {
        for root in [
            "ProgramW6432",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "LOCALAPPDATA",
        ]
        .iter()
        .filter_map(std::env::var_os)
        {
            for name in self.paths() {
                let p = std::path::PathBuf::from(&root).join(name);
                if p.is_absolute() && p.is_file() {
                    return Some(p);
                }
            }
        }
        None
    }
    fn host_name(self) -> &'static str {
        if self == Self::Firefox {
            "WaveBar-firefox.json"
        } else {
            "WaveBar-browser.json"
        }
    }
}
// New browser packages belong beside the running application, not in a
// hardcoded user-profile directory. Old installed extensions are never moved.
fn install_root_for(exe:&std::path::Path)->std::io::Result<std::path::PathBuf>{
    use std::{io::ErrorKind,os::windows::fs::MetadataExt};
    if !exe.is_absolute(){return Err(ErrorKind::InvalidInput.into())}
    let m=std::fs::symlink_metadata(exe)?;
    if !m.is_file() || m.file_attributes()&0x400!=0 {return Err(ErrorKind::InvalidInput.into())}
    let root=exe.parent().ok_or(ErrorKind::InvalidInput)?;
    check_plain_dir(root)?;
    Ok(root.to_owned())
}
fn app_root()->std::io::Result<std::path::PathBuf>{
    install_root_for(&std::env::current_exe()?)
}

fn package_dir(root: &std::path::Path, browser: Browser) -> std::path::PathBuf {
    root.join(if browser == Browser::Firefox { "Browser-Firefox" } else { "Browser" })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PathKind { Folder, Manifest }
impl PathKind {
    fn for_browser(browser: Browser) -> Self {
        if browser == Browser::Firefox { Self::Manifest } else { Self::Folder }
    }
    fn label(self) -> &'static str {
        loc::tr(match self { Self::Folder => "Папка расширения", Self::Manifest => "Файл manifest.json" })
    }
}
fn picker_target(dir: &std::path::Path, browser: Browser) -> std::path::PathBuf {
    match PathKind::for_browser(browser) {
        PathKind::Folder => dir.to_owned(),
        PathKind::Manifest => dir.join("manifest.json"),
    }
}
fn target_label(browser: Browser) -> String {
    format!("{} · {}", browser.name(), PathKind::for_browser(browser).label())
}
fn labelled_path(browser: Browser, target: &std::path::Path) -> String {
    format!("{}\n{}", target_label(browser), target.display())
}

fn browser_labels(browsers:&[Browser])->Vec<&'static str>{
    browsers.iter().copied().map(Browser::name).collect()
}
#[cfg(test)]
pub(crate) fn browser_chooser_fixture()->(String,Vec<&'static str>){
    let browsers=[Browser::Chrome,Browser::Edge,Browser::Yandex,Browser::Firefox];
    (installation_body(&browsers,None),browser_labels(&browsers))
}

fn check_plain_dir(path:&std::path::Path)->std::io::Result<()>{
    use std::{io::ErrorKind,os::windows::fs::MetadataExt};
    if !path.is_absolute(){return Err(ErrorKind::InvalidInput.into())}
    for p in path.ancestors(){
        let m=std::fs::symlink_metadata(p)?;
        if !m.is_dir() || m.file_attributes()&0x400!=0 {return Err(ErrorKind::InvalidData.into())}
    }
    Ok(())
}
fn plain_dir(path: &std::path::Path) -> std::io::Result<()> {
    use std::io::ErrorKind;
    if !path.is_absolute(){return Err(ErrorKind::InvalidInput.into())}
    match check_plain_dir(path){
        Ok(())=>Ok(()),
        Err(e) if e.kind()==ErrorKind::NotFound=>{
            let parent=path.parent().ok_or(ErrorKind::InvalidInput)?;
            plain_dir(parent)?;
            match std::fs::create_dir(path){
                Ok(())=>{},
                Err(e) if e.kind()==ErrorKind::AlreadyExists=>{},
                Err(e)=>return Err(e),
            }
            check_plain_dir(path)
        },
        Err(e)=>Err(e),
    }
}

static NEXT_STAGE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PACKAGE_LOCK: Mutex<()> = Mutex::new(());

// Never truncate an extension that the browser may currently be reading.
fn pin_dirs(path:&std::path::Path)->std::io::Result<Vec<std::fs::File>>{
    use std::{io::ErrorKind,os::windows::fs::{MetadataExt,OpenOptionsExt}};
    check_plain_dir(path)?;
    let mut pins=Vec::new();
    let ancestors:Vec<_>=path.ancestors().collect();
    for dir in ancestors.into_iter().rev(){
        // FILE_READ_ATTRIBUTES, share read/write but not delete;
        // BACKUP_SEMANTICS | OPEN_REPARSE_POINT, without elevation.
        let f=std::fs::OpenOptions::new().access_mode(0x80).share_mode(3).custom_flags(0x02200000).open(dir)?;
        let m=f.metadata()?;
        if !m.is_dir() || m.file_attributes()&0x400!=0 {return Err(ErrorKind::InvalidData.into())}
        pins.push(f);
    }
    Ok(pins)
}
fn ensure_file(root:&std::path::Path,dst:&std::path::Path,bytes:&[u8],prior:Option<&[u8]>)->std::io::Result<()>{
    use std::{fs,io::{ErrorKind,Write},os::windows::ffi::OsStrExt};
    let parent=dst.parent().ok_or(ErrorKind::InvalidInput)?;
    let _pins=pin_dirs(parent)?;
    check_plain_dir(root)?;
    let check=||->std::io::Result<()>{
        check_plain_dir(root)?;check_plain_dir(parent)?;
        if read_plain(dst,2*1024*1024)?.as_deref()!=prior{return Err(ErrorKind::InvalidData.into())}
        Ok(())
    };
    check()?;
    if prior==Some(bytes){return Ok(())}
    let (tmp,mut file)=loop{
        let n=NEXT_STAGE.fetch_add(1,Ordering::Relaxed);
        let tmp=root.join(format!(".wavebar-stage-{}-{n}.tmp",std::process::id()));
        match fs::OpenOptions::new().create_new(true).write(true).open(&tmp){
            Ok(f)=>break (tmp,f),
            Err(e) if e.kind()==ErrorKind::AlreadyExists=>continue,
            Err(e)=>return Err(e),
        }
    };
    let result=(||->std::io::Result<()>{
        file.write_all(bytes)?;file.sync_all()?;drop(file);
        if read_plain(&tmp,2*1024*1024)?.as_deref()!=Some(bytes){return Err(ErrorKind::InvalidData.into())}
        check()?;
        if prior.is_none(){
            // MoveFileW never replaces an existing destination, including
            // when a foreign file arrived after the exact snapshot check.
            #[link(name="kernel32")]
            extern "system" {fn MoveFileW(existing:*const u16,new:*const u16)->i32;}
            let a:Vec<u16>=tmp.as_os_str().encode_wide().chain(Some(0)).collect();
            let b:Vec<u16>=dst.as_os_str().encode_wide().chain(Some(0)).collect();
            if unsafe{MoveFileW(a.as_ptr(),b.as_ptr())}==0{return Err(std::io::Error::last_os_error())}
        }else{fs::rename(&tmp,dst)?}
        check_plain_dir(parent)?;
        if read_plain(dst,2*1024*1024)?.as_deref()!=Some(bytes){return Err(ErrorKind::InvalidData.into())}
        Ok(())
    })();
    if result.is_err() && check_plain_dir(root).is_ok() && read_plain(&tmp,2*1024*1024).is_ok_and(|v|v.as_deref()==Some(bytes)){let _=fs::remove_file(&tmp);}
    result
}

// Paths are untrusted JSON data, not executable syntax. This keeps staging
// independent of COM/WinRT initialization on the background repair thread.
fn json_literal(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""), '\\' => out.push_str("\\\\"),
            c if c <= '\u{1f}' => { let _ = write!(out, "\\u{:04x}", c as u32); }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

const BROWSER_RECEIPT:&str=".wavebar-browser-owned-v1.tsv";
const BROWSER_RECEIPT_MAGIC:&str="wavebar-browser-owned-v1";
const BROWSER_GUIDE_DIR:&str="Browser-Guide";
const BROWSER_RECEIPT_LIMIT:usize=32*1024;
#[derive(Default)]
struct BrowserOwned{
    entries:std::collections::BTreeMap<String,(String,u64)>,
    receipt_bytes:Option<Vec<u8>>,
}

fn sha256(bytes:&[u8])->std::io::Result<String>{
    use std::{ffi::c_void,io::{Error,ErrorKind},ptr};
    // CNG is supplied by Windows 10/11; no new crate or downloaded code.
    #[link(name="bcrypt")]
    extern "system" {
        fn BCryptOpenAlgorithmProvider(h:*mut *mut c_void,alg:*const u16,implementation:*const u16,flags:u32)->i32;
        fn BCryptHash(h:*mut c_void,secret:*mut u8,secret_len:u32,input:*mut u8,input_len:u32,output:*mut u8,output_len:u32)->i32;
        fn BCryptCloseAlgorithmProvider(h:*mut c_void,flags:u32)->i32;
    }
    let len=u32::try_from(bytes.len()).map_err(|_|ErrorKind::InvalidData)?;
    let mut h=ptr::null_mut();
    let mut digest=[0u8;32];
    let status=unsafe{
        let opened=BCryptOpenAlgorithmProvider(&mut h,w!("SHA256").0,ptr::null(),0);
        if opened<0 {opened} else {
            let code=BCryptHash(h,ptr::null_mut(),0,bytes.as_ptr().cast_mut(),len,digest.as_mut_ptr(),32);
            let _=BCryptCloseAlgorithmProvider(h,0);code
        }
    };
    if status<0{return Err(Error::new(ErrorKind::Other,"SHA-256 unavailable"));}
    Ok(digest.iter().map(|b|format!("{b:02x}")).collect())
}
fn browser_owned_name(rel:&str)->bool{
    if ["WaveBar-browser.json","WaveBar-firefox.json","Browser-Guide/WaveBar-Browser-Setup-5s.mp4","Browser-Guide/WaveBar-Firefox-Setup.mp4"].contains(&rel){return true}
    for dir in ["Browser","Browser-Firefox"]{
        if ["manifest.json","relay.js","player.js","worker.js"].iter().any(|name|rel==format!("{dir}/{name}")){return true}
    }
    Browser::ALL.into_iter().any(|b|["Path-WaveBar-Setup","Open-Extensions-WaveBar"].iter()
        .any(|suffix|rel==format!("Browser-Guide/{}-{suffix}.html",b.name())))
}
fn read_plain(path:&std::path::Path,limit:u64)->std::io::Result<Option<Vec<u8>>>{
    use std::{io::ErrorKind,os::windows::fs::MetadataExt};
    match std::fs::symlink_metadata(path){
        Ok(m) if m.is_file() && m.file_attributes()&0x400==0 && m.len()<=limit=>{
            let data=std::fs::read(path)?;
            if data.len() as u64>limit{return Err(ErrorKind::InvalidData.into())}
            Ok(Some(data))
        },
        Ok(_)=>Err(ErrorKind::InvalidData.into()),
        Err(e) if e.kind()==ErrorKind::NotFound=>Ok(None),
        Err(e)=>Err(e),
    }
}
fn receipt_header(root:&std::path::Path)->std::io::Result<String>{
    use std::io::ErrorKind;
    let path=root.to_str().ok_or(ErrorKind::InvalidData)?;
    if !root.is_absolute() || path.contains(['\t','\r','\n']){return Err(ErrorKind::InvalidData.into())}
    Ok(format!("{BROWSER_RECEIPT_MAGIC}\t{path}"))
}
fn read_owned(root:&std::path::Path,allow_moved:bool)->std::io::Result<BrowserOwned>{
    use std::io::ErrorKind;
    check_plain_dir(root)?;
    let expected=receipt_header(root)?;
    let Some(bytes)=read_plain(&root.join(BROWSER_RECEIPT),BROWSER_RECEIPT_LIMIT as u64)? else{return Ok(BrowserOwned::default())};
    let text=std::str::from_utf8(&bytes).map_err(|_|ErrorKind::InvalidData)?;
    if !text.ends_with('\n') || text.contains('\r'){return Err(ErrorKind::InvalidData.into())}
    let mut lines=text.lines();
    let head=lines.next().ok_or(ErrorKind::InvalidData)?;
    let moved=!head.eq_ignore_ascii_case(&expected);
    if moved && (!allow_moved || !head.strip_prefix(&format!("{BROWSER_RECEIPT_MAGIC}\t")).is_some_and(|p|std::path::Path::new(p).is_absolute() && !p.contains('\t'))){
        return Err(ErrorKind::InvalidData.into())
    }
    let mut owned=BrowserOwned::default();let mut previous="";
    for line in lines{
        let mut fields=line.split('\t');
        let hash=fields.next().ok_or(ErrorKind::InvalidData)?;
        let size=fields.next().ok_or(ErrorKind::InvalidData)?.parse::<u64>().map_err(|_|ErrorKind::InvalidData)?;
        let rel=fields.next().ok_or(ErrorKind::InvalidData)?;
        if fields.next().is_some() || !browser_owned_name(rel) || rel<=previous || size>2*1024*1024 || hash.len()!=64 || !hash.bytes().all(|c|c.is_ascii_digit()||matches!(c,b'a'..=b'f')) || owned.entries.len()>=24{
            return Err(ErrorKind::InvalidData.into())
        }
        if moved{
            // A copied/moved package is adopted only on an explicit new
            // connection and only when every recorded byte is still exact.
            let dst=root.join(rel);check_plain_dir(dst.parent().ok_or(ErrorKind::InvalidData)?)?;
            let data=read_plain(&dst,2*1024*1024)?.ok_or(ErrorKind::InvalidData)?;
            if data.len() as u64!=size || sha256(&data)?!=hash{return Err(ErrorKind::InvalidData.into())}
        }
        previous=rel;owned.entries.insert(rel.to_owned(),(hash.to_owned(),size));
    }
    owned.receipt_bytes=Some(bytes);Ok(owned)
}
fn write_owned(root:&std::path::Path,owned:&mut BrowserOwned)->std::io::Result<()>{
    use std::{fmt::Write,io::ErrorKind};
    let mut text=receipt_header(root)?;text.push('\n');
    for (rel,(hash,size)) in &owned.entries{let _=writeln!(text,"{hash}\t{size}\t{rel}");}
    if text.len()>BROWSER_RECEIPT_LIMIT || owned.entries.len()>24{return Err(ErrorKind::InvalidData.into())}
    ensure_file(root,&root.join(BROWSER_RECEIPT),text.as_bytes(),owned.receipt_bytes.as_deref())?;
    owned.receipt_bytes=Some(text.into_bytes());Ok(())
}
// Shipped Firefox manifests from before the public version was corrected.
// No receipt is needed for exactly these two byte-identical historic files.
// Do not accept reformatted/adapted manifests or these bytes under other paths.
fn recognized_legacy_firefox_manifest(rel:&str,old:&[u8])->std::io::Result<bool>{
    if rel!="Browser-Firefox/manifest.json"{return Ok(false)}
    Ok(matches!(sha256(old)?.as_str(),
        "a97a1a807c87bccb04ef3fe4e85e86e11f22c3e2d3d447baffd12da614fefeb6" |
        "4c613ae45c54d36e9562180246351400a5e0eb6cc1b0dd1c0d7418cf7a54ea39"))
}
fn check_owned_destination(root:&std::path::Path,owned:&BrowserOwned,rel:&str,bytes:&[u8],legacy:Option<&[u8]>,restore:bool)->std::io::Result<(bool,Option<Vec<u8>>)> {
    use std::io::ErrorKind;
    if !browser_owned_name(rel) || bytes.len()>2*1024*1024{return Err(ErrorKind::InvalidData.into())}
    let dst=root.join(rel);
    if let Some(old)=read_plain(&dst,2*1024*1024)?{
        // A receipt name alone is not consent to overwrite modified bytes.
        // Only the explicit recovery of the four static extension files may
        // replace a damaged previously-owned copy. Never recover a host here.
        let prior_exact=owned.entries.get(rel).is_some_and(|(hash,size)|old.len() as u64==*size && sha256(&old).is_ok_and(|h|h==*hash));
        let recover_static=restore&&owned.entries.contains_key(rel)&&(rel.starts_with("Browser/")||rel.starts_with("Browser-Firefox/"));
        if old!=bytes && !prior_exact && !recover_static && !legacy.is_some_and(|v|old==v)
            && !recognized_legacy_firefox_manifest(rel,&old)? {return Err(ErrorKind::InvalidData.into())}
        return Ok((true,Some(old)))
    }
    Ok((owned.entries.contains_key(rel),None))
}
fn ensure_owned(root:&std::path::Path,owned:&mut BrowserOwned,rel:&str,bytes:&[u8],legacy:Option<&[u8]>,restore:bool)->std::io::Result<()> {
    use std::io::ErrorKind;
    let dst=root.join(rel);plain_dir(dst.parent().ok_or(ErrorKind::InvalidData)?)?;
    let (_,prior)=check_owned_destination(root,owned,rel,bytes,legacy,restore)?;
    let hash=sha256(bytes)?;
    ensure_file(root,&dst,bytes,prior.as_deref())?;
    owned.entries.insert(rel.to_owned(),(hash,bytes.len() as u64));
    // Publish the exact receipt after the verified file, not before. A crash
    // can leave an unmarked file; the uninstaller retains such data.
    write_owned(root,owned)
}

// Staging extension files is separate from changing host registration.
// Only the four loadable files go in either Browser folder.
fn stage_extension_locked(root:&std::path::Path,browser:Browser,owned:&mut BrowserOwned,restore:bool)->std::io::Result<std::path::PathBuf>{
    let dir=package_dir(root,browser);
    let rel_dir=if browser==Browser::Firefox{"Browser-Firefox"}else{"Browser"};
    plain_dir(&dir)?;
    let manifest=if browser==Browser::Firefox{include_str!("../res/browser/firefox.json")}else{include_str!("../res/browser/manifest.json")};
    // The exact Chromium pre-display manifest can be adopted in a manually copied
    // install-local package without clobbering a different extension.
    let old_manifest=manifest.replacen("  \"version_name\": \"1.0\",\n","",1);
    // include_str! preserves the source file's CRLF bytes.
    let old_manifest=if old_manifest==manifest{manifest.replacen("  \"version_name\": \"1.0\",\r\n","",1)}else{old_manifest};
    let files=[
        ("relay.js",include_bytes!("../res/browser/relay.js").as_slice()),
        ("player.js",include_bytes!("../res/browser/player.js").as_slice()),
        ("worker.js",include_bytes!("../res/browser/worker.js").as_slice()),
        ("manifest.json",manifest.as_bytes()),
    ];
    // Preflight all four names before changing any of them. A nonempty
    // unrelated Browser directory is not an implicit permission to adopt it.
    let mut recognized=false;
    for (name,data) in files {
        let rel=format!("{rel_dir}/{name}");
        recognized|=check_owned_destination(root,owned,&rel,data,if name=="manifest.json"{Some(old_manifest.as_bytes())}else{None},restore)?.0;
    }
    if !recognized && std::fs::read_dir(&dir)?.next().is_some(){return Err(std::io::ErrorKind::InvalidData.into())}
    for (name,data) in files {
        let rel=format!("{rel_dir}/{name}");
        ensure_owned(root,owned,&rel,data,if name=="manifest.json"{Some(old_manifest.as_bytes())}else{None},restore)?;
    }
    Ok(dir)
}
fn stage_extension(root:&std::path::Path,browser:Browser)->std::io::Result<std::path::PathBuf>{
    let _guard=PACKAGE_LOCK.lock().unwrap_or_else(|e|e.into_inner());plain_dir(root)?;
    let mut owned=read_owned(root,true)?;
    stage_extension_locked(root,browser,&mut owned,true)
}
#[cfg(test)]
fn prepare_copy_target(root:&std::path::Path,browser:Browser)->std::io::Result<std::path::PathBuf>{
    Ok(picker_target(&stage_extension(root,browser)?,browser))
}
fn host_contents(browser:Browser,exe:&std::path::Path)->std::io::Result<String>{
    use std::io::ErrorKind;
    if !exe.is_absolute(){return Err(ErrorKind::InvalidInput.into())}
    let quoted=json_literal(exe.to_str().ok_or(ErrorKind::InvalidData)?);
    let access=if browser==Browser::Firefox{r#""allowed_extensions":["music@wavebar.local"]"#.to_owned()}else{format!(r#""allowed_origins":["{}"]"#,ORIGIN)};
    Ok(format!(r#"{{"name":"app.wavebar.music","description":"WaveBar Music","type":"stdio","path":{quoted},{access}}}"#))
}
fn prepare_host_locked(root:&std::path::Path,browser:Browser,exe:&std::path::Path,owned:&mut BrowserOwned)->std::io::Result<()>{
    let host=host_contents(browser,exe)?;
    ensure_owned(root,owned,browser.host_name(),host.as_bytes(),None,false)
}
fn prepare_for(root:&std::path::Path,browser:Browser,exe:&std::path::Path)->std::io::Result<std::path::PathBuf>{
    use std::io::ErrorKind;
    if !exe.is_absolute() || !exe.is_file(){return Err(ErrorKind::InvalidInput.into())}
    let _guard=PACKAGE_LOCK.lock().unwrap_or_else(|e|e.into_inner());plain_dir(root)?;
    let mut owned=read_owned(root,true)?;
    let host=host_contents(browser,exe)?;
    check_owned_destination(root,&owned,browser.host_name(),host.as_bytes(),None,false).map_err(|e|if e.kind()==std::io::ErrorKind::InvalidData{std::io::Error::from(std::io::ErrorKind::AlreadyExists)}else{e})?;
    let dir=stage_extension_locked(root,browser,&mut owned,false)?;
    prepare_host_locked(root,browser,exe,&mut owned)?;
    Ok(dir)
}
fn prepare(root:&std::path::Path,browser:Browser)->std::io::Result<std::path::PathBuf>{
    prepare_for(root,browser,&std::env::current_exe()?)
}

fn host_key(browser: Browser) -> String {
    format!(r"Software\{}\NativeMessagingHosts\app.wavebar.music", browser.vendor())
}

struct BrowserRegKey(windows::Win32::System::Registry::HKEY);
impl Drop for BrowserRegKey{fn drop(&mut self){unsafe{let _=windows::Win32::System::Registry::RegCloseKey(self.0);}}}
fn registry_error(code:windows::Win32::Foundation::WIN32_ERROR)->std::io::Error{
    std::io::Error::from_raw_os_error(code.0 as i32)
}
fn open_host_key(hive:windows::Win32::System::Registry::HKEY,browser:Browser,write:bool,create:bool)->std::io::Result<Option<BrowserRegKey>>{
    use std::io::ErrorKind;
    use windows::Win32::System::Registry::*;
    let mut parent=hive;let mut held=Vec::new();
    let access=if write{KEY_READ|KEY_WRITE}else{KEY_READ};
    for part in host_key(browser).split('\\'){
        let name=HSTRING::from(part);let mut key=HKEY::default();
        let mut code=unsafe{RegOpenKeyExW(parent,&name,Some(REG_OPTION_OPEN_LINK.0),access,&mut key)};
        if matches!(code.0,2|3){
            if !create{return Ok(None)}
            let mut disp=REG_CREATE_KEY_DISPOSITION::default();
            code=unsafe{RegCreateKeyExW(parent,&name,None,PCWSTR::null(),REG_OPTION_NON_VOLATILE,access,None,&mut key,Some(&mut disp))};
            if code.is_ok() && disp!=REG_CREATED_NEW_KEY{
                unsafe{let _=RegCloseKey(key);}
                key=HKEY::default();code=unsafe{RegOpenKeyExW(parent,&name,Some(REG_OPTION_OPEN_LINK.0),access,&mut key)};
            }
        }
        if code.is_err(){return Err(registry_error(code))}
        let owned=BrowserRegKey(key);
        let mut ty=REG_VALUE_TYPE::default();let mut size=0u32;
        let probe=unsafe{RegQueryValueExW(key,w!("SymbolicLinkValue"),None,Some(&mut ty),None,Some(&mut size))};
        if probe.is_ok() && ty==REG_LINK{return Err(ErrorKind::InvalidData.into())}
        if probe.is_err() && !matches!(probe.0,2|3){return Err(registry_error(probe))}
        held.push(owned);parent=key;
    }
    Ok(held.pop())
}
fn registration_value(key:&BrowserRegKey)->std::io::Result<Option<std::path::PathBuf>>{
    use std::{io::ErrorKind,os::windows::ffi::OsStringExt};
    use windows::Win32::System::Registry::*;
    let mut subkeys=0u32;let mut values=0u32;
    let code=unsafe{RegQueryInfoKeyW(key.0,None,None,None,Some(&mut subkeys),None,None,Some(&mut values),None,None,None,None)};
    if code.is_err(){return Err(registry_error(code))}
    if subkeys!=0 || values>1{return Err(ErrorKind::InvalidData.into())}
    if values==0{return Ok(None)}
    let mut ty=REG_VALUE_TYPE::default();let mut size=0u32;
    let code=unsafe{RegQueryValueExW(key.0,PCWSTR::null(),None,Some(&mut ty),None,Some(&mut size))};
    if code.is_err() || ty!=REG_SZ || !(4..=65536).contains(&size) || size%2!=0{return Err(ErrorKind::InvalidData.into())}
    let mut wide=vec![0u16;size as usize/2];let mut actual=size;
    let code=unsafe{RegQueryValueExW(key.0,PCWSTR::null(),None,Some(&mut ty),Some(wide.as_mut_ptr().cast()),Some(&mut actual))};
    if code.is_err() || ty!=REG_SZ || actual!=size || wide.last()!=Some(&0) || wide[..wide.len()-1].contains(&0){return Err(ErrorKind::InvalidData.into())}
    let p=std::path::PathBuf::from(std::ffi::OsString::from_wide(&wide[..wide.len()-1]));
    if !p.is_absolute() || p.to_str().is_none(){return Err(ErrorKind::InvalidData.into())}
    Ok(Some(p))
}
fn registered_host_at(hive:windows::Win32::System::Registry::HKEY,browser:Browser)->std::io::Result<Option<std::path::PathBuf>>{
    match open_host_key(hive,browser,false,false)?{Some(key)=>registration_value(&key),None=>Ok(None)}
}
fn registered_host(browser:Browser)->Option<std::path::PathBuf>{
    #[cfg(test)] {let _=browser;None}
    #[cfg(not(test))] {registered_host_at(HKEY_CURRENT_USER,browser).ok().flatten()}
}
fn set_registered_host_at(hive:windows::Win32::System::Registry::HKEY,browser:Browser,expected:Option<&std::path::Path>,host:&std::path::Path)->std::io::Result<()>{
    use std::{io::ErrorKind,os::windows::ffi::OsStrExt};
    use windows::Win32::System::Registry::*;
    let key=open_host_key(hive,browser,true,expected.is_none())?.ok_or(ErrorKind::InvalidData)?;
    if registration_value(&key)?.as_deref()!=expected{return Err(ErrorKind::InvalidData.into())}
    let wide:Vec<u16>=host.as_os_str().encode_wide().chain(Some(0)).collect();
    let data=unsafe{std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(),wide.len()*2)};
    let code=unsafe{RegSetValueExW(key.0,PCWSTR::null(),None,REG_SZ,Some(data))};
    if code.is_err(){Err(registry_error(code))}else{Ok(())}
}
fn same_path(a:&std::path::Path,b:&std::path::Path)->bool{
    a.to_str().zip(b.to_str()).is_some_and(|(a,b)|a.eq_ignore_ascii_case(b))
}
fn wavebar_exe_name(path:&std::path::Path)->bool{
    let name=path.file_name().and_then(|n|n.to_str()).unwrap_or("").to_ascii_lowercase();
    name=="wavebar.exe" || name=="nowplayingtaskbar.exe" || (name.starts_with("wavebar-")&&name.ends_with(".exe")&&name.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'.'|b'-'|b'_')))
}
fn canonical_host_path(browser:Browser,bytes:&[u8])->Option<std::path::PathBuf>{
    let s=std::str::from_utf8(bytes).ok()?;
    let value=JsonObject::Parse(&HSTRING::from(s)).ok()?;
    let exe=std::path::PathBuf::from(value.GetNamedString(&HSTRING::from("path")).ok()?.to_string());
    if !wavebar_exe_name(&exe) || host_contents(browser,&exe).ok()?.as_bytes()!=bytes{return None}
    Some(exe)
}
fn registration_allowed(root:&std::path::Path,browser:Browser,registered:Option<&std::path::Path>,legacy_base:Option<&std::path::Path>)->bool{
    let Some(old)=registered else{return true};
    if same_path(old,&root.join(browser.host_name())){return true}
    let legacy=legacy_base.is_some_and(|base|base.is_absolute() && ["WaveBar","NowPlayingTaskbar"].iter().any(|name|same_path(old,&base.join(name).join(browser.host_name()))));
    if old.file_name().and_then(|n|n.to_str())!=Some(browser.host_name()){return false}
    let Some(parent)=old.parent() else{return false};
    // Validate the old parent before reading even the bounded host JSON.
    // A missing old directory is only a candidate for legacy/moved proof.
    let old_data=match check_plain_dir(parent){
        Ok(())=>read_plain(old,65536),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(None),
        Err(_)=>return false,
    };
    match old_data{
        Ok(Some(bytes))=>{
            let canonical=canonical_host_path(browser,&bytes).is_some_and(|exe|legacy || exe.parent().is_some_and(|p|same_path(p,parent)));
            if !canonical{return false}
            if legacy{return true}
            read_owned(parent,false).is_ok_and(|owned|owned.entries.get(browser.host_name()).is_some_and(|(hash,size)|bytes.len() as u64==*size&&sha256(&bytes).is_ok_and(|h|h==*hash)))

        }
        Ok(None) if legacy=>true, // historical exact registration may already have moved
        Ok(None)=>{
            // Explicit reconnect after an install directory was moved/copied:
            // a fully verified moved receipt and old host path in its exact
            // JSON prove the old registration, with no old location edits.
            let Ok(owned)=read_owned(root,true) else{return false};
            let Some((hash,size))=owned.entries.get(browser.host_name()) else{return false};
            let Ok(Some(bytes))=read_plain(&root.join(browser.host_name()),65536) else{return false};
            bytes.len() as u64==*size && sha256(&bytes).is_ok_and(|h|h==*hash) &&
                canonical_host_path(browser,&bytes).is_some_and(|exe|exe.parent().is_some_and(|p|same_path(p,parent)) && matches!(exe.try_exists(),Ok(false)))
        },
        Err(_)=>false,
    }
}
fn install_at(hive:windows::Win32::System::Registry::HKEY,root:&std::path::Path,exe:&std::path::Path,browser:Browser,legacy:Option<&std::path::Path>)->std::io::Result<std::path::PathBuf>{
    use std::io::ErrorKind;
    if install_root_for(exe)?!=root{return Err(ErrorKind::InvalidInput.into())}
    let existing=registered_host_at(hive,browser).map_err(|_|ErrorKind::AlreadyExists)?;
    if !registration_allowed(root,browser,existing.as_deref(),legacy){return Err(ErrorKind::AlreadyExists.into())}
    let dir=prepare_for(root,browser,exe)?;
    let host=root.join(browser.host_name());
    if existing.as_deref()!=Some(host.as_path()){
        set_registered_host_at(hive,browser,existing.as_deref(),&host).map_err(|e|if e.kind()==ErrorKind::InvalidData{std::io::Error::from(ErrorKind::AlreadyExists)}else{e})?;
    }else if registered_host_at(hive,browser).ok()!=Some(existing){
        return Err(ErrorKind::AlreadyExists.into())
    }
    Ok(dir)
}
fn install(browser:Browser)->std::io::Result<std::path::PathBuf>{
    #[cfg(test)] {let _=browser;Err(std::io::ErrorKind::PermissionDenied.into())}
    #[cfg(not(test))] {
        let exe=std::env::current_exe()?;let root=install_root_for(&exe)?;
        let legacy=std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from);
        install_at(HKEY_CURRENT_USER,&root,&exe,browser,legacy.as_deref())
    }
}

fn known_registration(root:&std::path::Path,browser:Browser,registered:&std::path::Path)->bool{
    registered==root.join(browser.host_name())
}

// Only repair an existing registration that already points at this exact
// install and has its ownership receipt. Legacy/shared locations, another
// installation, and a moved/copy without explicit reconnect stay untouched.
pub(crate) fn repair_configured_async(){
    std::thread::spawn(||{
        let Ok(root)=app_root() else{return};
        let Ok(exe)=std::env::current_exe() else{return};
        let _guard=PACKAGE_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let Ok(mut owned)=read_owned(&root,false) else{return};
        for browser in [Browser::Chrome,Browser::Edge,Browser::Firefox]{
            let Some(old)=registered_host(browser) else{continue};
            if !known_registration(&root,browser,&old) || !owned.entries.contains_key(browser.host_name()){continue}
            // No registry writes or extension script changes on startup.
            let _=prepare_host_locked(&root,browser,&exe,&mut owned);
        }
    });
}
// Never edit browser profiles or approve a browser security prompt.
pub(crate) const SETUP_DONE:u32=WM_APP+13;
static SETTING_UP:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);

fn html_text(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

const READY_NOTICE: &str = "Выберите браузер. WaveBar подготовит файлы и покажет инструкцию.";
const FIREFOX_STEP: &str = "Нажмите «Загрузить временное дополнение».";
const MANUAL_TITLE: &str = "Перенос старого расширения";
const FALLBACK_NOTICE: &str = "Файлы готовы. Скопируйте точный путь и вставьте его в поле имени в окне выбора браузера. Искать файлы не нужно.";
const FOLDER_HELP: &str = "В окне выбора папки файлы не видны. Если открыт WaveBar\\Browser, нажмите «Выбор папки»: это установит WaveBar Music.";
const INSTALL_NOTICE: &str = "Выберите браузер, в котором хотите слушать музыку.";
const MANAGER_GUIDE: &str = "Если страница расширений не открылась, скопируйте адрес и вставьте его в адресную строку новой вкладки.";
const YANDEX_LIMIT: &str = "Если Яндекс Браузер разрешает только расширения из каталога, не отключайте защиту: локальная установка здесь недоступна.";
const PACKAGE_UNVERIFIED: &str = "WaveBar не смог проверить файлы расширения. Установка остановлена. Восстановить файлы из встроенной копии?";
const PACKAGE_RESTORED: &str = "Файлы расширения восстановлены. Закройте старое окно выбора и снова нажмите «Музыка в браузере».";
const PACKAGE_REPAIR_FAILED: &str = "Не удалось восстановить проверенные файлы расширения. Не выбирайте эту папку в браузере. Проверьте права на запись и повторите подготовку.";
const LISTED_NOTICE: &str = "Расширение найдено в браузере. Обновите открытую вкладку с музыкой.";
const NAMED_NOTICE: &str = "WaveBar Music уже есть в списке. Проверьте, что расширение включено, и обновите вкладку с музыкой.";

const CHROMIUM_OPEN_STEP:&str="Включите режим разработчика и нажмите «Загрузить распакованное расширение».";
const CHROMIUM_PICKER_STEP:&str="Вставьте путь к папке и нажмите «Выбор папки». Если путь уже указан, просто подтвердите.";
const CONFIRM_STEP:&str="Путь уже указан. Подтвердите выбор в окне браузера.";
const DEV_STEP:&str="Включите режим разработчика на странице расширений и повторите подключение в WaveBar.";
const LOAD_STEP:&str="Включите режим разработчика, нажмите «Загрузить распакованное расширение» и выберите открытую папку. Обновите вкладку с музыкой.";
const STOP_GUIDE:&str="Не удалось открыть инструкцию. Повторите выбор браузера.";
const BUSY_GUIDE:&str="WaveBar уже открывает инструкцию. Пожалуйста, подождите.";
const COPIED_NOTICE:&str="Путь скопирован.";
const EXTENSIONS_ACTION:&str="Открыть расширения";
const EXTENSIONS_PROMPT:&str="В каком браузере открыть страницу расширений?";
const EXTENSIONS_FALLBACK:&str="Если страница расширений не открылась, скопируйте адрес и вставьте его в адресную строку новой вкладки.";
const COPY_MANUAL:&str="Автоматически скопировать не удалось. Путь выделен — нажмите Ctrl+C.";
const COPY_UNAVAILABLE:&str="Не удалось скопировать путь. Выделите его в инструкции и нажмите Ctrl+C.";
const VIDEO_CAPTION:&str="Пример установки Chromium (команды на английском).";
const GUIDE_VIDEO_NAME:&str="WaveBar-Browser-Setup-5s.mp4";
const GUIDE_FIREFOX_VIDEO_NAME:&str="WaveBar-Firefox-Setup.mp4";
const FIREFOX_VIDEO_CAPTION:&str="Пример временной установки Firefox (команды на английском).";
fn guide_video(browser:Browser)->(&'static str,&'static [u8]){
    if browser==Browser::Firefox{(GUIDE_FIREFOX_VIDEO_NAME,include_bytes!("../res/browser/setup-guide-firefox.mp4"))}
    else{(GUIDE_VIDEO_NAME,include_bytes!("../res/browser/setup-guide.mp4"))}
}

const COPY_ADDRESS:&str="Скопировать адрес";
const COPIED_ADDRESS:&str="Адрес скопирован.";
const COPY_ADDRESS_MANUAL:&str="Адрес выделен — нажмите Ctrl+C.";
const FIREFOX_PICKER:&str="Вставьте путь и выберите manifest.json.";
const REFRESH_STEP:&str="Обновите вкладку с музыкой.";
const OLD_EXTENSION:&str="Если WaveBar Music уже работает из старой папки, не удаляйте его. Для переноса выберите новую папку вручную.";
const HOST_CONFLICT:&str="Существующее подключение не распознано. WaveBar его не изменил.";
const WRITE_ERROR:&str="Не удалось записать файлы рядом с приложением. Проверьте права на запись и повторите.";
const BUSY_ERROR:&str="Не удалось открыть браузер или папку расширения.";
const GUIDE_SCRIPT_HASH:&str="tssbhiNfijk+I957A3FIP8B2SeGKiVZcj0HPmvuK9/M=";
const GUIDE_SCRIPT:&str=r#"document.querySelectorAll("button[data-copy]").forEach(button=>{
  button.addEventListener("click",async()=>{
    const field=document.getElementById(button.dataset.copy);
    const status=document.getElementById(button.dataset.status);
    field.focus();field.select();
    try{
      if(!navigator.clipboard||!navigator.clipboard.writeText)throw new Error("clipboard");
      await navigator.clipboard.writeText(field.value);
      status.textContent=status.dataset.copied;
    }catch{
      field.focus();field.select();
      status.textContent=status.dataset.manual;
    }
  });
});"#;

// One persistent local guide, with the original video outside the loadable
// extension directories. No link to a browser-internal URL from file://.
fn guide_path(dir:&std::path::Path,browser:Browser)->std::path::PathBuf{
    dir.parent().unwrap().join(BROWSER_GUIDE_DIR).join(format!("{}-Path-WaveBar-Setup.html",browser.name()))
}
fn picker_help(browser:Browser)->&'static str{
    if browser==Browser::Firefox{""}else{loc::tr(CHROMIUM_PICKER_STEP)}
}
fn browser_help(browser:Browser)->String{
    if browser==Browser::Yandex{loc::tr(YANDEX_LIMIT).to_owned()}else{String::new()}
}
fn fallback_body(browser:Browser,target:&std::path::Path,instructions:&str)->String{
    format!("{}\n{}\n{}",loc::tr(instructions),browser.page(),labelled_path(browser,target))
}
fn guide_field(id:&str,status:&str,button_id:&str,label:&str,value:&str,button:&str,copied:&str,manual:&str,notice:&str)->String{
    format!(r#"<label for="{}">{}</label><div class="field"><input id="{}" type="text" readonly spellcheck="false" value="{}"><button type="button" id="{}" data-copy="{}" data-status="{}">{}</button></div><p class="copy-status" id="{}" role="status" aria-live="polite" data-copied="{}" data-manual="{}">{}</p>"#,
        id,html_text(label),id,html_text(value),button_id,id,status,html_text(button),status,html_text(copied),html_text(manual),html_text(notice))
}
const GUIDE_CSS:&str=r#":root{color-scheme:dark}*{box-sizing:border-box}body{margin:0;background:#10141c;color:#edf4f5;font:16px/1.5 system-ui}main{max-width:730px;margin:clamp(12px,4vh,36px) auto;padding:24px}h1{font-size:1.55rem;line-height:1.2;margin:1.15rem 0 .9rem}p{margin:0 0 .6rem}.demo{width:min(100%,680px);margin:0 auto 1rem}video{display:block;width:100%;height:auto;aspect-ratio:16/9;object-fit:contain;background:#080b0f;border:1px solid #364451;border-radius:.65rem}figcaption{text-align:center;margin-top:.35rem;color:#bac8cb;font-size:.875rem}.step{display:grid;grid-template-columns:30px minmax(0,1fr);gap:12px;padding:14px 0;border-top:1px solid #303d48}.number{display:grid;place-items:center;align-self:start;width:30px;height:30px;border-radius:50%;background:#172b30;color:#79e7d3;font-weight:650}.field{display:flex;align-items:stretch;gap:8px;margin:.3rem 0;min-width:0}label{font-size:.875rem;color:#bac8cb}input{flex:1;min-width:0;width:100%;font:.93em monospace;color:#abeee6;padding:.65rem;background:#17242b;border:1px solid #53656c;border-radius:.45rem}button{flex:none;font:inherit;font-weight:600;cursor:pointer;padding:.55rem .85rem;border:1px solid #53656c;border-radius:.45rem;background:#17242b;color:#edf4f5}button:hover{filter:brightness(1.12)}.copy-status{min-height:1.35em;margin:.2rem 0 0;color:#79e7d3;font-size:.85rem}.note{font-size:.9rem;color:#bac8cb;margin:.45rem 0}details{border-top:1px solid #303d48;padding-top:.85rem;margin-top:.6rem}summary{cursor:pointer;color:#79e7d3;font-weight:600}details p{margin:.65rem 0}:focus-visible{outline:2px solid #79e7d3;outline-offset:3px}@media(max-width:520px){main{padding:16px}.field{flex-direction:column}.field button{align-self:start}.step{grid-template-columns:26px minmax(0,1fr);gap:10px}.number{width:26px;height:26px}}"#;
fn guide(marker:&str,dir:&std::path::Path,browser:Browser,copied:bool,video_ready:bool)->String{
    let path=picker_target(dir,browser);
    let language=match loc::current(){2=>"ru",3=>"pl",4=>"uk",5=>"de",6=>"zh-Hans",8=>"es",9=>"fr",_=>"en"};
    let firefox=browser==Browser::Firefox;
    let demo=if video_ready{
        format!(r#"<figure class="demo"><video src="{}" width="1920" height="1080" controls autoplay muted loop playsinline preload="metadata"></video><figcaption>{}</figcaption></figure>"#,guide_video(browser).0,html_text(loc::tr(if firefox{FIREFOX_VIDEO_CAPTION}else{VIDEO_CAPTION})))
    }else{String::new()};
    let manager=guide_field("extension-page","address-status","copy-address",loc::tr("Адрес страницы расширений"),browser.page(),loc::tr(COPY_ADDRESS),loc::tr(COPIED_ADDRESS),loc::tr(COPY_ADDRESS_MANUAL),"");
    let target=guide_field("wavebar-path","copy-status","copy-path",&target_label(browser),&path.to_string_lossy(),loc::tr("Скопировать путь"),loc::tr(COPIED_NOTICE),loc::tr(COPY_MANUAL),if copied{loc::tr(COPIED_NOTICE)}else{""});
    let note=if firefox{loc::tr("В Firefox расширение работает до перезапуска.")}else if browser==Browser::Yandex{loc::tr(YANDEX_LIMIT)}else{""};
    format!(r#"<!doctype html><html lang="{}"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-{}'; media-src 'self' file:; base-uri 'none'; form-action 'none'">
<title>{}</title><style>{}</style><main>{}<h1>WaveBar Music · {}</h1>
<section class="step"><span class="number">1</span><div><p>{}</p>{}</div></section>
<section class="step"><span class="number">2</span><div><p>{}</p></div></section>
<section class="step"><span class="number">3</span><div><p>{}</p>{}<p>{}</p><p class="note">{}</p></div></section>
<details><summary>{}</summary><p>{}</p></details></main><script>{}</script>"#,
        language,GUIDE_SCRIPT_HASH,html_text(marker),GUIDE_CSS,demo,browser.name(),
        html_text(loc::tr(MANAGER_GUIDE)),manager,
        html_text(loc::tr(if firefox{FIREFOX_STEP}else{CHROMIUM_OPEN_STEP})),
        html_text(loc::tr(if firefox{FIREFOX_PICKER}else{CHROMIUM_PICKER_STEP})),target,html_text(loc::tr(REFRESH_STEP)),html_text(note),
        html_text(loc::tr(MANUAL_TITLE)),html_text(loc::tr(OLD_EXTENSION)),GUIDE_SCRIPT)
}

fn stage_guide(dir:&std::path::Path,browser:Browser,marker:&str,copied:bool)->std::io::Result<std::path::PathBuf>{
    let root=dir.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    let _guard=PACKAGE_LOCK.lock().unwrap_or_else(|e|e.into_inner());plain_dir(root)?;
    let mut owned=read_owned(root,true)?;
    let (video_name,video_bytes)=guide_video(browser);
    let video_ready=ensure_owned(root,&mut owned,&format!("{BROWSER_GUIDE_DIR}/{video_name}"),video_bytes,None,false).is_ok();
    let file=guide_path(dir,browser);
    let rel=format!("{BROWSER_GUIDE_DIR}/{}-Path-WaveBar-Setup.html",browser.name());
    ensure_owned(root,&mut owned,&rel,guide(marker,dir,browser,copied,video_ready).as_bytes(),None,false)?;
    Ok(file)
}

// A single request for one window with two adjacent setup tabs. Chromium accepts
// local files, but may filter an internal manager URL on the command line.
fn browser_setup_tabs(browser:Browser,exe:&std::path::Path,guide:&std::path::Path,second:&std::ffi::OsStr)->std::process::Command{
    let mut command=std::process::Command::new(exe);
    // Firefox groups two positional targets in one window on both cold and warm starts.
    if browser!=Browser::Firefox {command.arg("--new-window");}
    command.arg(guide).arg(second);
    command
}
// The second Chromium tab is a freshly marked, owned local page. Its manual
// manager address remains usable if the optional native navigation is refused.
fn stage_extension_marker(root:&std::path::Path,browser:Browser)->std::io::Result<(std::path::PathBuf,String)>{
    let _guard=PACKAGE_LOCK.lock().unwrap_or_else(|e|e.into_inner());plain_dir(root)?;
    let mut owned=read_owned(root,true)?;
    let marker=format!("WaveBar Extensions - {}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
    let rel=format!("{BROWSER_GUIDE_DIR}/{}-Open-Extensions-WaveBar.html",browser.name());
    let file=root.join(&rel);
    let field=guide_field("extension-page","address-status","copy-address",loc::tr("Адрес страницы расширений"),browser.page(),loc::tr(COPY_ADDRESS),loc::tr(COPIED_ADDRESS),loc::tr(COPY_ADDRESS_MANUAL),"");
    let html=format!(r#"<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-{}'; base-uri 'none'; form-action 'none'"><title>{}</title><style>{}</style><main><h1>{}</h1><p>{}</p>{}</main><script>{}</script>"#,
        GUIDE_SCRIPT_HASH,html_text(&marker),GUIDE_CSS,html_text(loc::tr(EXTENSIONS_ACTION)),html_text(loc::tr(MANAGER_GUIDE)),field,GUIDE_SCRIPT);
    ensure_owned(root,&mut owned,&rel,html.as_bytes(),None,false)?;
    Ok((file,marker))
}
fn navigation_helper_command(browser:Browser,exe:&std::path::Path,root:&std::path::Path,file:&std::path::Path,marker:&str,guide:&std::path::Path,guide_title:&str)->std::io::Result<std::process::Command>{
    use std::{os::windows::process::CommandExt,process::Command};
    let windows=std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or(std::io::ErrorKind::NotFound)?);
    let mut helper=Command::new(windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    helper.args(["-NoProfile","-NonInteractive","-Command",include_str!("../res/browser/setup.ps1")])
        .env("WAVE_NAV_ONLY","1").env("WAVE_AUTO_FOLDER","0")
        .env("WAVE_EXE",exe).env("WAVE_FOLDER",root).env("WAVE_PAGE",browser.page())
        .env("WAVE_MARKER",marker).env("WAVE_MARKER_FILE",file).env("WAVE_ONLY_PID","")
        .env("WAVE_PAIR_GUIDE",guide).env("WAVE_PAIR_TITLE",guide_title)
        .creation_flags(0x08000000);
    Ok(helper)
}
fn run_navigation_helper(mut helper:std::process::Command)->std::io::Result<i32>{
    let mut child=helper.spawn()?;
    let start=Instant::now();
    loop {
        match child.try_wait(){
            Ok(Some(status))=>return Ok(status.code().unwrap_or(1)),
            Ok(None) if start.elapsed()<Duration::from_secs(46)=>std::thread::sleep(Duration::from_millis(50)),
            _=>{let _=child.kill();let _=child.wait();return Ok(1)}
        }
    }
}
fn launch_guide(browser:Browser,exe:&std::path::Path,dir:&std::path::Path,copied:bool)->std::io::Result<()>{
    let guide_title=format!("WaveBar Music - {}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
    let guide=stage_guide(dir,browser,&guide_title,copied)?;
    if browser==Browser::Firefox {
        browser_setup_tabs(browser,exe,&guide,std::ffi::OsStr::new(browser.page())).spawn()?;
    } else {
        let root=dir.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
        match stage_extension_marker(root,browser) {
            Ok((file,marker))=>{
                browser_setup_tabs(browser,exe,&guide,file.as_os_str()).spawn()?;
                if let Ok(helper)=navigation_helper_command(browser,exe,root,&file,&marker,&guide,&guide_title) {
                    let _=run_navigation_helper(helper);
                }
            }
            // Guide includes the manual address. Never overwrite a foreign
            // marker, retry the grouped launch or open a second window on error.
            Err(_)=>{std::process::Command::new(exe).arg(&guide).spawn()?;}
        }
    }
    Ok(())
}

// The old unattended browser helper is retained only for isolated diagnostic
// fixtures. Production Chromium uses navigation only; Firefox needs no helper.
#[cfg(test)]
fn setup_helper(browser:Browser,exe:&std::path::Path,dir:&std::path::Path,start:Instant,only_pid:Option<u32>, marker:&str)->std::io::Result<i32>{
    use std::{os::windows::process::CommandExt, process::Command};
    let windows=std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or(std::io::ErrorKind::NotFound)?);
    let mut helper=Command::new(windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    helper.args(["-NoProfile","-NonInteractive","-Command",include_str!("../res/browser/setup.ps1")])
        .env("WAVE_NAV_ONLY","0")
        .env("WAVE_AUTO_FOLDER", if browser!=Browser::Firefox && only_pid.is_none() && marker.starts_with("WaveBar Music - ") {"1"} else {"0"})
        .env("WAVE_FILE_manifest.json",include_str!("../res/browser/manifest.json"))
        .env("WAVE_FILE_worker.js",include_str!("../res/browser/worker.js"))
        .env("WAVE_FILE_relay.js",include_str!("../res/browser/relay.js"))
        .env("WAVE_FILE_player.js",include_str!("../res/browser/player.js"))
        .env("WAVE_MARKER",marker).env("WAVE_MARKER_FILE",guide_path(dir,browser))
        .env("WAVE_EXE",exe).env("WAVE_FOLDER",dir).env("WAVE_PAGE",browser.page())
        .env("WAVE_ONLY_PID",only_pid.map(|id|id.to_string()).unwrap_or_default())
        .creation_flags(0x08000000);
    let mut child=helper.spawn()?;
    loop {
        if let Some(status)=child.try_wait()? {return Ok(status.code().unwrap_or(1))}
        // Human confirmation may take longer than browser startup. 
        if start.elapsed()>=Duration::from_secs(99){
            let _=child.kill();
            let _=child.wait();
            return Ok(1)
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

// Do not empty/read the existing clipboard before a successful replacement.
// This path is local and non-roaming, and a denied/unavailable WinRT API simply
// leaves the guide's explicit copy/manual selection available.
fn copy_browser_path(path:&str)->Result<(),String>{
    use windows::ApplicationModel::DataTransfer::{Clipboard,ClipboardContentOptions,DataPackage};
    use windows::Win32::System::WinRT::{RoInitialize,RoUninitialize,RO_INIT_MULTITHREADED,RO_INIT_SINGLETHREADED};
    let failed=||loc::tr(COPY_UNAVAILABLE).to_owned();
    unsafe { RoInitialize(RO_INIT_MULTITHREADED).or_else(|_|RoInitialize(RO_INIT_SINGLETHREADED)) }.map_err(|_|failed())?;
    let result=(||->windows::core::Result<bool>{
        let package=DataPackage::new()?;
        package.SetText(&HSTRING::from(path))?;
        let options=ClipboardContentOptions::new()?;
        options.SetIsRoamable(false)?;
        options.SetIsAllowedInHistory(false)?;
        Clipboard::SetContentWithOptions(&package,&options)
    })();
    unsafe { RoUninitialize() };
    if matches!(result,Ok(true)) {Ok(())} else {Err(failed())}
}
fn prepare_guide_target(browser:Browser,prepare:impl FnOnce()->std::io::Result<std::path::PathBuf>,copy:impl FnOnce(&str)->Result<(),String>)->std::io::Result<(std::path::PathBuf,bool)>{
    let dir=prepare()?;
    let copied=copy(&picker_target(&dir,browser).to_string_lossy()).is_ok();
    Ok((dir,copied))
}
fn open_setup(browser:Browser)->std::io::Result<i32>{
    let exe=browser.path().ok_or(std::io::ErrorKind::NotFound)?;
    let (dir,copied)=match prepare_guide_target(browser,||install(browser),copy_browser_path) {
        Ok(v)=>v,
        Err(e) if e.kind()==std::io::ErrorKind::InvalidData => return Ok(9),
        Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists => return Ok(11),
        Err(e)=>return Err(e),
    };
    if launch_guide(browser,&exe,&dir,copied).is_err(){return Ok(6)}
    Ok(10) // only the guide launch, never a claim that installation completed

}

#[test]
#[ignore="Requires explicit consent and an isolated Chrome profile"]
fn isolated_chrome_prefill_only(){
    let root=std::path::PathBuf::from(std::env::var_os("WAVEBAR_QA_DIR").unwrap());
    let pid=std::env::var("WB_TEST_CHROME_PID").unwrap().parse::<u32>().unwrap();
    let dir=prepare(&root.join("chrome-test"),Browser::Chrome).unwrap();
    let exe=Browser::Chrome.path().unwrap();
    let start=Instant::now();
    let profile=root.join(std::env::var("WB_TEST_PROFILE").unwrap());
    assert_eq!(profile.parent(),Some(root.as_path()));
    assert!(profile.file_name().unwrap().to_string_lossy().starts_with("wavebar-chrome-qa-"));
    let marker=format!("WAVEBAR TEST - {}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
    let file=stage_guide(&dir,Browser::Chrome,&marker,false).unwrap();
    std::process::Command::new(&exe).arg(format!("--user-data-dir={}",profile.display())).arg("--new-window").arg(&file).spawn().unwrap();
    let code=setup_helper(Browser::Chrome,&exe,&dir,start,Some(pid),&marker).unwrap();
    println!("Chrome setup result {code}, elapsed {:?}",start.elapsed());
    // Isolated runs prefill the folder only. No final selection or install.
    assert_eq!(code,3);
}

#[test]
fn setup_only_stages_the_packaged_extension_in_a_test_folder() {
    let root = std::env::temp_dir().join(format!(
        "wb-browser-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let dir = prepare(&root, Browser::Chrome).unwrap();
    assert_eq!(prepare(&root, Browser::Chrome).unwrap(), dir);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4);
    let host = std::fs::read_to_string(root.join("WaveBar-browser.json")).unwrap();
    assert!(host.contains(ORIGIN));
    assert!(Browser::Chrome.page().starts_with("chrome://"));
    assert!(Browser::Edge.page().starts_with("edge://"));
    assert_ne!(Browser::Chrome.vendor(), Browser::Edge.vendor());
    for name in ["manifest.json", "relay.js", "player.js", "worker.js"] {
        assert!(dir.join(name).metadata().unwrap().len() > 0);
        std::fs::remove_file(dir.join(name)).unwrap();
    }
    std::fs::remove_file(root.join("WaveBar-browser.json")).unwrap();
    std::fs::remove_file(root.join(BROWSER_RECEIPT)).unwrap();
    std::fs::remove_dir(dir).unwrap();
    std::fs::remove_dir(root).unwrap();
}
pub(crate) const CONSENT:&str="Вы разрешаете подготовку файлов и подключения. Установку подтвердите сами.";
pub(crate) const SETUP_INFO: &str = READY_NOTICE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SetupStatus { Listed, Manual, Developer, Waiting, Closed, FileError, NamedOnly, Unverified, GuideOpened, HostConflict }
fn setup_status(code: usize) -> SetupStatus {
    match code {
        0 => SetupStatus::Listed, 2 => SetupStatus::Developer, 3 => SetupStatus::Waiting,
        4 => SetupStatus::Closed, 5 => SetupStatus::FileError, 7 => SetupStatus::NamedOnly,
        9 => SetupStatus::Unverified, 10 => SetupStatus::GuideOpened, 11=>SetupStatus::HostConflict,
        _ => SetupStatus::Manual,
    }
}

// Only the selected browser and outcome are retained, in memory. An unchecked
// close/timeout is not success and should not disappear from the next attempt.
static LAST_SETUP:Mutex<Option<(Browser,Option<SetupStatus>)>>=Mutex::new(None);
fn remember_setup(b:Browser,s:Option<SetupStatus>){if let Ok(mut last)=LAST_SETUP.lock(){*last=Some((b,s));}}
fn last_setup()->Option<(Browser,Option<SetupStatus>)>{LAST_SETUP.lock().ok().and_then(|v|*v)}
fn incomplete(s:SetupStatus)->bool{matches!(s,SetupStatus::Waiting|SetupStatus::Closed|SetupStatus::Manual|SetupStatus::Developer)}
fn status_in_picker(last:Option<(Browser,Option<SetupStatus>)>)->Option<&'static str>{
    match last? {
        (_,Some(SetupStatus::Developer))=>Some(DEV_STEP),
        (_,Some(SetupStatus::Waiting))=>Some(CONFIRM_STEP),
        (_,Some(s)) if incomplete(s)=>Some(STOP_GUIDE),
        _=>None,
    }
}
fn installation_body(_browsers:&[Browser],_last:Option<(Browser,Option<SetupStatus>)>)->String{
    loc::tr(INSTALL_NOTICE).to_owned()
}
fn waiting_body(browser:Browser)->String{
    loc::tr(if browser==Browser::Firefox{FIREFOX_PICKER}else{CHROMIUM_PICKER_STEP}).to_owned()
}
unsafe fn show_path_help(hwnd:HWND,_browser:Browser,headline:&str){
    // No duplicated copy/manager buttons in the native chooser. The
    // persistent HTML is the single source of paths and instructions.
    settings_window::popup::info(hwnd,loc::tr("Музыка в браузере"),loc::tr(headline));
}

pub(crate) unsafe fn setup_result(hwnd: HWND, wp: WPARAM, lp: LPARAM) {
    use settings_window::popup;
    let status = setup_status(wp.0);
    let Some(&browser) = Browser::ALL.get(lp.0 as usize) else { return };
    let title = loc::tr("Музыка в браузере");
    if SETTING_UP.load(Ordering::Acquire) || last_setup().is_some_and(|last|last!=(browser,Some(status))){return}
    if incomplete(status) {
        // When the user is in the actual browser/picker, do not steal focus or
        // overlay its permission UI. The outcome and Copy stay in WaveBar and
        // the guide is reachable with Back and Copy Path stays in WaveBar.
        if GetForegroundWindow()==hwnd{
            if status==SetupStatus::Waiting {
                popup::info(hwnd,title,&waiting_body(browser))
            } else {
                show_path_help(hwnd,browser,if status==SetupStatus::Developer {DEV_STEP}else{STOP_GUIDE})
            }
        }
        return;
    }
    match status {
        SetupStatus::Listed => popup::info(hwnd, title, loc::tr(LISTED_NOTICE)),
        SetupStatus::NamedOnly => popup::info(hwnd, title, loc::tr(NAMED_NOTICE)),
        SetupStatus::Waiting | SetupStatus::Closed | SetupStatus::Manual | SetupStatus::Developer | SetupStatus::GuideOpened => {} // guide stays open; no follow-up overlay
        SetupStatus::FileError => popup::info(hwnd, title, loc::tr(WRITE_ERROR)),
        SetupStatus::HostConflict => popup::info(hwnd,title,loc::tr(HOST_CONFLICT)),
        SetupStatus::Unverified => {
            // Do not open/copy a suspect path, retry installation, or change the
            // host. Recovery only recreates the embedded files on explicit request.
            if popup::restore_browser_package(hwnd,title,loc::tr(PACKAGE_UNVERIFIED)) {
                let restored=app_root().and_then(|root| stage_extension(&root,browser)).is_ok();
                popup::info(hwnd,title,loc::tr(if restored {PACKAGE_RESTORED} else {PACKAGE_REPAIR_FAILED}));
            }
        }

    }
}
pub unsafe fn setup(hwnd: HWND, custom: bool) {
    use settings_window::popup;
    let title = loc::tr("Музыка в браузере");
    if !custom && SETTING_UP.load(Ordering::Acquire) {
        if let Some((b,_))=last_setup(){show_path_help(hwnd,b,BUSY_GUIDE)}
        return;
    }
    if custom {
        popup::info(hwnd,loc::tr("Свои домены"),loc::tr("Откройте музыкальный сайт, нажмите WaveBar Music и разрешите доступ. Обновите страницу. Повторный клик отключит сайт. Обычный YouTube исключён."));
        return;
    }
    let browsers: Vec<_> = Browser::ALL
        .into_iter()
        .filter(|b| b.path().is_some())
        .collect();
    if browsers.is_empty() {
        popup::info(hwnd, title, loc::tr("Поддерживаемые браузеры не найдены."));
        return;
    }
    if app_root().is_err(){popup::info(hwnd,title,loc::tr(WRITE_ERROR));return;}
    let labels=browser_labels(&browsers);
    let body=installation_body(&browsers,last_setup().filter(|(b,_)|browsers.contains(b)));
    let Some(browser)=popup::select(hwnd,&body,&labels).and_then(|i|browsers.get(i)).copied() else{return};
    if SETTING_UP.swap(true,Ordering::AcqRel){return;}
    remember_setup(browser,None);
    let owner=hwnd.0 as isize;
    std::thread::spawn(move || {
        let code=open_setup(browser).unwrap_or(5);
        remember_setup(browser,Some(setup_status(code as usize)));
        SETTING_UP.store(false,Ordering::Release);
        let index = Browser::ALL.iter().position(|b| *b == browser).unwrap_or(0);
        let _=PostMessageW(Some(HWND(owner as *mut _)),SETUP_DONE,WPARAM(code as usize),LPARAM(index as isize));
    });
}
#[test]
fn detect_installed_browsers() {
    let mut labels = std::collections::HashSet::new();
    for b in Browser::ALL {
        assert!(labels.insert(b.name()));
        if let Some(path) = b.path() {
            assert!(path.is_file());
            eprintln!("detected {}", b.name())
        }
    }
}
#[test]
fn firefox_has_independent_host_and_manifest() {
    let root = std::env::temp_dir().join(format!(
        "wb-ff-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let dir = prepare(&root, Browser::Firefox).unwrap();
    let host = root.join(Browser::Firefox.host_name());
    let text = std::fs::read_to_string(&host).unwrap();
    assert!(text.contains("allowed_extensions") && !text.contains(ORIGIN));
    assert!(std::fs::read_to_string(dir.join("manifest.json"))
        .unwrap()
        .contains("music@wavebar.local"));
    for file in ["manifest.json", "player.js", "worker.js", "relay.js"] {
        std::fs::remove_file(dir.join(file)).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
    std::fs::remove_file(host).unwrap();
    std::fs::remove_file(root.join(BROWSER_RECEIPT)).unwrap();
    std::fs::remove_dir(root).unwrap();
}
#[test]
fn rejects_video_hosts() {
    for host in [
        "youtube.com",
        "m.youtube.com",
        "www.youtube.com",
        "vkvideo.ru",
        "youtu.be",
        "vk.com/video",
    ] {
        assert!(!allowed(host, true));
    }
    assert!(allowed("music.youtube.com", false) && allowed("vk.com", false));
    assert!(!allowed("music.youtube.com.example.org", false));
    assert!(!allowed("example.org", false));
    assert!(allowed("example.org", true));
}

#[test]
fn metadata_must_match_the_active_browser_song() {
    let packet = |host: &str, title: &str| {
        format!(r#"{{"tab":"1","title":"{title}","artist":"Coastal","host":"{host}"}}"#)
    };
    assert!(accept(&packet("www.youtube.com", "First Light"), 123).is_none());
    accept(&packet("music.youtube.com", "First Light"), 123).unwrap();
    assert!(confirm("Video", "Coastal").is_none());
    assert!(confirm("First Light", "Another band").is_none());
    assert_eq!(
        confirm("First Light", "Coastal").as_deref(),
        Some("music.youtube.com")
    );
    accept(&packet("music.youtube.com", ""), 123).unwrap();
    assert!(confirm("First Light", "Coastal").is_none());
}

#[cfg(test)]
mod setup_package_tests {
    use super::*;
    use std::{fs, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

    fn test_dir(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("wb-{label}-{}-{}", std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()))
    }

    #[test]
    fn exact_bytes_survive_updates_and_missing_or_corrupt_assets_are_repaired() {
        let base = test_dir("browser-скрипты & [A]");
        let exe1 = base.join("old & [1]").join("WaveBar-3.9.exe");
        let exe2 = base.join("Моя музыка & B").join(format!("{}.exe", crate::RELEASE_NAME.replace(' ', "-")));
        for exe in [&exe1, &exe2] {
            fs::create_dir_all(exe.parent().unwrap()).unwrap();
            fs::write(exe, b"fixture, never executed").unwrap();
        }
        let root = base.join("WaveBar");
        for browser in [Browser::Chrome, Browser::Firefox] {
            let folder = prepare_for(&root, browser, &exe1).unwrap();
            let player = folder.join("player.js");
            let relay = folder.join("relay.js");
            let worker = folder.join("worker.js");
            let manifest = folder.join("manifest.json");
            let host = root.join(browser.host_name());
            let host_text = |p: &Path| fs::read_to_string(p).unwrap();
            assert!(host_text(&host).contains(&json_literal(exe1.to_str().unwrap())));
            // A second intact pass must not rewrite a live extension.
            let fixed = UNIX_EPOCH + Duration::from_secs(1_600_000_000);
            fs::OpenOptions::new().write(true).open(&player).unwrap().set_modified(fixed).unwrap();
            let stamp = fs::metadata(&player).unwrap().modified().unwrap();
            let orig_manifest = fs::read(&manifest).unwrap();
            let mut corrupted = fs::read(&worker).unwrap(); corrupted[1] ^= 1;
            fs::write(&worker, &corrupted).unwrap(); // identical length, wrong content
            fs::remove_file(&relay).unwrap();
            fs::write(&manifest, b"{}").unwrap();
            let old_host=fs::read(&host).unwrap();fs::write(&host,b"truncated").unwrap();
            fs::write(root.join("unrelated-user-file.txt"),b"keep").unwrap();
            assert!(prepare_for(&root,browser,&exe2).is_err());
            assert_eq!(fs::read(&host).unwrap(),b"truncated");
            assert_eq!(fs::read(&worker).unwrap(),corrupted);
            // Repair explicitly restores static extension only; it cannot
            // claim or overwrite a modified native-host descriptor.
            stage_extension(&root,browser).unwrap();
            assert_eq!(fs::read(&host).unwrap(),b"truncated");
            // Restore the exact known host in this disposable fixture.
            fs::write(&host,&old_host).unwrap();
            assert_eq!(prepare_for(&root,browser,&exe2).unwrap(),folder);
            assert_eq!(fs::metadata(&player).unwrap().modified().unwrap(), stamp);
            assert_eq!(fs::read(&relay).unwrap(), include_bytes!("../res/browser/relay.js").as_slice());
            assert_eq!(fs::read(&worker).unwrap(), include_bytes!("../res/browser/worker.js").as_slice());
            assert_eq!(fs::read(&manifest).unwrap(), orig_manifest);
            assert!(host_text(&host).contains(&json_literal(exe2.to_str().unwrap())));
            assert!(!host_text(&host).contains(&json_literal(exe1.to_str().unwrap())));
            assert_eq!(fs::read(root.join("unrelated-user-file.txt")).unwrap(), b"keep".as_slice());
        }
        assert_eq!(picker_target(&package_dir(&root, Browser::Chrome), Browser::Chrome), root.join("Browser"));
        assert_eq!(picker_target(&package_dir(&root, Browser::Firefox), Browser::Firefox),
            root.join("Browser-Firefox").join("manifest.json"));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn copy_and_restore_stage_only_the_package_without_binding_a_host() {
        let base = test_dir("browser-stage-only");
        // No real native host, registry, browser or installation is involved.
        fs::create_dir_all(&base).unwrap();
        let host_exe=base.join("previous-fixture.exe"); fs::write(&host_exe,b"fixture").unwrap();
        let ordinary=base.join("keep.txt"); fs::write(&ordinary,b"keep").unwrap();
        for browser in [Browser::Chrome,Browser::Firefox] {
            let host=base.join(browser.host_name());
            let path=package_dir(&base,browser);
            let expected=picker_target(&path,browser);
            assert_eq!(prepare_copy_target(&base,browser).unwrap(),expected);
            assert!(!host.exists(),"copy-only must not create even a host descriptor");
            assert_eq!(prepare_for(&base,browser,&host_exe).unwrap(),path);
            let existing=fs::read(&host).unwrap();
            let stamp=std::time::UNIX_EPOCH+Duration::from_secs(1_600_000_000);
            fs::OpenOptions::new().write(true).open(&host).unwrap().set_modified(stamp).unwrap();
            let before=fs::metadata(&host).unwrap().modified().unwrap();
            // The very same operation called by the Copy button, this time with a
            // pre-existing binding. The fixture exe differs from this runner.
            assert_eq!(prepare_copy_target(&base,browser).unwrap(),expected);
            fs::write(path.join("worker.js"),b"damaged fixture").unwrap();
            fs::remove_file(path.join("relay.js")).unwrap();
            assert_eq!(stage_extension(&base,browser).unwrap(),path);
            assert_eq!(fs::read(path.join("worker.js")).unwrap(),include_bytes!("../res/browser/worker.js").as_slice());
            assert_eq!(fs::read(path.join("relay.js")).unwrap(),include_bytes!("../res/browser/relay.js").as_slice());
            assert_eq!(fs::read(&host).unwrap(),existing);
            assert_eq!(fs::metadata(&host).unwrap().modified().unwrap(),before);
        }
        assert_eq!(fs::read(&ordinary).unwrap(),b"keep".as_slice());
        fs::remove_dir_all(&base).unwrap();
    }
    #[test]
    fn native_browser_chooser_lists_only_actual_browsers(){
        assert!(browser_labels(&[]).is_empty());
        assert_eq!(browser_labels(&[Browser::Firefox]),vec!["Firefox"]);
        assert_eq!(browser_labels(&[Browser::Chrome,Browser::Edge,Browser::Yandex,Browser::Firefox]),vec!["Chrome","Edge","Yandex","Firefox"]);
        let (body,labels)=browser_chooser_fixture();
        assert_eq!(labels.len(),4);
        assert_eq!(body,loc::tr(INSTALL_NOTICE));
        assert!(!body.contains(loc::tr("Скопировать путь"))&&!body.contains(loc::tr(EXTENSIONS_ACTION)));
    }
    #[test]
    fn explicit_browser_target_stages_correct_folder_or_manifest_without_binding(){
        let root=test_dir("copy-switch");
        let choices=[Browser::Firefox,Browser::Yandex,Browser::Chrome];
        for (index,expected) in [(0,"Browser-Firefox/manifest.json"),(1,"Browser"),(0,"Browser-Firefox/manifest.json"),(2,"Browser")] {
            let b=choices[index];
            let target=prepare_copy_target(&root,b).unwrap();
            assert_eq!(target,root.join(expected));
            assert_eq!(target.is_file(),b==Browser::Firefox);
            assert_eq!(target.is_dir(),b!=Browser::Firefox);
            let label=target_label(b);
            let kind=if b==Browser::Firefox{PathKind::Manifest}else{PathKind::Folder};
            assert_eq!(label,format!("{} · {}",choices[index].name(),kind.label()));
            assert!(labelled_path(b,&target).starts_with(&format!("{}\n",label)));
            assert!(fallback_body(b,&target,FALLBACK_NOTICE).contains(&labelled_path(b,&target)));
            let html=guide("fixture",&package_dir(&root,b),b,false,true);
            assert!(html.contains(&format!("<label for=\"wavebar-path\">{}</label>",html_text(&label))));
            assert!(!root.join(b.host_name()).exists(),"staging must not bind or launch a native host");
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn wrong_target_type_is_not_deleted_or_used_as_a_package() {
        let base = test_dir("browser-not-a-file");
        let dir = prepare(&base, Browser::Edge).unwrap();
        let file = dir.join("relay.js");
        fs::remove_file(&file).unwrap(); fs::create_dir(&file).unwrap();
        fs::write(file.join("keep.txt"), "keep").unwrap();
        assert_eq!(prepare(&base, Browser::Edge).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
        assert!(file.join("keep.txt").is_file());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn repair_is_limited_to_existing_wavebar_host_registrations() {
        let base = test_dir("browser-registration");
        let root = base.join("WaveBar");
        let old = base.join("NowPlayingTaskbar");
        let b = Browser::Edge;
        assert!(known_registration(&root, b, &root.join(b.host_name())));
        assert!(!known_registration(&root, b, &old.join(b.host_name())),"legacy/shared host not silently rebound");
        assert!(!known_registration(&root, b, &base.join("Other tool").join(b.host_name())));
        assert!(!known_registration(&root, b, &root.join(Browser::Firefox.host_name())));
        assert!(!known_registration(&root, b, Path::new("")));
    }

    #[test]
    fn paths_are_data_in_json_and_in_the_local_guide() {
        assert_eq!(json_literal("a\\\"b\t\n\u{0}日本語"), "\"a\\\\\\\"b\\u0009\\u000a\\u0000日本語\"");
        let path = Path::new(r"C:\Каталог & [A]\Browser-Firefox");
        let html = guide("A & B", path, Browser::Firefox,false,false);
        assert!(html.contains("A &amp; B"));
        assert!(html.contains(r"Каталог &amp; [A]\Browser-Firefox\manifest.json"));
        assert!(html.contains("default-src 'none'") && html.contains(GUIDE_SCRIPT_HASH) && html.contains(GUIDE_SCRIPT));
    }

    #[test]
    fn both_extension_worlds_match_the_same_exact_native_music_hosts() {
        use std::collections::BTreeSet;
        let expected:BTreeSet<_>=MUSIC_HOSTS.iter().map(|h|format!("https://{h}/*")).collect();
        assert_eq!(expected.len(),MUSIC_HOSTS.len());
        for manifest in [include_str!("../res/browser/manifest.json"),include_str!("../res/browser/firefox.json")] {
            let m=JsonObject::Parse(&HSTRING::from(manifest)).unwrap();
            let sets=m.GetNamedArray(&HSTRING::from("content_scripts")).unwrap();
            assert_eq!(sets.Size().unwrap(),2);
            for (i,world) in ["ISOLATED","MAIN"].into_iter().enumerate() {
                let script=sets.GetObjectAt(i as u32).unwrap();
                assert_eq!(script.GetNamedString(&HSTRING::from("world")).unwrap().to_string(),world);
                let az=script.GetNamedArray(&HSTRING::from("matches")).unwrap();
                let actual:BTreeSet<_>=(0..az.Size().unwrap()).map(|n|az.GetStringAt(n).unwrap().to_string()).collect();
                assert_eq!(actual,expected);
                assert_eq!(actual.len(),az.Size().unwrap() as usize);
            }
        }
        for &h in MUSIC_HOSTS {
            assert!(allowed(h,false));
            assert!(!allowed(&format!("sub.{h}"),false) && !allowed(&format!("{h}.invalid"),false));
        }
        for blocked in ["youtube.com","www.youtube.com","vkvideo.ru","example.org","amazon.com","yandex.ru","qq.com"] {
            assert!(!allowed(blocked,false));
        }
    }

    #[test]
    fn current_vk_audio_host_can_confirm_a_recent_matching_windows_track() {
        let json=r#"{"tab":"vk-domain-migration","host":"vk.ru","title":"QA current VK audio fixture","artist":"QA Artist"}"#;
        accept(json,119470).expect("current first-party VK origin must be accepted without custom permission");
        assert_eq!(confirm("QA current VK audio fixture","QA Artist").as_deref(),Some("vk.ru"));
        assert!(confirm("QA current VK audio fixture","Wrong Artist").is_none());
        assert!(!allowed("vk.ru.invalid",false) && !allowed("vkvideo.ru",false));
        let cleared=r#"{"tab":"vk-domain-migration","host":"vk.ru","title":"","artist":""}"#;
        accept(cleared,119470).unwrap();
    }
    
    #[test]
    fn chrome_and_yandex_expose_the_actual_directory_before_confirmation() {
        let root=test_dir("folder helper Папка & [QA]");
        for (browser,page) in [(Browser::Chrome,"chrome://extensions/"),(Browser::Yandex,"browser://extensions/")] {
            let dir=prepare(&root,browser).unwrap();
            let target=picker_target(&dir,browser);
            assert_eq!(dir,target);
            assert_eq!(browser.page(),page);
            assert_eq!(std::fs::read(dir.join("manifest.json")).unwrap(),include_bytes!("../res/browser/manifest.json"));
            let report=fallback_body(browser,&target,CHROMIUM_PICKER_STEP);
            assert!(report.contains(target.to_str().unwrap()) && report.contains(picker_help(browser)));
            let html=guide(crate::RELEASE_NAME,&dir,browser,false,true);
            assert!(html.contains(&html_text(target.to_str().unwrap())) && html.contains("readonly") && html.contains(page));
            assert!(html.contains(&html_text(&browser_help(browser))) && html.contains(GUIDE_SCRIPT));
            if let Some(proof)=std::env::var_os("WAVEBAR_QA_HANDOFF_DIR") {
                let proof=std::path::PathBuf::from(proof);
                let persistent=prepare(&proof.join("Dedicated QA Файлы & [1]"),browser).unwrap();
                let staged=stage_guide(&persistent,browser,crate::RELEASE_NAME,false).unwrap();
                std::fs::copy(staged,proof.join(format!("{}-handoff.html",browser.name()))).unwrap();
                std::fs::copy(persistent.parent().unwrap().join(BROWSER_GUIDE_DIR).join(GUIDE_VIDEO_NAME),proof.join(GUIDE_VIDEO_NAME)).unwrap();
            }
        }
        assert!(picker_help(Browser::Firefox).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
    
    #[test]
    fn one_persistent_guide_has_a_fresh_title_and_a_manual_exit(){
        let marker="WaveBar Music - sample-123";
        let dir=Path::new(r"C:\QA\WaveBar\Browser");
        for b in Browser::ALL{
            let path=guide_path(dir,b);
            assert_eq!(path.parent(),Some(dir.parent().unwrap().join(BROWSER_GUIDE_DIR).as_path()));
            let g=guide(marker,dir,b,false,true);
            assert!(g.contains(marker) && g.contains(GUIDE_SCRIPT_HASH) && g.contains(b.page()));
            let (primary,help)=g.split_once("<details>").expect("optional migration help collapsed by default");
            assert!(primary.contains(&html_text(loc::tr(if b==Browser::Firefox{FIREFOX_STEP}else{CHROMIUM_OPEN_STEP}))));
            assert!(primary.contains(b.page()) && primary.contains("id=\"copy-path\"") && primary.contains("id=\"copy-address\""));
            assert!(!g.contains("href=") && !g.contains("target=\"_blank\""));
            assert!(help.contains("<summary>") && help.contains(&html_text(loc::tr(OLD_EXTENSION))));
            assert_eq!(g.matches(&html_text(&picker_target(dir,b).display().to_string())).count(),1);
            assert_eq!(g.matches(b.page()).count(),1);
            assert!(g.contains(&html_text(loc::tr("Скопировать путь"))));
            assert!(!guide("WaveBar Music - other-456",dir,b,false,true).contains(marker));
        }
        assert_ne!(guide_path(dir,Browser::Chrome),guide_path(dir,Browser::Edge));
    }
    #[test]
    fn folder_confirmation_steps_are_visible_localized_and_browser_specific(){
        for &lang in &loc::IDS[1..]{
            for key in [INSTALL_NOTICE,CONSENT,MANAGER_GUIDE,CHROMIUM_OPEN_STEP,CHROMIUM_PICKER_STEP,FIREFOX_STEP,FIREFOX_PICKER,COPY_ADDRESS,COPIED_ADDRESS,COPY_ADDRESS_MANUAL,REFRESH_STEP,OLD_EXTENSION,WRITE_ERROR,HOST_CONFLICT]{
                let text=loc::local(lang,key);assert!(!text.is_empty());
                if lang!=2{assert_ne!(text,key,"missing localization {lang}: {key}");}
            }
        }
        let dir=Path::new(r"C:\QA\WaveBar\Browser");
        for browser in Browser::ALL{
            let initial=installation_body(&[browser],None);
            assert_eq!(initial,loc::tr(INSTALL_NOTICE));
            let html=guide("fixture",dir,browser,false,true);
            let (primary,manual)=html.split_once("<details>").unwrap();
            let folder=browser!=Browser::Firefox;
            assert!(!initial.contains(loc::tr(CHROMIUM_OPEN_STEP))&&!initial.contains(loc::tr(CHROMIUM_PICKER_STEP)));
            assert_eq!(primary.contains(&html_text(loc::tr(CHROMIUM_OPEN_STEP))),folder);
            assert_eq!(primary.contains(&html_text(loc::tr(CHROMIUM_PICKER_STEP))),folder);
            assert!(manual.contains(&html_text(loc::tr(OLD_EXTENSION)))&&!manual.contains("<input"));
            if folder{
                if browser==Browser::Yandex{assert!(primary.contains(&html_text(loc::tr(YANDEX_LIMIT))));}
            }else{
                assert!(primary.contains(&html_text(loc::tr("В Firefox расширение работает до перезапуска."))));
                assert!(primary.contains(&html_text(loc::tr(FIREFOX_STEP))) && primary.contains(&html_text(loc::tr(FIREFOX_PICKER))));
            }
            assert_eq!(primary.matches("class=\"step\"").count(),3);
        }
        let mixed=installation_body(&[Browser::Chrome,Browser::Edge,Browser::Yandex,Browser::Firefox],Some((Browser::Chrome,Some(SetupStatus::Waiting))));
        assert_eq!(mixed,loc::tr(INSTALL_NOTICE));
        assert!(!mixed.contains(loc::tr(CONFIRM_STEP))&&!mixed.contains(loc::tr(CHROMIUM_PICKER_STEP)));
        assert!(!mixed.contains(loc::tr("В Firefox расширение работает до перезапуска.")));
    }
    #[test]
    fn guide_first_stages_exact_video_and_keeps_actions_explicit(){
        let old=LANG.load(Ordering::Relaxed);
        struct RestoreLang(u32);
        impl Drop for RestoreLang{fn drop(&mut self){LANG.store(self.0,Ordering::Relaxed);}}
        let _restore=RestoreLang(old);
        let mut disposable=false;
        let root=std::env::var_os("WAVEBAR_QA_GUIDE_DIR").map(PathBuf::from).unwrap_or_else(||{disposable=true;test_dir("guide-first")});
        fs::create_dir_all(&root).unwrap();
        for &lang in &loc::IDS[1..] {
            LANG.store(lang,Ordering::Relaxed);
            for key in [EXTENSIONS_ACTION,COPY_ADDRESS,COPIED_ADDRESS,COPY_ADDRESS_MANUAL,MANAGER_GUIDE,COPY_MANUAL,COPY_UNAVAILABLE,VIDEO_CAPTION,FIREFOX_VIDEO_CAPTION] {
                assert!(!loc::tr(key).is_empty());if lang!=2 {assert_ne!(loc::tr(key),key);}
            }
            let lang_root=root.join(format!("lang-{lang}"));
            for b in [Browser::Chrome,Browser::Edge,Browser::Yandex,Browser::Firefox] {
                let dir=prepare(&lang_root,b).unwrap();
                let path=picker_target(&dir,b);
                let file=stage_guide(&dir,b,"WaveBar Guide QA",false).unwrap();
                let html=fs::read_to_string(&file).unwrap();
                let copied=guide("QA",&dir,b,true,true);
                let (video,bytes)=guide_video(b);
                assert!(html.contains("<video") && html.find("<video").unwrap()<html.find("<h1>").unwrap());
                assert!(html.contains(&format!("src=\"{video}\" width=\"1920\" height=\"1080\"")));
                assert!(html.contains("width:min(100%,680px)") && html.contains("aspect-ratio:16/9") && html.contains("object-fit:contain"));
                assert_eq!(fs::read(lang_root.join(BROWSER_GUIDE_DIR).join(video)).unwrap(),bytes);
                assert!(html.contains(&html_text(loc::tr(if b==Browser::Firefox{FIREFOX_VIDEO_CAPTION}else{VIDEO_CAPTION}))));
                assert_eq!(fs::read_dir(&dir).unwrap().count(),4,"video/guide not in extension package");
                assert!(html.contains(&html_text(&path.to_string_lossy())) && html.contains(&html_text(loc::tr(EXTENSIONS_FALLBACK))));
                assert!(!html.contains("href=") && html.contains("data-copy=\"extension-page\"") && html.contains("data-copy=\"wavebar-path\""));
                assert_eq!(html.matches(b.page()).count(),1);
                assert!(html.contains(&format!("script-src 'sha256-{}'",GUIDE_SCRIPT_HASH)));
                assert!(html.contains("media-src 'self' file:") && !html.contains("http-equiv=\"refresh\""));
                assert!(html.contains(&format!("data-manual=\"{}\"></p>",html_text(loc::tr(COPY_MANUAL)))));
                assert!(copied.contains(&format!("data-manual=\"{}\">{}</p>",html_text(loc::tr(COPY_MANUAL)),html_text(loc::tr(COPIED_NOTICE)))));
                let exe=Path::new(r"E:\QA folder\browser.exe");
                let (marker_file,marker)=stage_extension_marker(&lang_root,b).unwrap();
                assert_ne!(marker_file,file);
                let marker_html=fs::read_to_string(&marker_file).unwrap();
                assert!(marker_html.contains(&html_text(&marker)) && marker_html.contains(b.page()));
                assert!(marker_html.contains(&html_text(loc::tr(MANAGER_GUIDE))) && marker_html.contains("data-copy=\"extension-page\"") && !marker_html.contains("href="));
                let second=if b==Browser::Firefox{std::ffi::OsStr::new(b.page())}else{marker_file.as_os_str()};
                let grouped=browser_setup_tabs(b,exe,&file,second);
                let mut expected=Vec::new();
                if b!=Browser::Firefox{expected.push(std::ffi::OsStr::new("--new-window"));}
                expected.extend([file.as_os_str(),second]);
                assert_eq!(grouped.get_program(),exe.as_os_str());
                assert_eq!(grouped.get_args().collect::<Vec<_>>(),expected);
                let helper=navigation_helper_command(b,exe,&lang_root,&marker_file,&marker,&file,"WaveBar Guide QA").unwrap();
                let env:std::collections::BTreeMap<_,_>=helper.get_envs().filter_map(|(k,v)|v.map(|v|(k.to_string_lossy().into_owned(),v.to_string_lossy().into_owned()))).collect();
                for (key,value) in [("WAVE_NAV_ONLY","1"),("WAVE_AUTO_FOLDER","0"),("WAVE_PAGE",b.page()),("WAVE_MARKER",marker.as_str()),("WAVE_MARKER_FILE",marker_file.to_str().unwrap()),("WAVE_PAIR_GUIDE",file.to_str().unwrap()),("WAVE_PAIR_TITLE","WaveBar Guide QA"),("WAVE_EXE",exe.to_str().unwrap())]{
                    assert_eq!(env.get(key).map(String::as_str),Some(value));
                }
                assert!(!env.keys().any(|k|k.starts_with("WAVE_FILE_")));
                assert!(helper.get_program().to_string_lossy().ends_with("powershell.exe"));
            }
        }
        let rejected=root.join("bad-media");let dir=prepare(&rejected,Browser::Chrome).unwrap();
        fs::create_dir_all(rejected.join(BROWSER_GUIDE_DIR).join(GUIDE_VIDEO_NAME)).unwrap();
        let fallback=fs::read_to_string(stage_guide(&dir,Browser::Chrome,"QA no video",false).unwrap()).unwrap();
        assert!(!fallback.contains("<video") && fallback.contains(&html_text(loc::tr(CHROMIUM_PICKER_STEP))));
        assert!(rejected.join(BROWSER_GUIDE_DIR).join(GUIDE_VIDEO_NAME).is_dir());
        let rejected_ff=root.join("bad-firefox-media");let dir=prepare(&rejected_ff,Browser::Firefox).unwrap();
        fs::create_dir_all(rejected_ff.join(BROWSER_GUIDE_DIR).join(GUIDE_FIREFOX_VIDEO_NAME)).unwrap();
        let fallback_ff=fs::read_to_string(stage_guide(&dir,Browser::Firefox,"QA no Firefox video",false).unwrap()).unwrap();
        assert!(!fallback_ff.contains("<video") && fallback_ff.contains(&html_text(loc::tr(FIREFOX_PICKER))));
        assert!(rejected_ff.join(BROWSER_GUIDE_DIR).join(GUIDE_FIREFOX_VIDEO_NAME).is_dir());
        if disposable {assert!(root.starts_with(std::env::temp_dir()));fs::remove_dir_all(root).unwrap();}
    }
    #[test]
    fn installed_browser_files_are_relative_to_actual_executable_and_receipt_exact(){
        assert_eq!(sha256(b"abc").unwrap(),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let base=test_dir("actual install");
        let root=base.join("Pictures & [QA] Музыка").join("WaveBar-1.0");
        fs::create_dir_all(&root).unwrap();
        let exe=root.join("WaveBar-1.0.exe");fs::write(&exe,b"not executed").unwrap();
        let legacy=base.join("legacy shared");fs::create_dir(&legacy).unwrap();
        fs::write(legacy.join("WaveBar-browser.json"),b"keep legacy registration").unwrap();
        assert_eq!(install_root_for(&exe).unwrap(),root);
        assert!(install_root_for(Path::new("relative.exe")).is_err());
        for b in Browser::ALL{
            let dir=prepare_for(&root,b,&exe).unwrap();
            assert_eq!(dir.parent(),Some(root.as_path()));
            let html=stage_guide(&dir,b,"WaveBar QA",true).unwrap();
            let (marker,_)=stage_extension_marker(&root,b).unwrap();
            assert_eq!(html.parent(),Some(root.join(BROWSER_GUIDE_DIR).as_path()));
            assert_eq!(marker.parent(),html.parent());
            assert_eq!(fs::read_to_string(root.join(b.host_name())).unwrap(),host_contents(b,&exe).unwrap());
            assert_eq!(fs::read_dir(dir).unwrap().count(),4);
        }
        let owned=read_owned(&root,false).unwrap();assert_eq!(owned.entries.len(),24);
        for (rel,(hash,size)) in owned.entries{let data=fs::read(root.join(rel)).unwrap();assert_eq!(data.len() as u64,size);assert_eq!(sha256(&data).unwrap(),hash);}
        assert_eq!(fs::read(legacy.join("WaveBar-browser.json")).unwrap(),b"keep legacy registration");
        assert_eq!(fs::read(root.join(BROWSER_GUIDE_DIR).join(GUIDE_VIDEO_NAME)).unwrap(),include_bytes!("../res/browser/setup-guide.mp4").as_slice());
        assert_eq!(fs::read(root.join(BROWSER_GUIDE_DIR).join(GUIDE_FIREFOX_VIDEO_NAME)).unwrap(),include_bytes!("../res/browser/setup-guide-firefox.mp4").as_slice());
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn foreign_unmarked_browser_folder_or_host_is_never_overwritten(){
        let root=test_dir("foreign browser");let dir=root.join("Browser");
        fs::create_dir_all(&dir).unwrap();fs::write(dir.join("manifest.json"),b"foreign extension").unwrap();
        assert!(prepare(&root,Browser::Chrome).is_err());
        assert_eq!(fs::read(dir.join("manifest.json")).unwrap(),b"foreign extension");
        assert_eq!(fs::read_dir(&dir).unwrap().count(),1);
        assert!(!root.join(BROWSER_RECEIPT).exists()&&!root.join(Browser::Chrome.host_name()).exists());
        fs::remove_file(dir.join("manifest.json")).unwrap();fs::write(dir.join("personal.txt"),b"keep").unwrap();
        assert!(prepare(&root,Browser::Chrome).is_err());assert_eq!(fs::read_dir(&dir).unwrap().count(),1);
        fs::remove_file(dir.join("personal.txt")).unwrap();
        fs::write(root.join(Browser::Chrome.host_name()),b"foreign host").unwrap();
        assert!(prepare(&root,Browser::Chrome).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(),0);
        assert_eq!(fs::read(root.join(Browser::Chrome.host_name())).unwrap(),b"foreign host");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn moved_browser_receipt_requires_explicit_exact_reconnection(){
        let base=test_dir("move package");let old=base.join("old");let new=base.join("new");
        fs::create_dir_all(&old).unwrap();let exe=old.join("WaveBar-1.0.exe");fs::write(&exe,b"fixture").unwrap();
        let dir=prepare_for(&old,Browser::Chrome,&exe).unwrap();
        stage_guide(&dir,Browser::Chrome,"old guide",false).unwrap();
        fs::rename(&old,&new).unwrap();let moved_exe=new.join("WaveBar-1.0.exe");
        assert!(read_owned(&new,false).is_err());
        let worker=new.join("Browser/worker.js");let bytes=fs::read(&worker).unwrap();fs::write(&worker,b"changed").unwrap();
        assert!(read_owned(&new,true).is_err());assert!(prepare_for(&new,Browser::Chrome,&moved_exe).is_err());
        assert_eq!(fs::read(&worker).unwrap(),b"changed");fs::write(&worker,&bytes).unwrap();
        assert!(read_owned(&new,true).is_ok());
        prepare_for(&new,Browser::Chrome,&moved_exe).unwrap();
        assert!(read_owned(&new,false).is_ok());
        assert_eq!(fs::read_to_string(new.join(Browser::Chrome.host_name())).unwrap(),host_contents(Browser::Chrome,&moved_exe).unwrap());
        assert!(!old.exists());fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn extension_display_version_is_one_and_update_identity_is_unchanged(){
        let chromium=JsonObject::Parse(&HSTRING::from(include_str!("../res/browser/manifest.json"))).unwrap();
        let firefox=JsonObject::Parse(&HSTRING::from(include_str!("../res/browser/firefox.json"))).unwrap();
        for m in [&chromium,&firefox] {
            assert_eq!(m.GetNamedString(&HSTRING::from("name")).unwrap().to_string(),"WaveBar Music");
        }
        // Chromium displays version_name and retains its internal update sequence.
        assert_eq!(chromium.GetNamedString(&HSTRING::from("version")).unwrap().to_string(),"5.5");
        assert_eq!(chromium.GetNamedString(&HSTRING::from("version_name")).unwrap().to_string(),"1.0");
        // Firefox has no version_name support; its real manifest version is displayed.
        assert_eq!(firefox.GetNamedString(&HSTRING::from("version")).unwrap().to_string(),"1.0");
        assert!(firefox.GetNamedString(&HSTRING::from("version_name")).is_err());
        assert!(include_str!("../res/browser/firefox.json").contains("music@wavebar.local"));
        assert_eq!(ORIGIN,"chrome-extension://fjcnlgjiijcbmlcfpddbdiloihcmedjd/");
    }
    #[test]
    fn firefox_version_migrates_exact_shipped_manifests_and_keeps_foreign_files(){
        let current=include_str!("../res/browser/firefox.json");
        // Test the actual CRLF release bytes independently of checkout line endings.
        let crlf=current.replace("\r\n","\n").replace('\n',"\r\n");
        let historic=crlf.replacen("  \"version\": \"1.0\",","  \"version\": \"5.5\",",1);
        let display=historic.replacen("  \"version\": \"5.5\",",
            "  \"version\": \"5.5\",\r\n  \"version_name\": \"1.0\",",1);
        let foreign=format!("{display} ");
        assert!(!recognized_legacy_firefox_manifest("Browser/manifest.json",display.as_bytes()).unwrap());
        for (label,before,ok) in [("old",historic.as_str(),true),("display",display.as_str(),true),
                                  ("current",current,true),("changed",foreign.as_str(),false)] {
            let root=test_dir(&format!("firefox-version-{label}"));let dir=root.join("Browser-Firefox");
            fs::create_dir_all(&dir).unwrap();
            let manifest=dir.join("manifest.json");fs::write(&manifest,before).unwrap();
            let personal=dir.join("unrelated.txt");fs::write(&personal,b"keep").unwrap();
            let result=prepare(&root,Browser::Firefox);
            assert_eq!(result.is_ok(),ok,"{label}: {result:?}");
            assert_eq!(fs::read(&manifest).unwrap(),if ok{current.as_bytes()}else{before.as_bytes()});
            assert_eq!(fs::read(&personal).unwrap(),b"keep");
            assert_eq!(root.join(BROWSER_RECEIPT).is_file(),ok);
            assert_eq!(root.join(Browser::Firefox.host_name()).is_file(),ok);
            assert_eq!(dir.join("worker.js").is_file(),ok);
            if ok {assert_eq!(prepare(&root,Browser::Firefox).unwrap(),dir);}
            fs::remove_dir_all(&root).unwrap();
        }
    }
    #[test]
    fn recognized_browser_host_bindings_only_current_legacy_and_other_exact_wavebar(){
        let base=test_dir("host recognition");let root=base.join("current");let other=base.join("other");
        let legacy=base.join("Local");fs::create_dir_all(&root).unwrap();fs::create_dir_all(&other).unwrap();
        let b=Browser::Chrome;let exe=other.join("WaveBar-1.0.exe");fs::write(&exe,b"fixture").unwrap();
        let host=other.join(b.host_name());fs::write(&host,host_contents(b,&exe).unwrap()).unwrap();
        assert!(registration_allowed(&root,b,None,Some(&legacy)));
        assert!(registration_allowed(&root,b,Some(&root.join(b.host_name())),Some(&legacy)));
        assert!(!registration_allowed(&root,b,Some(&host),Some(&legacy)),"canonical unmarked other host is unknown");
        prepare_for(&other,b,&exe).unwrap();
        assert!(registration_allowed(&root,b,Some(&host),Some(&legacy)));
        let legacy_host=legacy.join("WaveBar").join(b.host_name());
        assert!(registration_allowed(&root,b,Some(&legacy_host),Some(&legacy)));
        fs::create_dir_all(legacy_host.parent().unwrap()).unwrap();
        fs::write(&legacy_host,b"foreign").unwrap();
        assert!(!registration_allowed(&root,b,Some(&legacy_host),Some(&legacy)));
        assert_eq!(fs::read(&legacy_host).unwrap(),b"foreign");
        let unrelated=other.join("AnotherTool.exe");fs::write(&unrelated,b"fixture").unwrap();
        fs::write(&host,host_contents(b,&unrelated).unwrap()).unwrap();
        assert!(!registration_allowed(&root,b,Some(&host),Some(&legacy)));
        assert!(!registration_allowed(&root,b,Some(&base.join("unknown").join(b.host_name())),Some(&legacy)));
        assert!(!registration_allowed(&root,b,Some(&other.join("other.json")),Some(&legacy)));
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn browser_atomic_publication_refuses_appeared_or_changed_destination(){
        let root=test_dir("no replacement");fs::create_dir_all(&root).unwrap();let dst=root.join("fixture");
        fs::write(&dst,b"foreign appeared").unwrap();
        assert!(ensure_file(&root,&dst,b"new",None).is_err());assert_eq!(fs::read(&dst).unwrap(),b"foreign appeared");
        assert!(ensure_file(&root,&dst,b"new",Some(b"old snapshot")).is_err());assert_eq!(fs::read(&dst).unwrap(),b"foreign appeared");
        assert!(ensure_file(&root,&dst,b"owned update",Some(b"foreign appeared")).is_ok());assert_eq!(fs::read(&dst).unwrap(),b"owned update");
        fs::remove_file(&dst).unwrap();
        ensure_file(&root,&dst,b"fresh",None).unwrap();assert_eq!(fs::read(&dst).unwrap(),b"fresh");
        assert_eq!(fs::read_dir(&root).unwrap().count(),1);fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore="Uses a disposable private RegLoadAppKey hive, never actual HKCU"]
    fn native_browser_host_registration_refuses_unknown_and_rebinds_only_verified(){
        use windows::Win32::System::Registry::*;
        use std::{io::ErrorKind,os::windows::ffi::OsStrExt};
        // Explicit fixture path must lie in this process's private temp root.
        let hp=PathBuf::from(std::env::var_os("WAVEBAR_QA_HOST_HIVE").expect("private hive fixture"));
        assert!(hp.is_absolute()&&hp.starts_with(std::env::temp_dir())&&hp.is_file());
        let mut h=HKEY::default();
        assert!(unsafe{RegLoadAppKeyW(&HSTRING::from(hp.to_str().unwrap()),&mut h,(KEY_READ|KEY_WRITE).0,1,None)}.is_ok());
        let _hive=BrowserRegKey(h);
        let b=Browser::Edge;
        assert!(registered_host_at(h,b).unwrap().is_none(),"private seed host key must be empty");
        let base=test_dir("actual private host");
        let a=base.join("First");let c=base.join("Second");let f=base.join("Refused");
        for root in [&a,&c,&f]{fs::create_dir_all(root).unwrap();fs::write(root.join("WaveBar-1.0.exe"),b"fixture only").unwrap();}
        let first=a.join(b.host_name());let second=c.join(b.host_name());
        install_at(h,&a,&a.join("WaveBar-1.0.exe"),b,None).unwrap();
        assert_eq!(registered_host_at(h,b).unwrap(),Some(first.clone()));
        let prior=fs::read(&first).unwrap();
        install_at(h,&c,&c.join("WaveBar-1.0.exe"),b,None).unwrap();
        assert_eq!(registered_host_at(h,b).unwrap(),Some(second.clone()));
        assert_eq!(fs::read(&first).unwrap(),prior,"old host manifest retained");
        assert!(set_registered_host_at(h,b,Some(&first),&first).is_err(),"stale snapshot refused");
        assert_eq!(registered_host_at(h,b).unwrap(),Some(second.clone()));
        let key=open_host_key(h,b,true,false).unwrap().unwrap();
        let value=|p:&Path|{let v:Vec<u16>=p.as_os_str().encode_wide().chain(Some(0)).collect();v.into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>()};
        let foreign=f.join("unknown.json");let foreign_data=value(&foreign);
        assert!(unsafe{RegSetValueExW(key.0,PCWSTR::null(),None,REG_SZ,Some(&foreign_data))}.is_ok());
        assert_eq!(install_at(h,&f,&f.join("WaveBar-1.0.exe"),b,None).unwrap_err().kind(),ErrorKind::AlreadyExists);
        assert_eq!(registered_host_at(h,b).unwrap(),Some(foreign.clone()));
        assert!(!f.join("Browser").exists()&&!f.join(BROWSER_RECEIPT).exists());
        // Restore only the synthetic hive value for the next independent case.
        let exact=value(&second);
        assert!(unsafe{RegSetValueExW(key.0,PCWSTR::null(),None,REG_SZ,Some(&exact))}.is_ok());
        assert!(unsafe{RegSetValueExW(key.0,w!("foreign-value"),None,REG_DWORD,Some(&[1,0,0,0]))}.is_ok());
        assert!(registered_host_at(h,b).is_err());
        assert_eq!(install_at(h,&f,&f.join("WaveBar-1.0.exe"),b,None).unwrap_err().kind(),ErrorKind::AlreadyExists);
        assert!(unsafe{RegDeleteValueW(key.0,w!("foreign-value"))}.is_ok());
        assert_eq!(registered_host_at(h,b).unwrap(),Some(second.clone()));
        let mut child=HKEY::default();
        assert!(unsafe{RegCreateKeyExW(key.0,w!("foreign-child"),None,PCWSTR::null(),REG_OPTION_NON_VOLATILE,KEY_READ|KEY_WRITE,None,&mut child,None)}.is_ok());
        let _child=BrowserRegKey(child);
        assert!(registered_host_at(h,b).is_err());
        assert_eq!(install_at(h,&f,&f.join("WaveBar-1.0.exe"),b,None).unwrap_err().kind(),ErrorKind::AlreadyExists);
        drop(_child);drop(key);
        let ff=Browser::Firefox;let key=open_host_key(h,ff,true,true).unwrap().unwrap();
        assert!(unsafe{RegSetValueExW(key.0,PCWSTR::null(),None,REG_DWORD,Some(&[1,0,0,0]))}.is_ok());
        assert!(registered_host_at(h,ff).is_err());
        assert_eq!(install_at(h,&f,&f.join("WaveBar-1.0.exe"),ff,None).unwrap_err().kind(),ErrorKind::AlreadyExists);
        assert!(!f.join("Browser-Firefox").exists()&&!f.join(BROWSER_RECEIPT).exists());
        drop(key);drop(_hive);fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn prepared_path_copy_is_exact_and_never_attempted_on_failed_preparation(){
        let dir=PathBuf::from(r"E:\Test folder\Музыка\Browser");
        for b in Browser::ALL {
            let mut slot="existing clipboard".to_owned();
            let bad=prepare_guide_target(b,||Err(std::io::ErrorKind::InvalidData.into()),|_|panic!("failed preparation must not copy"));
            assert!(bad.is_err() && slot=="existing clipboard");
            let (got,copied)=prepare_guide_target(b,||Ok(dir.clone()),|_|Err("clipboard unavailable".into())).unwrap();
            assert_eq!(got,dir);assert!(!copied && slot=="existing clipboard");
            let (got,copied)=prepare_guide_target(b,||Ok(dir.clone()),|value|{slot=value.to_owned();Ok(())}).unwrap();
            assert_eq!(got,dir);assert!(copied);assert_eq!(slot,picker_target(&dir,b).to_string_lossy());
        }
    }
    #[test]
    fn only_a_listed_identity_is_reported_as_verified() {
        assert_eq!(setup_status(0), SetupStatus::Listed);
        assert_eq!(setup_status(7), SetupStatus::NamedOnly);
        assert_eq!(setup_status(9), SetupStatus::Unverified);
        assert_eq!(setup_status(2), SetupStatus::Developer);
        assert_eq!(setup_status(3), SetupStatus::Waiting);
        assert_eq!(setup_status(4), SetupStatus::Closed);
        assert_eq!(setup_status(5), SetupStatus::FileError);
        assert_eq!(setup_status(6), SetupStatus::Manual);
        assert_eq!(setup_status(23), SetupStatus::Manual);
        assert_eq!(setup_status(10), SetupStatus::GuideOpened);
    }

    #[test]
    fn shipped_powershell_parser_and_uia_bootstrap_without_any_browser() {
        // Exercises the production CommandLineToArgvW / PowerShell path and the
        // actual UIA interop compilation. A nonexistent bundle returns before
        // reading a process/window, setting focus, or spawning a browser.
        let missing = test_dir("browser-missing [QA]");
        assert!(!missing.exists());
        let code = setup_helper(Browser::Chrome, &std::env::current_exe().unwrap(),
            &missing, Instant::now(), None, "WAVEBAR OFFLINE QA").unwrap();
        assert_eq!(code, 9);
    }
}
