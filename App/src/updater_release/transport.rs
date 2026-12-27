//! Fetch exactly one repository's public latest metadata, then only prepared asset paths.
use super::{check,manifest,Error,Result,MAX_ARCHIVE,MAX_MANIFEST,JSON,SIG};
use std::ffi::c_void;
use std::sync::atomic::AtomicBool;
use std::time::{Duration,Instant};
use windows::core::{w,HSTRING,PCWSTR};

use windows::Win32::Networking::WinHttp::*;


const API:&str="api.github.com";
const SITE:&str="github.com";
const API_PATH:&str="/repos/lawerudge/WaveBar/releases/latest";
const PREFIX:&str="/lawerudge/WaveBar/releases/download/";
pub(super) struct Release{pub tag:String,pub archive_name:String,pub json_size:u64,pub archive_size:u64,pub notes:String}
pub(super) fn decode_release(data:&[u8],expected_tag:&str)->Result<Release>{
    let ver=manifest::version(expected_tag)?;
    let r=super::github_json::parse(data)?;
    if r.field("draft")?.boolean()? || r.field("prerelease")?.boolean()? {return Err(Error::Unavailable);}
    let tag=r.field("tag_name")?.text()?;
    if tag!=expected_tag{return Err(Error::Version);}
    let archive_name=format!("WaveBar-{}-Portable.zip",manifest::compact(ver));
    let a=r.field("assets")?.array()?;
    if a.len()>100{return Err(Error::Size);}
    let mut sizes=[None;3];
    for item in a {
        let name=item.field("name")?.text()?;
        let Some(idx)=[JSON,SIG,archive_name.as_str()].iter().position(|v|*v==name)else{continue;};
        let url=format!("https://{SITE}{PREFIX}{tag}/{name}");
        let value=item.field("size")?.uint()?;
        if value==0 || value>MAX_ARCHIVE {return Err(Error::Size);}
        if item.field("state")?.text()?!="uploaded" || item.field("browser_download_url")?.text()?!=url ||
            sizes[idx].replace(value).is_some() {return Err(Error::Invalid);}
    }
    let [Some(json_size),Some(64),Some(archive_size)]=sizes else{return Err(Error::Invalid);};
    if json_size>MAX_MANIFEST as u64{return Err(Error::Size);}
    // Plain text only, separate from the signed machine-readable manifest.
    let notes=r.field("body").and_then(|b|b.text()).unwrap_or_default().chars()
        .filter(|&c| (!c.is_control()||c=='\n') && !matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(2048).collect();
    Ok(Release{tag:tag.to_owned(),archive_name,json_size,archive_size,notes})
}
pub(super) fn latest(tag:&str,cancel:&AtomicBool)->Result<Release>{
    let mut buf=Vec::new();
    stream(API,API_PATH,1<<20,None,false,cancel,|b|{buf.extend_from_slice(b);Ok(())})?;
    decode_release(&buf,tag)
}
pub(super) fn small(tag:&str,name:&str,size:u64,cancel:&AtomicBool)->Result<Vec<u8>>{
    if !matches!(name,JSON|SIG)||size>MAX_MANIFEST as u64 {return Err(Error::Size);}
    let mut buf=Vec::new();asset(tag,name,size,cancel,|b|{buf.extend_from_slice(b);Ok(())})?; Ok(buf)
}
pub(super) fn asset(tag:&str,name:&str,size:u64,cancel:&AtomicBool,sink:impl FnMut(&[u8])->Result<()>)->Result<()> {
    let ver=manifest::version(tag)?;
    if !matches!(name,JSON|SIG) && name!=format!("WaveBar-{}-Portable.zip",manifest::compact(ver)){return Err(Error::Invalid);}
    if size==0 || size>MAX_ARCHIVE {return Err(Error::Size);}
    stream(SITE,&format!("{PREFIX}{tag}/{name}"),size,Some(size),true,cancel,sink)
}
struct Handle(*mut c_void);
impl Handle {fn new(raw:*mut c_void)->Result<Self>{if raw.is_null(){Err(Error::Network)}else{Ok(Self(raw))}}}
impl Drop for Handle {fn drop(&mut self){unsafe{let _=WinHttpCloseHandle(self.0);}}}
/// Only GitHub's exact release CDN hosts; never allow wildcard cloud hosts,
/// userinfo, explicit ports, plain HTTP, relative hops, fragments or escapes in the path.
pub(super) fn redirect(url:&str)->Result<(&str,&str)> {
    if url.len()>8192 || !url.is_ascii() || url.bytes().any(|b|b<=32 || b==127 || matches!(b,b'\\'|b'#')){return Err(Error::Redirect);}
    let u=url.strip_prefix("https://").ok_or(Error::Redirect)?;
    let (host,_)=u.split_once('/').ok_or(Error::Redirect)?;
    if !matches!(host,"release-assets.githubusercontent.com"|"objects.githubusercontent.com"){return Err(Error::Redirect);}
    let path=&u[host.len()..];
    let route=path.split('?').next().unwrap_or("");
    let tail=route.strip_prefix("/github-production-release-asset/").ok_or(Error::Redirect)?;
    if tail.is_empty() || tail.split('/').any(|p|p.is_empty()||p=="."||p==".."||!p.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_.".contains(&b))){return Err(Error::Redirect);}
    Ok((host,path))
}
fn header(handle:*mut c_void,id:u32)->Result<String> {
    let mut buf=[0u16;8194];let mut n=(buf.len()*2) as u32;
    unsafe{WinHttpQueryHeaders(handle,id,PCWSTR::null(),Some(buf.as_mut_ptr().cast()),&mut n,std::ptr::null_mut())}.map_err(|_|Error::Network)?;
    if n%2!=0 || n as usize>buf.len()*2{return Err(Error::Network);}
    String::from_utf16(&buf[..n as usize/2]).map_err(|_|Error::Network)
}
fn stream(host:&str,path:&str,cap:u64,exact:Option<u64>,cdn:bool,cancel:&AtomicBool,mut sink:impl FnMut(&[u8])->Result<()>)->Result<()> {
    check(cancel)?;
    let began=Instant::now();
    let max_time=if cap>MAX_MANIFEST as u64{Duration::from_secs(30*60)}else{Duration::from_secs(40)};
    let live=||{check(cancel)?;if began.elapsed()>=max_time{Err(Error::Network)}else{Ok(())}};
    unsafe {
        let session=Handle::new(WinHttpOpen(w!("WaveBar-Release-Updater"),WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,PCWSTR::null(),PCWSTR::null(),0))?;
        WinHttpSetTimeouts(session.0,3000,5000,5000,6000).map_err(|_|Error::Network)?;
        let mut host=host.to_owned();let mut path=path.to_owned();
        for hop in 0..=3{
            live()?;
            let conn=Handle::new(WinHttpConnect(session.0,&HSTRING::from(&host),443,0))?;
            let req=Handle::new(WinHttpOpenRequest(conn.0,w!("GET"),&HSTRING::from(&path),PCWSTR::null(),PCWSTR::null(),std::ptr::null(),
                WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE_QUERY))?;
            let no_auth=WINHTTP_DISABLE_AUTHENTICATION|WINHTTP_DISABLE_REDIRECTS|WINHTTP_DISABLE_COOKIES;
            for (id,v) in [(WINHTTP_OPTION_REDIRECT_POLICY,WINHTTP_OPTION_REDIRECT_POLICY_NEVER),
                    (WINHTTP_OPTION_DISABLE_FEATURE,no_auth),(WINHTTP_OPTION_AUTOLOGON_POLICY,WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH)]{
                WinHttpSetOption(Some(req.0.cast_const()),id,Some(&v.to_ne_bytes())).map_err(|_|Error::Network)?;
            }
            let accept=if cdn{"Accept: application/octet-stream\r\nAccept-Encoding: identity\r\n"}else{"Accept: application/vnd.github+json\r\nCache-Control: no-cache\r\nAccept-Encoding: identity\r\n"};
            let h:Vec<u16>=accept.encode_utf16().collect();
            live()?;WinHttpSendRequest(req.0,Some(&h),None,0,0,0).map_err(|_|Error::Network)?;
            live()?;WinHttpReceiveResponse(req.0,std::ptr::null_mut()).map_err(|_|Error::Network)?;
            let(mut status,mut n)=(0u32,4);
            WinHttpQueryHeaders(req.0,WINHTTP_QUERY_STATUS_CODE|WINHTTP_QUERY_FLAG_NUMBER,PCWSTR::null(),Some((&mut status as *mut u32).cast()),&mut n,std::ptr::null_mut()).map_err(|_|Error::Network)?;
            match status{
                301|302|303|307|308 if cdn && hop<3 => {
                    let location=header(req.0,WINHTTP_QUERY_LOCATION)?;
                    let (h,p)=redirect(&location)?;host=h.into();path=p.into();continue;
                },
                300..=399=>return Err(Error::Redirect),403|429=>return Err(Error::Limited),404=>return Err(Error::Unavailable),
                200=>{},_=>return Err(Error::Network)
            }
            let mut used=0u64;let mut buf=[0;64*1024];
            loop{
                live()?;let mut got=0u32;
                WinHttpReadData(req.0,buf.as_mut_ptr().cast(),buf.len() as u32,&mut got).map_err(|_|Error::Network)?;
                live()?;if got==0{break;}
                used=used.checked_add(got as u64).ok_or(Error::Size)?;
                if used>cap{return Err(Error::Size);}
                sink(buf.get(..got as usize).ok_or(Error::Network)?)?;
            }
            if exact.is_some_and(|n|n!=used){return Err(Error::Size);}return Ok(());
        }
    }
    Err(Error::Redirect)
}
