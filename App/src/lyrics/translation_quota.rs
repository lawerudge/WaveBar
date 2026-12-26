//! Only an anonymous pool's retry deadline survives restart. There are no
//! track identifiers, lyrics, email, telemetry, registry entries or keys.
use std::{fs,io::{Read,Write},path::Path,sync::{Mutex,atomic::{AtomicU64,Ordering}},time::{Duration,SystemTime,UNIX_EPOCH}};
use std::os::windows::fs::MetadataExt;
const FILE:&str="mymemory-retry.utc";
const MAX:u64=7*86_400;
static WRITE:Mutex<()>=Mutex::new(());static SEQ:AtomicU64=AtomicU64::new(0);
fn now()->u64{SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()}
fn plain(meta:&fs::Metadata)->bool{meta.file_attributes()&0x400==0}
fn deadline(bytes:&[u8],now:u64)->Option<u64>{
    let value=std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
    if !(1..=20).contains(&value.len())||!value.bytes().all(|b|b.is_ascii_digit()){return None;}
    let t=value.parse::<u64>().ok()?;(t>now && t<=now.saturating_add(MAX)).then_some(t)
}
fn read(dir:&Path,now:u64)->Option<u64>{
    let d=fs::symlink_metadata(dir).ok()?; if !d.is_dir()||!plain(&d){return None;}
    let path=dir.join(FILE);let m=fs::symlink_metadata(&path).ok()?;
    if !m.is_file()||!plain(&m)||m.len()>21{return None;}
    let mut b=Vec::new();fs::File::open(path).ok()?.take(22).read_to_end(&mut b).ok()?;deadline(&b,now)
}
fn write(dir:&Path,now:u64,until:u64)->std::io::Result<()> {
    if until<=now||until>now.saturating_add(MAX){return Ok(());}
    let _hold=WRITE.lock().unwrap_or_else(|e|e.into_inner());fs::create_dir_all(dir)?;
    let d=fs::symlink_metadata(dir)?;if !d.is_dir()||!plain(&d){return Ok(());}
    let path=dir.join(FILE);
    if fs::symlink_metadata(&path).ok().is_some_and(|m|!m.is_file()||!plain(&m)||m.len()>21){return Ok(());}
    if read(dir,now).is_some_and(|previous|previous>=until){return Ok(());}
    let tmp=dir.join(format!(".mymemory-retry-{}-{}-{}.tmp",std::process::id(),now,SEQ.fetch_add(1,Ordering::Relaxed)));
    let mut f=fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result=writeln!(f,"{until}").and_then(|_|f.sync_all());drop(f);
    let result=result.and_then(|_|fs::rename(&tmp,&path));if result.is_err(){let _=fs::remove_file(tmp);}result
}
#[cfg(not(test))]
pub(super) fn restore()->Option<Duration>{let n=now();read(&crate::storage::root(),n).map(|t|Duration::from_secs(t-n))}
#[cfg(not(test))]
pub(super) fn persist(delay:Duration){let n=now();let t=n.saturating_add(delay.as_secs().max(1).min(MAX));let _=write(&crate::storage::root(),n,t);}
#[cfg(test)]
pub(super) fn restore()->Option<Duration>{None}
#[cfg(test)]
pub(super) fn persist(_:Duration){}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn retry_time_is_the_only_persisted_value_and_cannot_defeat_other_sources(){
        let t=now();let dir=std::env::temp_dir().join(format!("wavebar-utc-fixture-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        assert_eq!(read(&dir,t),None);write(&dir,t,t+86400).unwrap();write(&dir,t,t+5).unwrap();
        assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(),format!("{}\n",t+86400));assert_eq!(read(&dir,t+3600),Some(t+86400));
        write(&dir,t,t+86450).unwrap();assert_eq!(read(&dir,t+86401),Some(t+86450));assert_eq!(read(&dir,t+86450),None);
        assert!(deadline(b"nope\n",t).is_none());assert!(deadline(format!("{}\n",t+MAX+1).as_bytes(),t).is_none());
        fs::remove_dir_all(&dir).unwrap();
    }
}
