//! Parent-side Windows handoff. Only call begin after positive user consent.
//! Temporary helper independently verifies the same receipts + ZIP again.
use crate::updater_release::{verify_installed,verify_managed_file};
use std::ffi::c_void;
use std::fs::{File,OpenOptions};
use std::io::{self,Read,Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle,FromRawHandle,OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path,PathBuf};
use std::process::{Child,Command,Stdio};
use std::sync::atomic::{AtomicBool,Ordering};
use std::time::{Duration,Instant};

type R<T>=Result<T,String>; type H=*mut c_void;
#[repr(C)]#[derive(Default)]struct FT{lo:u32,hi:u32}
#[repr(C)]#[derive(Default)]struct Identity{attributes:u32,created:FT,access:FT,write:FT,volume:u32,hi:u32,lo:u32,links:u32,id_hi:u32,id_lo:u32}
#[link(name="kernel32")]
extern "system"{
 fn GetCurrentProcess()->H;
 fn GetProcessTimes(p:H,created:*mut FT,exit:*mut FT,kernel:*mut FT,user:*mut FT)->i32;
 fn GetFileInformationByHandle(f:H,i:*mut Identity)->i32;
 fn CreateEventW(attr:*const c_void,manual:i32,initial:i32,name:*const u16)->H;
 fn OpenEventW(access:u32,inherit:i32,name:*const u16)->H;
 fn SetEvent(h:H)->i32;
 fn GetLastError()->u32;
 fn WaitForSingleObject(h:H,ms:u32)->u32;
}
fn cv<T>(r:io::Result<T>)->R<T>{r.map_err(|e|e.to_string())}
fn fail<T>(s:&str)->R<T>{Err(s.into())}
fn wid(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
fn valid_id(x:&str)->bool{x.len()==32&&x.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn flag(kind:&str,id:&str)->Vec<u16>{wid(&format!(r"Local\WaveBar.Update.{}.{}",kind,id))}
fn event(kind:&str,id:&str)->R<OwnedHandle>{
 let name=flag(kind,id);let(h,err)=unsafe{let h=CreateEventW(std::ptr::null(),1,0,name.as_ptr());(h,GetLastError())};
 if h.is_null(){return Err(io::Error::from_raw_os_error(err as i32).to_string())}
 let ev=unsafe{OwnedHandle::from_raw_handle(h)};if err==183{return fail("update signal name already in use")}Ok(ev)
}
fn signal(h:&OwnedHandle)->R<()>{if unsafe{SetEvent(h.as_raw_handle())}==0{return Err(io::Error::last_os_error().to_string())}Ok(())}
fn created()->R<u64>{let(mut a,mut b,mut c,mut d)=(FT::default(),FT::default(),FT::default(),FT::default());
 if unsafe{GetProcessTimes(GetCurrentProcess(),&mut a,&mut b,&mut c,&mut d)}==0{return Err(io::Error::last_os_error().to_string())}Ok(((a.hi as u64)<<32)|a.lo as u64)}
fn identity(f:&File,dir:bool)->R<()>{
 let mut i=Identity::default();if unsafe{GetFileInformationByHandle(f.as_raw_handle(),&mut i)}==0{return Err(io::Error::last_os_error().to_string())}
 if i.attributes&0x400!=0 || (i.attributes&16!=0)!=dir || (!dir && i.links!=1){return fail("update path is a link or has an unexpected type")} Ok(())
}
fn pin_dirs(p:&Path)->R<Vec<File>>{let mut out=Vec::new();for parent in p.ancestors().collect::<Vec<_>>().into_iter().rev(){let f=cv(OpenOptions::new().access_mode(0x80).share_mode(3).custom_flags(0x02200000).open(parent))?;identity(&f,true)?;out.push(f);}Ok(out)}
fn locked(p:&Path)->R<File>{let f=cv(OpenOptions::new().read(true).share_mode(1).custom_flags(0x00200000).open(p))?;identity(&f,false)?;Ok(f)}
fn bytes(p:&Path,lim:u64)->R<Vec<u8>>{let f=locked(p)?;if cv(f.metadata())?.len()>lim{return fail("receipt exceeds limit")}let mut b=Vec::new();cv(f.take(lim+1).read_to_end(&mut b))?;if b.len() as u64>lim{return fail("receipt exceeds limit")}Ok(b)}
pub struct ReadyHandoff{go:OwnedHandle,cancel:OwnedHandle,child:Child,committed:bool}
impl Drop for ReadyHandoff{fn drop(&mut self){if !self.committed{let _=signal(&self.cancel);}}}
impl ReadyHandoff{
 /// Signal commit only after unsaved changes and all possible exit vetoes were resolved.
 /// After Ok, parent must exit normally; helper still won't touch files while parent lives.
 pub fn commit(mut self)->R<()>{if cv(self.child.try_wait())?.is_some(){return fail("update helper exited before commit")}signal(&self.go)?;self.committed=true;Ok(())}
}
pub fn begin(stage:&Path,cancel:&AtomicBool)->R<ReadyHandoff>{
 if cancel.load(Ordering::Acquire){return fail("cancelled")}
 let exe=cv(std::env::current_exe())?;if exe.file_name().and_then(|s|s.to_str())!=Some("WaveBar.exe"){return fail("only the stable WaveBar executable can update itself")}
 let home=exe.parent().ok_or("missing installation directory")?;
 let id=stage.file_name().and_then(|x|x.to_str()).filter(|x|valid_id(x)).ok_or("invalid stage nonce")?;
 if stage!=home.join(".wavebar-update").join(id){return fail("staging must be inside this exact installation")}
 let _pins=pin_dirs(stage)?;
 // A verified .NET executable must not be launched beside an unknown config/DLL.
 let mut names=Vec::new();for obj in cv(std::fs::read_dir(stage))?{let obj=cv(obj)?;names.push(obj.file_name().into_string().map_err(|_|"invalid package file name")?);}
 if names.len()!=3||!names.iter().any(|a|a=="WaveBar-Update.json")||!names.iter().any(|a|a=="WaveBar-Update.sig")||!names.iter().any(|a|a.strip_prefix("WaveBar-").and_then(|b|b.strip_suffix("-Portable.zip")).is_some_and(|v|!v.is_empty()&&v.bytes().all(|n|n.is_ascii_digit()||n==b'.'))){return fail("staging contains an unexpected file or loader sidecar")}
 let r=verify_installed(&bytes(&home.join("WaveBar-Installed.json"),1048576)?,&bytes(&home.join("WaveBar-Installed.sig"),64)?).map_err(|e|format!("invalid installed receipt: {:?}",e))?;
 let helper=r.files.iter().find(|f|f.path=="Update.exe").ok_or("missing updater in signed receipt")?;
 let own=r.files.iter().find(|x|x.path=="WaveBar.exe").ok_or("missing application in signed receipt")?;
 let mut program=locked(&exe)?;verify_managed_file(&mut program,own).map_err(|e|format!("installed application changed: {:?}",e))?;
 let mut source=locked(&home.join("Update.exe"))?;verify_managed_file(&mut source,helper).map_err(|e|format!("installed helper changed: {:?}",e))?;
 let child_path:PathBuf=stage.join("Update.exe");
 {let mut f=cv(OpenOptions::new().write(true).create_new(true).share_mode(0).custom_flags(0x00200000).open(&child_path))?;identity(&f,false)?;
  cv(io::copy(&mut source,&mut f))?;cv(f.flush())?;cv(f.sync_all())?;}
 let mut actual=locked(&child_path)?;verify_managed_file(&mut actual,helper).map_err(|e|format!("staged helper changed: {:?}",e))?;
 let ready=event("Ready",id)?;let stop=event("Cancel",id)?;let go=event("Commit",id)?;
 if cancel.load(Ordering::Acquire){return fail("cancelled")}
 let child=cv(Command::new(&child_path).arg("--apply").arg(std::process::id().to_string()).arg(created()?.to_string()).current_dir(stage)
     .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x08000000).spawn())?;
 let mut handoff=ReadyHandoff{go,cancel:stop,child,committed:false};let deadline=Instant::now()+Duration::from_secs(300);
 loop{if cancel.load(Ordering::Acquire){return fail("cancelled")}
   if let Some(s)=cv(handoff.child.try_wait())?{return Err(format!("helper did not accept the package: {}",s))}
   match unsafe{WaitForSingleObject(ready.as_raw_handle(),75)}{0=>{if cancel.load(Ordering::Acquire){return fail("cancelled")}return Ok(handoff)},258=>{},_=>return fail("waiting for update helper failed")}
   if Instant::now()>=deadline{return fail("update handoff timed out; the application is still open")}
 }
}
// Called once after normal app startup, never from setup/boot services. Only retires
// a terminal, signed transaction; does not check the network or install any update.
fn prune_finished(after_update:Option<&str>)->R<()>{
 let exe=cv(std::env::current_exe())?;if exe.file_name().and_then(|s|s.to_str())!=Some("WaveBar.exe"){return Ok(())}
 let home=exe.parent().ok_or("missing installation directory")?;let group=home.join(".wavebar-update");
 if !group.is_dir(){return Ok(())} let _dirs=pin_dirs(&group)?;
 if let Some(id)=after_update {if !valid_id(id){return fail("invalid completed transaction id")}}
 else {let needs=cv(std::fs::read_dir(&group))?.take(512).filter_map(Result::ok).any(|e|e.file_name().to_str().is_some_and(valid_id)&&["committed","recovered","aborted"].iter().any(|a|e.path().join(a).is_file()));if !needs{return Ok(())}}
 let receipt=verify_installed(&bytes(&home.join("WaveBar-Installed.json"),1048576)?,&bytes(&home.join("WaveBar-Installed.sig"),64)?).map_err(|e|format!("{:?}",e))?;
 let r=receipt.files.iter().find(|f|f.path=="Update.exe").ok_or("missing signed updater")?;
 for name in ["Update.exe.config","Update.exe.local","Update.exe.manifest"]{if std::fs::symlink_metadata(home.join(name)).is_ok(){return fail("unexpected updater sidecar")}}
 let target=home.join("Update.exe");let mut hold=locked(&target)?;verify_managed_file(&mut hold,r).map_err(|e|format!("{:?}",e))?;
 let mut worker=Command::new(&target);
 if let Some(id)=after_update {worker.arg("--prune-after-update").arg(id);}else{worker.arg("--prune");}
 let _worker=cv(worker.current_dir(home).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x08000000).spawn())?; Ok(())
}
pub fn signal_healthy_from_args()->R<bool>{
 let mut a=std::env::args_os().skip(1);if a.next().as_deref()!=Some(std::ffi::OsStr::new("--update-health")){let _=std::thread::Builder::new().name("wavebar-finished-update-cleanup".into()).spawn(||{let _=prune_finished(None);});return Ok(false)}
 let id=a.next().and_then(|s|s.into_string().ok()).filter(|s|valid_id(s)).ok_or("invalid health token")?;if a.next().is_some(){return fail("unexpected health arguments")}
 let n=flag("Healthy",&id);let h=unsafe{OpenEventW(2,0,n.as_ptr())};if h.is_null(){return fail("no pending update health acknowledgement")}
 let ev=unsafe{OwnedHandle::from_raw_handle(h)};signal(&ev)?;
 // New application, old updater: the existing helper still holds the install lock.
 // Clean in the background only after it commits, never by deleting this directory here.
 let _=std::thread::Builder::new().name("wavebar-committed-update-cleanup".into()).spawn(move||{let _=prune_finished(Some(&id));});
 Ok(true)
}