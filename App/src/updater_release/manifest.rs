use super::{Error,Result,MAX_ARCHIVE,MAX_MANIFEST,RECEIPT,RECEIPT_SIG};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Debug,Clone)]
pub struct Asset { pub name:String, pub size:u64, pub sha256:String }
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct FileEntry { pub path:String, pub size:u64, pub sha256:String }
#[derive(Debug,Clone)]
pub struct Manifest { pub version:String, pub asset:Asset, pub entry:String, pub files:Vec<FileEntry> }
#[derive(Debug,Clone)]
pub struct Installed { pub version:String, pub entry:String, pub files:Vec<FileEntry> }

pub(super) fn version(s:&str)->Result<[u32;3]> {
    let v=s.strip_prefix(['v','V']).unwrap_or(s);
    let mut n=[0;3]; let mut count=0;
    for part in v.split('.') {
        if count==3 || part.is_empty() || part.len()>5 || !part.bytes().all(|b|b.is_ascii_digit()) ||
            (part.len()>1 && part.starts_with('0')) {return Err(Error::Version);}
        n[count]=part.parse().map_err(|_|Error::Version)?; count+=1;
    }
    if count<2 {return Err(Error::Version);} Ok(n)
}
pub(super) fn compact([a,b,c]:[u32;3])->String {if c==0 {format!("{a}.{b}")} else {format!("{a}.{b}.{c}")}}
pub(super) fn upgrade(next:&str,old:&str)->Result<[u32;3]> {let v=version(next)?; if v<=version(old)? {Err(Error::Version)}else{Ok(v)}}
fn canonical(s:&str)->Result<[u32;3]> {
    let v=version(s)?; let [a,b,c]=v;
    if s!=format!("{a}.{b}.{c}"){return Err(Error::Version);} Ok(v)
}
pub(super) fn digest(s:&str)->Result<[u8;32]> {
    fn hex(c:u8)->Result<u8>{match c {b'0'..=b'9'=>Ok(c-b'0'),b'a'..=b'f'=>Ok(c-b'a'+10),_=>Err(Error::Invalid)}}
    if s.len()!=64{return Err(Error::Invalid);}
    let mut out=[0;32]; for (o,p) in out.iter_mut().zip(s.as_bytes().chunks_exact(2)){*o=hex(p[0])?*16+hex(p[1])?;} Ok(out)
}

// Small strict subset of RFC 8259 for *signed release receipts only*. Every
// allowed string is an ASCII path, digest, version, or fixed schema literal;
// no signed field needs JSON escapes. Reject escapes, duplicate member names,
// floats, negative/quoted sizes, BOM, trailing garbage and unknown fields.
// The GitHub API uses the separate bounded decoder for arbitrary Unicode.
enum Val<'a> { Obj(BTreeMap<&'a str,Val<'a>>), Arr(Vec<Val<'a>>), Text(&'a str), UInt(u64) }
type Obj<'a>=BTreeMap<&'a str,Val<'a>>;
impl<'a> Val<'a> {
    fn obj(self)->Result<Obj<'a>> {if let Self::Obj(x)=self{Ok(x)}else{Err(Error::Invalid)}}
    fn array(self)->Result<Vec<Self>> {if let Self::Arr(x)=self{Ok(x)}else{Err(Error::Invalid)}}
    fn text(self)->Result<&'a str>{if let Self::Text(x)=self {Ok(x)}else{Err(Error::Invalid)}}
    fn uint(self)->Result<u64>{if let Self::UInt(x)=self{Ok(x)}else{Err(Error::Invalid)}}
}
struct Parser<'a>{s:&'a [u8], i:usize}
impl<'a> Parser<'a>{
    fn ws(&mut self){while self.s.get(self.i).is_some_and(|b|matches!(b,b' '|b'\t'|b'\r'|b'\n')){self.i+=1;}}
    fn peek(&mut self)->Option<u8>{self.ws();self.s.get(self.i).copied()}
    fn eat(&mut self,b:u8)->bool{if self.peek()==Some(b){self.i+=1;true}else{false}}
    fn text(&mut self)->Result<&'a str>{
        if !self.eat(b'"'){return Err(Error::Invalid);} let start=self.i;
        while let Some(&v)=self.s.get(self.i) {
            if v==b'"' {let out=std::str::from_utf8(&self.s[start..self.i]).map_err(|_|Error::Invalid)?;self.i+=1;return Ok(out);}
            if self.i-start>=256 || v==b'\\' || !(0x20..0x7f).contains(&v){return Err(Error::Invalid);} self.i+=1;
        } Err(Error::Invalid)
    }
    fn value(&mut self,d:u8)->Result<Val<'a>> {
        if d>4{return Err(Error::Invalid);}
        match self.peek().ok_or(Error::Invalid)? {
            b'"'=>Ok(Val::Text(self.text()?)),
            b'0'..=b'9'=>{let start=self.i; while self.s.get(self.i).is_some_and(|v|v.is_ascii_digit()){self.i+=1;}
                if self.i-start>20 || (self.i-start>1 && self.s[start]==b'0'){return Err(Error::Invalid);}
                let n=std::str::from_utf8(&self.s[start..self.i]).map_err(|_|Error::Invalid)?.parse().map_err(|_|Error::Invalid)?;
                Ok(Val::UInt(n))},
            b'{'=>{self.i+=1;let mut m=BTreeMap::new();if self.eat(b'}'){return Ok(Val::Obj(m));}
                loop{let k=self.text()?;if m.len()>=8 || !self.eat(b':') || m.insert(k,self.value(d+1)?).is_some(){return Err(Error::Invalid);}
                    if self.eat(b'}'){break;} if !self.eat(b','){return Err(Error::Invalid);}}
                Ok(Val::Obj(m))},
            b'['=>{self.i+=1;let mut a=Vec::new();if self.eat(b']'){return Ok(Val::Arr(a));}
                loop{if a.len()>=4096{return Err(Error::Size);}a.push(self.value(d+1)?);if self.eat(b']'){break;}if !self.eat(b','){return Err(Error::Invalid);}} Ok(Val::Arr(a))},
            _=>Err(Error::Invalid)
        }
    }
}
fn object(b:&[u8])->Result<Obj<'_>>{if b.len()>MAX_MANIFEST{return Err(Error::Size);}let mut p=Parser{s:b,i:0};let m=p.value(0)?.obj()?;if p.peek().is_some(){return Err(Error::Invalid);}Ok(m)}
fn get<'a>(m:&mut Obj<'a>,k:&str)->Result<Val<'a>>{m.remove(k).ok_or(Error::Invalid)}
fn closed(m:Obj<'_>)->Result<()> {if m.is_empty(){Ok(())}else{Err(Error::Invalid)}}

fn safe_path(s:&str,outer:bool)->bool {
    if s.is_empty() || s.len()>220 {return false;}
    if !matches!(s,"WaveBar.exe"|"Update.exe"|"Uninstall.exe"|"README.md") &&
        !(outer && matches!(s,RECEIPT|RECEIPT_SIG)) &&
        !["Docs/","Resources/","Source/"].iter().any(|prefix|s.starts_with(prefix)) {return false;}
    s.split('/').all(|seg|{
        if seg.is_empty() || seg.len()>100 || seg.starts_with(['.',' ']) || seg.ends_with(['.',' ']) ||
            !seg.bytes().all(|b|b.is_ascii_alphanumeric() || b"._- ".contains(&b)) {return false;}
        let stem=seg.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
        !(matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL") ||
          ((stem.starts_with("COM")||stem.starts_with("LPT"))&&stem.len()==4&&stem.as_bytes()[3].is_ascii_digit()))
    })
}
fn common<'a>(m:&mut Obj<'a>,outer:bool)->Result<Installed>{
    if get(m,"schema")?.uint()?!=1 || get(m,"product")?.text()?!="WaveBar" || get(m,"entry")?.text()?!="WaveBar.exe"{return Err(Error::Invalid);}
    let v=get(m,"version")?.text()?; canonical(v)?;
    let mut files=Vec::new();let mut names=BTreeSet::new();let mut dirs=BTreeMap::new();let mut sum=0u64;
    for val in get(m,"files")?.array()? {
        let mut f=val.obj()?; let path=get(&mut f,"path")?.text()?;let size=get(&mut f,"size")?.uint()?;
        let sha=get(&mut f,"sha256")?.text()?;digest(sha)?;closed(f)?;
        if !safe_path(path,outer){return Err(Error::Invalid);}
        let fold=path.to_ascii_lowercase();
        if dirs.contains_key(&fold)||!names.insert(fold){return Err(Error::Invalid);}
        for (i,_) in path.match_indices('/') {
            let dir=&path[..i]; let folded=dir.to_ascii_lowercase();
            if names.contains(&folded)||dirs.insert(folded,dir).is_some_and(|prior|prior!=dir){return Err(Error::Invalid);}
        }
        sum=sum.checked_add(size).ok_or(Error::Size)?;
        if size>MAX_ARCHIVE || sum>1<<30 {return Err(Error::Size);}
        files.push(FileEntry{path:path.into(),size,sha256:sha.into()});
    }
    for required in ["WaveBar.exe","Update.exe"] {
        if !files.iter().any(|f|f.path==required && f.size>0){return Err(Error::Invalid);}
    }
    if outer && (!files.iter().any(|f|f.path==RECEIPT && f.size>0 && f.size<=MAX_MANIFEST as u64) ||
        !files.iter().any(|f|f.path==RECEIPT_SIG && f.size==64)){return Err(Error::Invalid);}
    Ok(Installed{version:v.into(),entry:"WaveBar.exe".into(),files})
}
pub(super) fn external(b:&[u8],tag:&str,current:&str)->Result<Manifest>{
    let next=upgrade(tag,current)?;let mut m=object(b)?;let info=common(&mut m,true)?;
    if canonical(&info.version)?!=next{return Err(Error::Version);}
    let mut a=get(&mut m,"asset")?.obj()?; closed(m)?;
    let name=get(&mut a,"name")?.text()?;let size=get(&mut a,"size")?.uint()?;let sha=get(&mut a,"sha256")?.text()?;
    closed(a)?;digest(sha)?;
    if name!=format!("WaveBar-{}-Portable.zip",compact(next)){return Err(Error::Invalid);}
    if size==0 || size>MAX_ARCHIVE{return Err(Error::Size);}
    Ok(Manifest{version:info.version,entry:info.entry,files:info.files,asset:Asset{name:name.into(),size,sha256:sha.into()}})
}
pub(super) fn installed(b:&[u8])->Result<Installed>{let mut m=object(b)?;let i=common(&mut m,false)?;closed(m)?;Ok(i)}
