//! Current-user identity and settings; no following registry links and no elevation.
use std::{path::Path,ptr};
pub(crate) fn tag(text:&str)->u64{text.encode_utf16().fold(0xcbf29ce484222325u64,|h,u|{let v=if (65..=90).contains(&u){u+32}else{u};(h^v as u64).wrapping_mul(0x100000001b3)})}
const ROOT:isize=0x80000001u32 as i32 as isize;
const READ:u32=0x20019;const CREATE:u32=4;const SET:u32=2;const OPEN_LINK:u32=8;const VIEW:u32=0x100;
#[link(name="advapi32")] extern "system"{
 fn RegOpenKeyExW(h:isize,n:*const u16,flags:u32,access:u32,out:*mut isize)->i32;
 fn RegCreateKeyExW(h:isize,n:*const u16,r:u32,class:*mut u16,opt:u32,access:u32,sa:*const std::ffi::c_void,out:*mut isize,disp:*mut u32)->i32;
 fn RegQueryValueExW(h:isize,n:*const u16,r:*mut u32,ty:*mut u32,b:*mut u8,len:*mut u32)->i32;
 fn RegSetValueExW(h:isize,n:*const u16,r:u32,ty:u32,b:*const u8,len:u32)->i32;
 fn RegCloseKey(h:isize)->i32;
}
struct Key(isize);impl Drop for Key{fn drop(&mut self){unsafe{RegCloseKey(self.0);}}}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
fn open(path:&str,create:bool)->Option<Key>{
    let segs:Vec<_>=path.split('\\').collect();let mut holder:Option<Key>=None;
    for(i,s)in segs.iter().enumerate(){if s.is_empty()||s.contains(['/', '\0'])||*s=="."||*s==".."{return None;}
      let parent=holder.as_ref().map_or(ROOT,|k|k.0);let want=READ|VIEW|if create{if i+1==segs.len(){SET}else{CREATE}}else{0};let name=wide(s);let mut h=0;
      let mut rc=unsafe{RegOpenKeyExW(parent,name.as_ptr(),OPEN_LINK,want,&mut h)};
      if rc==2 && create{
        let mut disp=0;let mut made=0;let res=unsafe{RegCreateKeyExW(parent,name.as_ptr(),0,ptr::null_mut(),0,READ|VIEW,ptr::null(),&mut made,&mut disp)};
        if res!=0{return None;}drop(Key(made));
        // Even if a concurrent creator won, never use its (possibly resolved) creation handle.
        rc=unsafe{RegOpenKeyExW(parent,name.as_ptr(),OPEN_LINK,want,&mut h)};
      }
      if rc!=0{return None;}let k=Key(h);let(mut ty,mut len)=(0,0);
      if unsafe{RegQueryValueExW(k.0,wide("SymbolicLinkValue").as_ptr(),ptr::null_mut(),&mut ty,ptr::null_mut(),&mut len)}!=2{return None;}
      holder=Some(k);
    }holder
}
fn number_on(k:&Key,n:&str)->Option<u32>{let(mut value,mut len,mut ty)=(0u32,4,0);let rc=unsafe{RegQueryValueExW(k.0,wide(n).as_ptr(),ptr::null_mut(),&mut ty,(&mut value as *mut u32).cast(),&mut len)};(rc==0&&ty==4&&len==4).then_some(value)}
fn existing(k:&Key,n:&str)->Result<Option<String>,()>{let(mut ty,mut len)=(0,0);let name=wide(n);
 let rc=unsafe{RegQueryValueExW(k.0,name.as_ptr(),ptr::null_mut(),&mut ty,ptr::null_mut(),&mut len)};if rc==2{return Ok(None);}
 if rc!=0||ty!=1||len<2||len>66000||len%2!=0{return Err(());}let mut v=vec![0u16;len as usize/2];
 let rc=unsafe{RegQueryValueExW(k.0,name.as_ptr(),ptr::null_mut(),&mut ty,v.as_mut_ptr().cast(),&mut len)};if rc!=0||ty!=1||len<2||len%2!=0||len as usize/2>v.len(){return Err(());}
 v.truncate(len as usize/2);if v.pop()!=Some(0)||v.contains(&0){return Err(());}String::from_utf16(&v).map(Some).map_err(|_|())
}
pub(crate) fn get_setting(n:&str)->Option<u32>{number_on(&open(crate::SKEY,false)?,n)}
fn write(k:&Key,n:&str,ty:u32,bytes:&[u8])->bool{unsafe{RegSetValueExW(k.0,wide(n).as_ptr(),0,ty,bytes.as_ptr(),bytes.len() as u32)==0}}
pub(crate) fn set_setting(n:&str,v:u32)->bool{let Some(k)=open(crate::SKEY,true)else{return false;};write(&k,n,4,&v.to_le_bytes())&&number_on(&k,n)==Some(v)}
pub(crate) fn register(exe:&Path){
 use std::os::windows::fs::MetadataExt;
 if env!("CARGO_PKG_VERSION_MAJOR")!="1"||env!("CARGO_PKG_VERSION_MINOR")!="0"||!exe.file_name().is_some_and(|s|s.eq_ignore_ascii_case("WaveBar-1.0.exe")){return;}
 let Some(dir)=exe.parent()else{return};let Some(t)=dir.to_str()else{return};if !dir.is_absolute()||t.starts_with(r"\\")||t.len()<4{return;}
 let helper=dir.join("Uninstall.exe");let plain=|p:&Path|std::fs::symlink_metadata(p).is_ok_and(|m|m.file_attributes()&0x400==0);
 let receipt=dir.join("Support/ReleaseFiles.txt");if !dir.ancestors().all(plain)||!plain(&dir.join("Support"))||!plain(&helper)||!helper.is_file()||!plain(&receipt)||!receipt.is_file(){return;}
 let Some(k)=open(&format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\WaveBar-1.0-{:016x}",tag(t)),true)else{return;};
 let display=exe.to_string_lossy();let command=format!("\"{}\" --from-windows",helper.display());
 match(existing(&k,"InstallLocation"),existing(&k,"UninstallString"),existing(&k,"DisplayName")){
   (Ok(None),Ok(None),Ok(None))=>{},(Ok(Some(existing)),Ok(Some(cmd)),Ok(title)) if existing.eq_ignore_ascii_case(t)&&cmd.eq_ignore_ascii_case(&command)&&title.as_deref().is_none_or(|x|x=="WaveBar 1.0")=>{},_=>return,
 }
 for(n,s)in[("DisplayVersion","1.0"),("Publisher","WaveBar"),("InstallLocation",t),("DisplayIcon",&display),("UninstallString",&command)]{
    let b:Vec<_>=wide(s).into_iter().flat_map(u16::to_le_bytes).collect();if !write(&k,n,1,&b){return;}
 }
 for n in ["NoModify","NoRepair"]{if !write(&k,n,4,&1u32.to_le_bytes()){return;}}
 let b:Vec<_>=wide("WaveBar 1.0").into_iter().flat_map(u16::to_le_bytes).collect();let _=write(&k,"DisplayName",1,&b);
}
