//! Bounded parser for GitHub discovery responses. In contrast to signed receipts,
//! GitHub may add unknown keys and text may contain Unicode/escapes. Never
//! activate WinRT JSON from the network worker (even malformed responses).
use super::{Error,Result};
use std::collections::BTreeMap;

pub(super) enum V { Obj(BTreeMap<String,V>), Arr(Vec<V>), Text(String), Num(String), Bool(bool), Null }
impl V{
    pub fn field(&self,k:&str)->Result<&V>{if let V::Obj(m)=self {m.get(k).ok_or(Error::Invalid)}else{Err(Error::Invalid)}}
    pub fn text(&self)->Result<&str>{if let V::Text(s)=self{Ok(s)}else{Err(Error::Invalid)}}
    pub fn boolean(&self)->Result<bool>{if let V::Bool(b)=self{Ok(*b)}else{Err(Error::Invalid)}}
    pub fn uint(&self)->Result<u64>{if let V::Num(n)=self {if n.bytes().all(|c|c.is_ascii_digit()){return n.parse().map_err(|_|Error::Size);}}Err(Error::Invalid)}
    pub fn array(&self)->Result<&[V]>{if let V::Arr(a)=self{Ok(a)}else{Err(Error::Invalid)}}
}
struct R<'a>{s:&'a [u8],i:usize,n:usize}
impl R<'_>{
    fn at(&self)->Option<u8>{self.s.get(self.i).copied()}
    fn ws(&mut self){while matches!(self.at(),Some(b' '|b'\t'|b'\r'|b'\n')){self.i+=1;}}
    fn eat(&mut self,b:u8)->bool{if self.at()==Some(b){self.i+=1;true}else{false}}
    fn lit(&mut self,s:&[u8])->Result<()>{if !self.s[self.i..].starts_with(s){return Err(Error::Invalid);}self.i+=s.len();Ok(())}
    fn u16(&mut self)->Result<u16>{
        let s=self.s.get(self.i..self.i+4).ok_or(Error::Invalid)?;
        if !s.iter().all(u8::is_ascii_hexdigit){return Err(Error::Invalid);}
        self.i+=4;u16::from_str_radix(std::str::from_utf8(s).map_err(|_|Error::Invalid)?,16).map_err(|_|Error::Invalid)
    }
    fn text(&mut self)->Result<String>{
        if !self.eat(b'"'){return Err(Error::Invalid);}
        let mut out=String::new();
        loop {
            let from=self.i;
            while self.at().is_some_and(|c|c>=32 && c!=b'"' && c!=b'\\'){self.i+=1;}
            out.push_str(std::str::from_utf8(&self.s[from..self.i]).map_err(|_|Error::Invalid)?);
            if self.eat(b'"'){return Ok(out);}
            if !self.eat(b'\\'){return Err(Error::Invalid);}
            let esc=self.at().ok_or(Error::Invalid)?;self.i+=1;
            out.push(match esc {
                b'"'=>'"',b'\\'=>'\\',b'/'=>'/',b'b'=>'\x08',b'f'=>'\x0c',b'n'=>'\n',b'r'=>'\r',b't'=>'\t',
                b'u'=>{let h=self.u16()?;let u=if (0xd800..=0xdbff).contains(&h){
                    self.lit(b"\\u")?;let l=self.u16()?;if !(0xdc00..=0xdfff).contains(&l){return Err(Error::Invalid);}
                    0x10000+((h as u32-0xd800)<<10)+(l as u32-0xdc00)
                }else{u32::from(h)};char::from_u32(u).ok_or(Error::Invalid)?},
                _=>return Err(Error::Invalid)
            });
        }
    }
    fn digits(&mut self)->Result<()> {let start=self.i;while self.at().is_some_and(|c|c.is_ascii_digit()){self.i+=1;}
        if self.i==start{Err(Error::Invalid)}else{Ok(())}}
    fn number(&mut self)->Result<String>{let s=self.i;self.eat(b'-');if !self.eat(b'0'){self.digits()?;}if self.eat(b'.'){self.digits()?;}
        if self.eat(b'e')||self.eat(b'E'){if !self.eat(b'+'){self.eat(b'-');}self.digits()?;}
        Ok(std::str::from_utf8(&self.s[s..self.i]).map_err(|_|Error::Invalid)?.into())}
    fn v(&mut self,d:u8)->Result<V>{
        if d>32||self.n>=65536{return Err(Error::Size);}self.n+=1;self.ws();
        match self.at().ok_or(Error::Invalid)?{
            b'n'=>{self.lit(b"null")?;Ok(V::Null)},b't'=>{self.lit(b"true")?;Ok(V::Bool(true))},b'f'=>{self.lit(b"false")?;Ok(V::Bool(false))},
            b'"'=>Ok(V::Text(self.text()?)),b'-'|b'0'..=b'9'=>Ok(V::Num(self.number()?)),
            b'['=>{self.i+=1;self.ws();let mut a=Vec::new();if self.eat(b']'){return Ok(V::Arr(a));}
                loop{a.push(self.v(d+1)?);self.ws();if self.eat(b']'){break;}if !self.eat(b','){return Err(Error::Invalid);}}Ok(V::Arr(a))},
            b'{'=>{self.i+=1;self.ws();let mut m=BTreeMap::new();if self.eat(b'}'){return Ok(V::Obj(m));}
                loop {self.ws();let k=self.text()?;if k.len()>256{return Err(Error::Size);}self.ws();if !self.eat(b':'){return Err(Error::Invalid);}
                    if m.insert(k,self.v(d+1)?).is_some(){return Err(Error::Invalid);}self.ws();if self.eat(b'}'){break;}if !self.eat(b','){return Err(Error::Invalid);}}
                Ok(V::Obj(m))},
            _=>Err(Error::Invalid)
        }
    }
}
pub(super) fn parse(b:&[u8])->Result<V>{if b.len()>1<<20{return Err(Error::Size);}
    let mut r=R{s:b,i:0,n:0};let v=r.v(0)?;r.ws();if r.i!=b.len(){return Err(Error::Invalid);}Ok(v)}
