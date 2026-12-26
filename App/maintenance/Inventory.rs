//! Local, read-only snapshot for translation storage. No model loads, writes, probes or HTTP.
//! Enumerate once off the UI thread, refresh after state changes. Sizes are logical file bytes.
use std::{collections::{HashMap,HashSet},fs,path::Path,os::windows::fs::MetadataExt};
const KNOWN:&str=include_str!("runtime-content.tsv");
const NORMAL:&str=include_str!("../src/lyrics/translate/provision/model_catalog.tsv");
const QUALITY:&str=include_str!("../src/lyrics/translate/provision/quality_catalog.tsv");
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub enum PackState{Absent,Partial,Installed}
#[derive(Clone,Debug)] pub struct Pack{pub from:String,pub to:String,pub quality:bool,pub state:PackState,pub bytes:u64,pub retained:bool}
#[derive(Default,Debug)] pub struct Storage{pub packs:Vec<Pack>,pub runtime_bytes:u64,pub runtime_ready:bool,pub unknown_model_bytes:u64,pub unknown_folders:u32,pub cache_bytes:u64,pub runtime_cache_bytes:u64,pub staged:bool,pub unreadable:bool}
pub fn snapshot()->std::io::Result<Storage>{let exe=std::env::current_exe()?;let dir=exe.parent().ok_or(std::io::ErrorKind::NotFound)?;Ok(inspect(dir))}
/// Real retained bytes & complete packages for a planner choice; shared pivot model counted once.
pub fn plan_coverage(d:&Storage,mode:u32,target:u32)->(usize,usize,u64){
  let legs=super::provision::selection_legs(mode,super::CODES.get(target as usize).copied());
  let all=legs.len();let(mut ready,mut bytes)=(0,0u64);
  for l in legs{if let Some(p)=d.packs.iter().find(|p|p.from==l.from()&&p.to==l.to()&&p.quality==l.quality()){
      ready+=usize::from(p.state==PackState::Installed);bytes=bytes.saturating_add(p.bytes);}}
  (ready,all,bytes)
}
fn pairs()->Vec<(String,String,bool,String)>{
    [NORMAL,QUALITY].iter().enumerate().flat_map(|(q,src)|src.lines().filter(|l|!l.is_empty()&&!l.starts_with('#')).filter_map(move|l|{let f:Vec<_>=l.split('\t').collect();Some((f.first()?.to_string(),f.get(1)?.to_string(),q==1,f.get(3)?.to_string()))})).collect()
}
fn clean(p:&Path)->bool{p.ancestors().all(|d|fs::symlink_metadata(d).is_ok_and(|m|m.file_attributes()&0x400==0))}
pub(crate) fn inspect(root:&Path)->Storage{
    let pairs=pairs(); let mut out=Storage::default();for (from,to,q,_) in &pairs{out.packs.push(Pack{from:from.clone(),to:to.clone(),quality:*q,state:PackState::Absent,bytes:0,retained:false});}
    let mut group=HashMap::<String,usize>::new();for(i,p)in out.packs.iter().enumerate(){group.insert(format!("{}models/{}-{}",if p.quality{"quality-v1/"}else{""},p.from,p.to),i);}
    let mut expected=HashMap::new();for l in KNOWN.lines(){let mut f=l.split('\t');let _hash=f.next();let size=f.next().and_then(|n|n.parse::<u64>().ok());let name=f.next().and_then(|s|s.strip_prefix("translator-v2/"));if let(Some(s),Some(n))=(size,name){expected.insert(n,s);}}
    let mut seen=HashSet::new();let mut bad=vec![false;pairs.len()];let mut unknown=HashSet::new();
    if !clean(root){out.unreadable=true;return out;}
    let cache=root.join("WaveBar-offline-cache-v1");
    if clean(&cache){let mut assets=HashSet::new();
        for src in [NORMAL,QUALITY]{for line in src.lines().filter(|x|!x.starts_with('#')){if let Some(name)=line.split('\t').nth(6){assets.insert(name);}}}
        let runtime=["python-3.14.11-embed-amd64.zip","ctranslate2-4.9.4-cp314-cp314-win_amd64.whl","sentencepiece-0.2.3-cp314-cp314-win_amd64.whl","numpy-2.5.5-cp314-cp314-win_amd64.whl","pyyaml-6.0.5-cp314-cp314-win_amd64.whl"];
        for(name,engine)in assets.into_iter().map(|n|(n,false)).chain(runtime.into_iter().map(|n|(n,true))){let f=cache.join(name);if clean(&f){if let Ok(m)=fs::symlink_metadata(&f){if m.is_file(){let v=if engine{&mut out.runtime_cache_bytes}else{&mut out.cache_bytes};*v=v.saturating_add(m.len());}}}}

    }
    if let Ok(rd)=fs::read_dir(root){for entry in rd.take(8192).flatten(){let name=entry.file_name();let Some(token)=name.to_str().and_then(|s|s.strip_prefix(".wavebar-prepare-v2-"))else{continue;};
       if token.len()!=32||!token.bytes().all(|c|c.is_ascii_hexdigit()){continue;}let marker=entry.path().join("owner");let magic=format!("WaveBar offline staging v2 {token}\n");if clean(&marker)&&fs::metadata(&marker).is_ok_and(|m|m.len()==magic.len() as u64)&&fs::read(marker).is_ok_and(|v|v==magic.as_bytes()){out.staged=true;break;}
    }}
    let base=root.join("translator-v2");match fs::symlink_metadata(&base){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return out,Ok(m)if m.is_dir()&&m.file_attributes()&0x400==0=>{},_=>{out.unreadable=true;return out}}
    let mut stack=vec![(base.clone(),String::new())];let mut count=0usize;
    while let Some((path,key))=stack.pop(){
        // All visited paths are child components of the selected runtime, and no link is followed.
        if !clean(&path){out.unreadable=true;continue;}
        let rd=match fs::read_dir(&path){Ok(v)=>v,Err(_)=>{out.unreadable=true;continue;}};
        for item in rd{count+=1;if count>32000{out.unreadable=true;stack.clear();break;}
            let item=match item{Ok(v)=>v,Err(_)=>{out.unreadable=true;continue;}};let p=item.path();
            let name=item.file_name();let Some(name)=name.to_str()else{out.unreadable=true;continue;};
            let rel=if key.is_empty(){name.to_owned()}else{format!("{key}/{name}")};
            let part=rel.strip_prefix("models/").map(|v|("models/",v)).or_else(||rel.strip_prefix("quality-v1/models/").map(|v|("quality-v1/models/",v)));
            let pkg=part.map(|(pre,tail)|format!("{pre}{}",tail.split('/').next().unwrap_or("")));
            let which=pkg.as_ref().and_then(|g|group.get(g)).copied();
            let m=match fs::symlink_metadata(&p){Ok(m) if m.file_attributes()&0x400==0=>m,_=>{out.unreadable=true;if let Some(i)=which{bad[i]=true;}continue;}};
            if m.is_dir(){
                if let Some(ref g)=pkg{if &rel==g{if let Some(i)=which{out.packs[i].state=PackState::Partial;}else{unknown.insert(g.clone());}}}
                if rel.matches('/').count()>20{out.unreadable=true;continue;}stack.push((p,rel));continue;
            }
            if !m.is_file(){out.unreadable=true;continue;}
            if let Some(i)=which{out.packs[i].bytes=out.packs[i].bytes.saturating_add(m.len());
                if expected.get(rel.as_str())==Some(&m.len()){seen.insert(rel);}else{bad[i]=true;}}
            else if part.is_some(){out.unknown_model_bytes=out.unknown_model_bytes.saturating_add(m.len());}
            else{out.runtime_bytes=out.runtime_bytes.saturating_add(m.len());}
        }
    }
    out.unknown_folders=unknown.len() as u32;
    for(k,i)in group{let pack=&mut out.packs[i];pack.retained=bad[i];if pack.state==PackState::Absent||bad[i]{continue;}
        let prefix=k+"/";let hash=&pairs[i].3;let expected_ready=format!("wavebar-argos-model-v2:{}-{}:{}\n",pack.from,pack.to,hash);
        let match_small=|file:&str,bytes:&[u8]|{let p=base.join(&prefix).join(file);clean(&p)&&fs::symlink_metadata(&p).is_ok_and(|m|m.len()==bytes.len() as u64)&&fs::read(p).is_ok_and(|v|v==bytes)};
        if expected.keys().any(|s|s.starts_with(&prefix))&&expected.keys().filter(|s|s.starts_with(&prefix)).all(|s|seen.contains(*s))&&match_small("ready",expected_ready.as_bytes())&&match_small("ARCHIVE-SHA256",format!("{hash}\n").as_bytes()){pack.state=PackState::Installed;}
    }
    out.runtime_ready=root.canonicalize().ok().is_some_and(|p|super::portable::valid_bundle(&p).is_some());out
}
#[cfg(test)]
mod install54_headless{
 use super::*;
 use std::path::PathBuf;
 fn private()->PathBuf{let n=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();let d=std::env::temp_dir().join(format!("wb-storage-inventory-{}-{n}",std::process::id()));fs::create_dir(&d).unwrap();d}
 #[test] fn inventory_empty_partial_cache_and_foreign_are_distinguished(){
    let root=private();let a=inspect(&root);assert_eq!(a.packs.len(),18);assert!(a.packs.iter().all(|p|p.state==PackState::Absent));assert!(!a.unreadable);
    let base=root.join("translator-v2");let models=base.join("models");let en=models.join("en-ru");let unknown=models.join("user-ft");let cache=root.join("WaveBar-offline-cache-v1");
    for d in [&base,&models,&en,&unknown,&cache]{fs::create_dir(d).unwrap();}
    let mut files=Vec::new();for(p,data)in [(en.join("ready"),"fake"),(unknown.join("custom.txt"),"abcde"),(base.join("runtime.test"),"abcdefgh"),(cache.join("en_ru.argosmodel"),"abc"),(cache.join("foreign.bin"),"abcdefg")]{fs::write(&p,data).unwrap();files.push(p);}
    let a=inspect(&root);let x=a.packs.iter().find(|p|p.from=="en"&&p.to=="ru"&&!p.quality).unwrap();
    assert_eq!((x.state,x.bytes),(PackState::Partial,4));assert_eq!((a.unknown_folders,a.unknown_model_bytes,a.runtime_bytes,a.cache_bytes),(1,5,8,3));assert!(!a.runtime_ready&&!a.staged);
    for f in files{fs::remove_file(f).unwrap();}for d in [&cache,&unknown,&en,&models,&base,&root]{fs::remove_dir(d).unwrap();}
 }
 #[test] fn inventory_requires_both_correct_receipts_and_expected_files(){
    let root=private();let base=root.join("translator-v2");let models=base.join("models");let en=models.join("en-ru");for d in [&base,&models,&en]{fs::create_dir(d).unwrap();}
    let hash=pairs().into_iter().find(|(a,b,q,_)|a=="en"&&b=="ru"&&!*q).unwrap().3;
    let marker=format!("wavebar-argos-model-v2:en-ru:{hash}\n");let prefix="translator-v2/models/en-ru/";
    let mut files=Vec::new();let mut dirs=Vec::new();
    for row in KNOWN.lines(){let f:Vec<_>=row.split('\t').collect();let Some(re)=f[2].strip_prefix(prefix)else{continue;};let p=en.join(re);let parent=p.parent().unwrap();if !parent.exists(){fs::create_dir_all(parent).unwrap();dirs.push(parent.to_path_buf());}
      let file=fs::File::create(&p).unwrap();file.set_len(f[1].parse().unwrap()).unwrap();drop(file);files.push(p);}
    fs::write(en.join("ready"),&marker).unwrap();fs::write(en.join("ARCHIVE-SHA256"),format!("{hash}\n")).unwrap();
    let state=||inspect(&root).packs.into_iter().find(|p|p.from=="en"&&p.to=="ru"&&!p.quality).unwrap().state;
    assert_eq!(state(),PackState::Installed);fs::write(en.join("ready"),marker.replace("v2","v7")).unwrap();assert_eq!(state(),PackState::Partial);
    for f in files{fs::remove_file(f).unwrap();}dirs.sort_by_key(|d|std::cmp::Reverse(d.components().count()));for d in dirs{fs::remove_dir(d).unwrap();}for d in [&en,&models,&base,&root]{fs::remove_dir(d).unwrap();}
 }
 #[test] fn plan_counts_match_real_full_and_compact_choices(){
    let root=private();let mut d=inspect(&root);
    for p in &mut d.packs{p.state=PackState::Installed;p.bytes=7;}
    assert_eq!(plan_coverage(&d,2,0),(18,18,126));
    let (ready,total,size)=plan_coverage(&d,1,0);assert!(total>0&&total<18);assert_eq!((ready,size),(total,total as u64*7));
    assert_eq!(plan_coverage(&d,1,1000),(0,0,0));
    fs::remove_dir(root).unwrap();
 }
 #[test] fn stage_requires_verified_owner(){
    let d=private();let token="1223456789abcdef1223456789abcdef";let stage=d.join(format!(".wavebar-prepare-v2-{token}"));fs::create_dir(&stage).unwrap();assert!(!inspect(&d).staged);
    let owner=stage.join("owner");fs::write(&owner,format!("WaveBar offline staging v2 {token}\n")).unwrap();assert!(inspect(&d).staged);fs::remove_file(owner).unwrap();fs::remove_dir(stage).unwrap();fs::remove_dir(d).unwrap();
 }
}

