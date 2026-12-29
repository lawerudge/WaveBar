//! Trusted, opt-in portable release downloads. No process/shell execution.
//! Use prepare/download on a worker; automatic startup checks remain metadata-only.
mod crypto;
mod manifest;
mod transport;
mod github_json;
#[cfg(test)] mod tests;

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
pub use manifest::{Asset, FileEntry, Installed, Manifest};

pub const JSON: &str = "WaveBar-Update.json";
pub const SIG: &str = "WaveBar-Update.sig";
pub const RECEIPT: &str = "WaveBar-Installed.json";
pub const RECEIPT_SIG: &str = "WaveBar-Installed.sig";
pub(crate) const MAX_ARCHIVE: u64 = 512 << 20;
pub(crate) const MAX_MANIFEST: usize = 1 << 20;
// Set ONLY by a reviewed source change before an official release. No runtime
// env/config, network-supplied key, fixture fallback, or unsigned dev mode.
const TRUSTED_PUBLIC_XY: Option<[u8; 64]> = Some(*include_bytes!("public64.bin"));
// A broken packaging step must never elevate the public QA-only test identity
// to the update trust anchor. Missing/wrong-length public files fail the build.
const _: () = if let Some(key) = TRUSTED_PUBLIC_XY {
    let fixture: [u8; 64] = [0x8e,0x13,0xee,0x63,0x1f,0x01,0x5b,0x52,0x24,0xad,0x9d,0xc5,0x9a,0x51,0xbe,0x1c,0xbf,0xbc,0x61,0xd7,0xdf,0xcd,0xaa,0x10,0x50,0xcb,0x07,0x12,0xe2,0x71,0x98,0x3f,0x9c,0x7b,0x69,0x2b,0x85,0xa6,0xe9,0x5e,0xf8,0xba,0x1c,0x06,0x42,0x65,0x6f,0xa1,0x4a,0xe4,0x5d,0x47,0x92,0xb1,0xc7,0xd2,0x43,0x9b,0x53,0x5a,0xd3,0x0d,0x79,0x66];
    let mut i=0; let mut different=false;
    while i<64 { if key[i]!=fixture[i] {different=true;} i+=1; }
    assert!(different, "QA identity cannot be used for production updates");
};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Error { Unconfigured, Cancelled, Invalid, Signature, Digest, Version, Network, Unavailable, Limited, Redirect, Size, Io, Stage, Crypto }
pub type Result<T> = std::result::Result<T, Error>;

pub fn verify_manifest(bytes: &[u8], sig: &[u8], expected_tag: &str, current: &str) -> Result<Manifest> {
    let key=TRUSTED_PUBLIC_XY.as_ref().ok_or(Error::Unconfigured)?;
    verified(bytes,sig,key,|b|manifest::external(b,expected_tag,current))
}
pub fn verify_installed(bytes: &[u8],sig: &[u8])->Result<Installed> {
    let key=TRUSTED_PUBLIC_XY.as_ref().ok_or(Error::Unconfigured)?;
    verified(bytes,sig,key,manifest::installed)
}
fn verified<T>(bytes:&[u8],sig:&[u8],key:&[u8;64],decode:impl FnOnce(&[u8])->Result<T>)->Result<T> {
    if bytes.is_empty() || bytes.len()>MAX_MANIFEST || sig.len()!=64 {return Err(Error::Size);}
    crypto::verify(key,bytes,sig)?;
    decode(bytes)
}

pub struct Prepared {
    metadata: transport::Release,
    signed: Manifest,
    bytes: Vec<u8>,
    sig: Vec<u8>,
}
#[derive(Debug)]
pub struct Bundle { pub manifest:PathBuf, pub signature:PathBuf, pub archive:PathBuf, cleanup:Stage }

fn check(cancel:&AtomicBool)->Result<()> {
    if cancel.load(Ordering::Acquire) {Err(Error::Cancelled)} else {Ok(())}
}
/// Invoked on user opening the update details, not as the automatic startup check.
/// A stale dialog cannot silently update to a different tag.
pub fn prepare(expected_tag:&str,current:&str,cancel:&AtomicBool)->Result<Prepared> {
    check(cancel)?;
    let key=TRUSTED_PUBLIC_XY.as_ref().ok_or(Error::Unconfigured)?;
    manifest::upgrade(expected_tag,current)?;
    let metadata=transport::latest(expected_tag,cancel)?;
    let bytes=transport::small(&metadata.tag,JSON,metadata.json_size,cancel)?;
    let sig=transport::small(&metadata.tag,SIG,64,cancel)?;
    let signed=verified(&bytes,&sig,key,|b|manifest::external(b,expected_tag,current))?;
    if signed.asset.size!=metadata.archive_size || signed.asset.name!=metadata.archive_name {return Err(Error::Invalid);}
    Ok(Prepared{metadata,signed,bytes,sig})
}

impl Prepared {
    pub fn version(&self)->&str {&self.signed.version}
    pub fn archive_size(&self)->u64 {self.signed.asset.size}
    pub fn release_notes(&self)->&str {&self.metadata.notes}
    /// Creates a new folder under the caller's trusted staging parent. The caller
    /// provides an unpredictable fresh transaction ID; never resume a partial.
    /// On success the helper must reopen/reverify these files before committing.
    pub fn download(&self,stage:&Path,cancel:&AtomicBool, progress:impl FnMut(u64,u64))->Result<Bundle> {
        self.download_with(stage,cancel,progress,|sink|transport::asset(&self.metadata.tag,&self.signed.asset.name,self.signed.asset.size,cancel,sink))
    }
    fn download_with(&self,stage:&Path,cancel:&AtomicBool,mut progress:impl FnMut(u64,u64),
        transfer:impl FnOnce(&mut dyn FnMut(&[u8])->Result<()>)->Result<()>)->Result<Bundle> {
        check(cancel)?;
        let mut stage=Stage::create(stage)?;
        let spec=&self.signed.asset;
        let mut archive=stage.file(&spec.name)?;
        let mut hash=crypto::Sha256::new()?;
        let mut current=0u64;
        progress(0,spec.size);
        check(cancel)?;
        transfer(&mut |chunk|{
            check(cancel)?;
            current=current.checked_add(chunk.len() as u64).ok_or(Error::Size)?;
            if current>spec.size {return Err(Error::Size);}
            hash.update(chunk)?;
            archive.write_all(chunk).map_err(|_|Error::Io)?;
            progress(current,spec.size);
            Ok(())
        })?;
        check(cancel)?;
        if current!=spec.size {return Err(Error::Size);}
        if hash.finish()?!=manifest::digest(&spec.sha256)? {return Err(Error::Digest);}
        archive.sync_all().map_err(|_|Error::Io)?;
        drop(archive);
        for (name,data) in [(JSON,self.bytes.as_slice()),(SIG,self.sig.as_slice())] {
            check(cancel)?;
            let mut f=stage.file(name)?;
            f.write_all(data).and_then(|_|f.sync_all()).map_err(|_|Error::Io)?;
        }
        check(cancel)?;
        stage.keep=true;
        let bundle=Bundle{archive:stage.path.join(&spec.name),manifest:stage.path.join(JSON),signature:stage.path.join(SIG),cleanup:stage};
        Ok(bundle)
    }
}
#[derive(Debug)]
struct Stage { path:PathBuf, created:Vec<PathBuf>, keep:bool }
impl Stage {
    fn create(path:&Path)->Result<Self> {
        use std::os::windows::fs::MetadataExt;
        // Only local absolute drive paths, only a dedicated hidden staging
        // directory and nonce. Reject ADS, reparse ancestors, aliases, UNC or
        // verbatim namespaces. Never follow a caller-supplied link into storage.
        let mut components=path.components();
        if !matches!(components.next(),Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_))) ||
            !matches!(components.next(),Some(Component::RootDir)) ||
            !components.all(|c| matches!(c,Component::Normal(s) if s.to_str().is_some_and(|s| !s.contains(':') && !s.ends_with([' ','.'])))) {return Err(Error::Stage);}
        let parent=path.parent().ok_or(Error::Stage)?;
        if parent.file_name().and_then(|s|s.to_str())!=Some(".wavebar-update") ||
            !path.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.len()==32 && s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))) {return Err(Error::Stage);}
        for p in parent.ancestors() {
            let m=std::fs::symlink_metadata(p).map_err(|_|Error::Stage)?;
            if !m.is_dir() || m.file_attributes()&0x400!=0 {return Err(Error::Stage);}
        }
        std::fs::create_dir(path).map_err(|_|Error::Stage)?;
        Ok(Self{path:path.to_owned(),created:Vec::new(),keep:false})
    }
    fn file(&mut self,basename:&str)->Result<File> {
        use std::os::windows::fs::OpenOptionsExt;
        let path=self.path.join(basename);
        let f=OpenOptions::new().create_new(true).write(true).share_mode(0).open(&path).map_err(|_|Error::Io)?;
        self.created.push(path); Ok(f)
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        use std::os::windows::fs::MetadataExt;
        if self.keep || self.path.ancestors().any(|d|std::fs::symlink_metadata(d).map_or(true,|m|!m.is_dir()||m.file_attributes()&0x400!=0)){return;}
        for p in &self.created {let _=std::fs::remove_file(p);}
        let _=std::fs::remove_dir(&self.path); // deliberately NOT remove_dir_all
    }
}

/// Returns an unpredictable unused transaction path. Does not create its leaf.
/// Call only after explicit user consent, with the trusted installed app directory.
pub fn new_stage_path(install:&Path)->Result<PathBuf>{
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::ffi::OsStrExt;
    #[link(name="kernel32")]
    extern "system" {fn GetDriveTypeW(root:*const u16)->u32;}
    let mut c=install.components();
    if !matches!(c.next(),Some(Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_))) ||
        !matches!(c.next(),Some(Component::RootDir)) ||
        !c.all(|v|matches!(v,Component::Normal(s) if s.to_str().is_some_and(|s| !s.contains(':' ) && !s.ends_with([' ','.'])))){return Err(Error::Stage);}
    if install.parent().is_none(){return Err(Error::Stage);}
    let drive=install.ancestors().last().ok_or(Error::Stage)?;
    let wide:Vec<_>=drive.as_os_str().encode_wide().chain([0]).collect();
    if !matches!(unsafe{GetDriveTypeW(wide.as_ptr())},2|3){return Err(Error::Stage);}
    for p in install.ancestors(){let m=std::fs::symlink_metadata(p).map_err(|_|Error::Stage)?;
        if !m.is_dir()||m.file_attributes()&0x400!=0 {return Err(Error::Stage);}}
    let parent=install.join(".wavebar-update");
    match std::fs::create_dir(&parent){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(_)=>return Err(Error::Stage)}
    let m=std::fs::symlink_metadata(&parent).map_err(|_|Error::Stage)?;
    if !m.is_dir()||m.file_attributes()&0x400!=0{return Err(Error::Stage);}
    Ok(parent.join(crypto::nonce()?))
}

/// Reads the already opened, caller-locked regular file; does not reopen paths.
pub fn verify_managed_file(file:&mut File,expected:&FileEntry)->Result<()> {
    use std::io::{Read,Seek,SeekFrom};
    if expected.size>MAX_ARCHIVE {return Err(Error::Size);}
    let meta=file.metadata().map_err(|_|Error::Io)?;
    if !meta.is_file() || meta.len()!=expected.size{return Err(Error::Size);}
    file.seek(SeekFrom::Start(0)).map_err(|_|Error::Io)?;
    let mut sha=crypto::Sha256::new()?;let mut total=0u64;let mut buf=[0;65536];
    loop{let n=file.read(&mut buf).map_err(|_|Error::Io)?;if n==0{break;}
        total=total.checked_add(n as u64).ok_or(Error::Size)?;
        if total>expected.size{return Err(Error::Size);}sha.update(&buf[..n])?;}
    if total!=expected.size{return Err(Error::Size);}
    if sha.finish()?!=manifest::digest(&expected.sha256)?{return Err(Error::Digest);}
    file.seek(SeekFrom::Start(0)).map_err(|_|Error::Io)?;Ok(())
}

impl Bundle {
    /// Call only before handing the staged transaction to the installation helper.
    /// Discards exactly the three files created by download; unknown files survive.
    pub fn discard_unhanded(mut self) {self.cleanup.keep=false;}
}
