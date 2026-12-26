//! Small, closed graph of release-verified local translation routes.
//! The base table stays byte-for-byte compatible with v4 installed packs.
pub(super) const LANGS:[&str;9]=["ru","en","ja","uk","pl","de","zh","es","fr"];
const EN:u8=1;
pub(super) const RUNTIME_BYTES:u64=51_161_714;
pub(super) const RUNTIME_MARKER:&[u8]=b"wavebar-argos-win-x64-v2\n";
pub(super) const QUALITY_MARKER:&[u8]=b"wavebar-local-quality-models-v1\n";
const BASE:&str=include_str!("provision/model_catalog.tsv");
const QUALITY:&str=include_str!("provision/quality_catalog.tsv");
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub(super) struct Leg{from:u8,to:u8,quality:bool}
impl Leg{
    pub(super) fn from(self)->&'static str{LANGS[self.from as usize]}
    pub(super) fn to(self)->&'static str{LANGS[self.to as usize]}
    pub(super) fn code(self)->String{format!("{}-{}",self.from(),self.to())}
    pub(super) fn stage(self)->String{if self.quality{format!("q-{}",self.code())}else{self.code()}}
    pub(super) fn quality(self)->bool{self.quality}
    pub(super) fn model(self)->Option<Model>{catalog_entry(if self.quality{QUALITY}else{BASE},self)}
}
#[derive(Clone,Copy)]pub(super) struct Model{pub(super) bytes:u64,pub(super) digest:&'static str}
fn catalog_entry(table:&'static str,leg:Leg)->Option<Model>{
    let mut found=None;
    for line in table.lines().filter(|s|!s.trim().is_empty()&&!s.starts_with('#')){
        let mut f=line.split('\t');
        if f.next()!=Some(leg.from())||f.next()!=Some(leg.to()){continue;}
        let size=f.next()?.parse::<u64>().ok()?;let digest=f.next()?;
        if found.is_some()||!(1..=600_000_000).contains(&size)||digest.len()!=64||
            !digest.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return None;}
        found=Some(Model{bytes:size,digest});
    }found
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub(super) struct Route{from:u8,to:u8,first:Leg,second:Option<Leg>}
impl Route{
    fn choices(pair:(&str,&str),base:&'static str,quality:&'static str)->Vec<Self>{
        let Some(a)=LANGS.iter().position(|&s|s==pair.0).map(|i|i as u8)else{return vec![];};
        let Some(b)=LANGS.iter().position(|&s|s==pair.1).map(|i|i as u8)else{return vec![];};
        if a==b{return vec![];}
        let edges=|f,t|{
            [true,false].into_iter().map(|q|Leg{from:f,to:t,quality:q}).filter(|&e|
                catalog_entry(if e.quality{quality}else{base},e).is_some()).collect::<Vec<_>>()
        };
        let mut out=Vec::new();
        // Direct has precedence only when actually in a release-pinned table.
        for first in edges(a,b){out.push(Self{from:a,to:b,first,second:None});}
        if a!=EN&&b!=EN{
            for first in edges(a,EN){for second in edges(EN,b){out.push(Self{from:a,to:b,first,second:Some(second)});}}
        }out
    }
    pub(super) fn options(pair:(&str,&str))->Vec<Self>{Self::choices(pair,BASE,QUALITY)}
    pub(super) fn parse(pair:(&str,&str))->Option<Self>{Self::options(pair).into_iter().next()}
    pub(super) fn pair(self)->(&'static str,&'static str){(LANGS[self.from as usize],LANGS[self.to as usize])}
    pub(super) fn legs(self)->impl Iterator<Item=Leg>{std::iter::once(self.first).chain(self.second)}
    pub(super) fn mode(self)->&'static str{match (self.first.quality,self.second.map(|e|e.quality)){
        (false,None)=>"b",(true,None)=>"p",(true,Some(true))=>"pp",(true,Some(false))=>"pb",
        (false,Some(true))=>"bp",(false,Some(false))=>"bb"}}
    pub(super) fn specialized(self)->bool{self.legs().any(|e|e.quality)}
    pub(super) fn released(self)->bool{self.legs().all(|e|e.model().is_some())}
    pub(super) fn label(self)->String{let (a,b)=self.pair();if self.second.is_some(){format!("{} → EN → {}",a.to_ascii_uppercase(),b.to_ascii_uppercase())}else{format!("{} → {}",a.to_ascii_uppercase(),b.to_ascii_uppercase())}}
}
/// Return each physical package once, including separate base/preferred models
/// for the same pair. A route count is not a storage/download count.
pub(super) fn full_catalog()->Vec<Route>{
    let mut list=Vec::new();
    for &source in &LANGS{for &target in &LANGS{
        list.extend(Route::options((source,target)).into_iter().filter(|r|r.second.is_none()));
    }}
    let rank=|code:&str|["en","ja","ru","zh","de","fr","es","pl","uk"].iter().position(|v|*v==code).unwrap_or(9);
    list.sort_by_key(|r|{let (a,b)=r.pair();(!r.specialized(),rank(a).max(rank(b)),rank(a),rank(b))});
    list
}
pub(super) fn marker(leg:Leg,model:Model)->String{format!("wavebar-argos-model-v2:{}:{}\n",leg.code(),model.digest)}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn all_nine_languages_have_real_routes_with_exact_endpoints(){
        let mut n=0;
        for a in LANGS{for b in LANGS{
            let choices=Route::options((a,b));
            if a==b{assert!(choices.is_empty());continue;}n+=1;assert!(!choices.is_empty());
            for r in choices{let e=r.legs().collect::<Vec<_>>();assert!(r.released());
                assert_eq!(e.first().unwrap().from(),a);assert_eq!(e.last().unwrap().to(),b);
                if e.len()==2{assert_eq!(e[0].to(),"en");assert_eq!(e[1].from(),"en");}
            }
        }}assert_eq!(n,72);
        for bad in ["","auto","zz","EN","en/fr","--help","zh-Hant"]{assert!(Route::parse((bad,"ru")).is_none());}
    }
    #[test]fn only_release_pinned_direct_precedes_english_and_quality_only_edges_have_independent_fallbacks(){
        const SYNTH:&str="ja\tru\t42\t0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n\
            en\tru\t99\t0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n";
        let a=Route::choices(("ja","ru"),BASE,SYNTH);
        assert_eq!(a.iter().map(|r|r.mode()).collect::<Vec<_>>(),["p","bp","bb"]);
        assert_eq!(a[0].label(),"JA → RU");assert_eq!(a[1].label(),"JA → EN → RU");
        assert_ne!(a[1].legs().last(),a[2].legs().last());
        const BAD:&str="ja\tru\t400\tunsigned\n";
        assert_eq!(Route::choices(("ja","ru"),BASE,BAD).len(),1);
        assert_eq!(Route::choices(("ja","ru"),BASE,BAD)[0].mode(),"bb");
        assert_eq!(Route::choices(("en","ru"),BASE,SYNTH).into_iter().map(|r|r.mode()).collect::<Vec<_>>(),["p","b"]);
    }
}
