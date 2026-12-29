//! Windows CNG owns key import, SHA-256 and signature verification (no custom cryptography).
use std::{ffi::c_void,ptr::{null,null_mut}};
use super::{Error,Result};
type H=*mut c_void;
#[link(name="bcrypt")]
extern "system" {
    fn BCryptOpenAlgorithmProvider(out:*mut H,id:*const u16,impl_name:*const u16,flags:u32)->i32;
    fn BCryptCloseAlgorithmProvider(alg:H,flags:u32)->i32;
    fn BCryptCreateHash(alg:H,out:*mut H,obj:*mut u8,obj_len:u32,secret:*mut u8,secret_len:u32,flags:u32)->i32;
    fn BCryptHashData(hash:H,bytes:*const u8,len:u32,flags:u32)->i32;
    fn BCryptFinishHash(hash:H,out:*mut u8,len:u32,flags:u32)->i32;
    fn BCryptDestroyHash(hash:H)->i32;
    fn BCryptImportKeyPair(alg:H,import_key:H,ty:*const u16,out:*mut H,blob:*const u8,len:u32,flags:u32)->i32;
    fn BCryptVerifySignature(key:H,padding:*const c_void,digest:*const u8,dlen:u32,sig:*const u8,slen:u32,flags:u32)->i32;
    fn BCryptDestroyKey(key:H)->i32;
}
struct Alg(H);
impl Alg {
    fn open(label:&str)->Result<Self>{let mut a=null_mut();let name:Vec<u16>=label.encode_utf16().chain([0]).collect();
        if unsafe{BCryptOpenAlgorithmProvider(&mut a,name.as_ptr(),null(),0)}<0{return Err(Error::Crypto);}Ok(Self(a))}
}
impl Drop for Alg {fn drop(&mut self){unsafe{BCryptCloseAlgorithmProvider(self.0,0);}}}
struct Key(H);
impl Drop for Key {fn drop(&mut self){unsafe{BCryptDestroyKey(self.0);}}}
pub(super) struct Sha256 { h:H,_alg:Alg }
impl Sha256 {
    pub fn new()->Result<Self>{let a=Alg::open("SHA256")?;let mut h=null_mut();
        if unsafe{BCryptCreateHash(a.0,&mut h,null_mut(),0,null_mut(),0,0)}<0{return Err(Error::Crypto);}
        Ok(Self{h,_alg:a})}
    pub fn update(&mut self,b:&[u8])->Result<()> {
        let n=b.len().try_into().map_err(|_|Error::Size)?;
        if unsafe{BCryptHashData(self.h,b.as_ptr(),n,0)}<0 {Err(Error::Crypto)} else {Ok(())}
    }
    pub fn finish(self)->Result<[u8;32]>{let mut result=[0;32];
        if unsafe{BCryptFinishHash(self.h,result.as_mut_ptr(),32,0)}<0 {Err(Error::Crypto)} else {Ok(result)}}
}
impl Drop for Sha256 {fn drop(&mut self){unsafe{BCryptDestroyHash(self.h);}}}
pub(super) fn verify(xy:&[u8;64],body:&[u8],signature:&[u8])->Result<()> {
    if signature.len()!=64{return Err(Error::Signature);}
    let mut sha=Sha256::new()?;sha.update(body)?;let digest=sha.finish()?;
    let a=Alg::open("ECDSA_P256")?;
    let mut blob=[0u8;72];
    blob[..4].copy_from_slice(b"ECS1"); // BCRYPT_ECDSA_PUBLIC_P256_MAGIC, little endian
    blob[4..8].copy_from_slice(&32u32.to_le_bytes());blob[8..].copy_from_slice(xy);
    let kind:Vec<u16>="ECCPUBLICBLOB".encode_utf16().chain([0]).collect();
    let mut k=null_mut();
    if unsafe{BCryptImportKeyPair(a.0,null_mut(),kind.as_ptr(),&mut k,blob.as_ptr(),72,0)}<0 {return Err(Error::Crypto);}
    let k=Key(k);
    if unsafe{BCryptVerifySignature(k.0,null(),digest.as_ptr(),32,signature.as_ptr(),64,0)}<0 {Err(Error::Signature)}else{Ok(())}
}

pub(super) fn nonce()->Result<String>{
    #[link(name="bcrypt")]
    extern "system"{fn BCryptGenRandom(alg:H,buf:*mut u8,len:u32,flags:u32)->i32;}
    let mut data=[0u8;16]; if unsafe{BCryptGenRandom(null_mut(),data.as_mut_ptr(),16,2)}<0{return Err(Error::Crypto);}
    Ok(data.iter().map(|b|format!("{b:02x}")).collect())
}
