use super::*;
use std::io::Read;
const OUTER:&[u8]=include_bytes!("fixtures/outer.json");
const INNER:&[u8]=include_bytes!("fixtures/inner.json");
const DATA:&[u8]=b"test bytes, deliberately not an actual ZIP";
fn h64(s:&str)->[u8;64]{let mut v=[0;64];for(i,p)in s.as_bytes().chunks_exact(2).enumerate(){v[i]=u8::from_str_radix(std::str::from_utf8(p).unwrap(),16).unwrap();}v}
fn pk()->[u8;64]{h64(include_str!("fixtures/public-xy.hex"))}
fn sig()->[u8;64]{h64(include_str!("fixtures/outer-sig.hex"))}
fn installed_sig()->[u8;64]{h64(include_str!("fixtures/inner-sig.hex"))}
fn verified_outer(b:&[u8],s:&[u8])->Result<Manifest>{verified(b,s,&pk(),|b|manifest::external(b,"v1.2","1.1.0"))}
#[test] fn cng_verifies_independent_dotnet_vectors(){
    let v=verified_outer(OUTER,&sig()).unwrap();assert_eq!(v.version,"1.2.0");assert_eq!(v.entry,"WaveBar.exe");assert_eq!(v.files.len(),4);
    let i=verified(INNER,&installed_sig(),&pk(),manifest::installed).unwrap();assert_eq!(i.entry,"WaveBar.exe");assert_eq!(i.version,v.version);assert_eq!(i.files,v.files[..2]);
    for(n,b)in [(RECEIPT,INNER),(RECEIPT_SIG,&installed_sig()[..])] {
        let f=v.files.iter().find(|f|f.path==n).unwrap();let mut h=crypto::Sha256::new().unwrap();h.update(b).unwrap();
        assert_eq!(h.finish().unwrap(),manifest::digest(&f.sha256).unwrap());assert_eq!(b.len()as u64,f.size);
    }
}
#[test] fn refuses_unsigned_modified_and_default_key(){
    assert_eq!(verify_manifest(OUTER,&sig(),"v1.2","1.1").unwrap_err(),Error::Signature);
    assert_eq!(verify_installed(INNER,&installed_sig()).unwrap_err(),Error::Signature);
    let mut wrong=sig();wrong[63]^=1;assert_eq!(verified_outer(OUTER,&wrong).unwrap_err(),Error::Signature);
    let mut data=OUTER.to_vec();data.push(b'\n');assert_eq!(verified_outer(&data,&sig()).unwrap_err(),Error::Signature);
    assert!(verified_outer(OUTER,&sig()[..63]).is_err());
    assert!(verified_outer(INNER,&installed_sig()).is_err());
    assert!(verified(OUTER,&sig(),&[0;64],|_|Ok(())).is_err());
    let c=AtomicBool::new(true);assert!(matches!(prepare("v1.2","1.1",&c),Err(Error::Cancelled)));
}
#[test] fn canonical_versions_and_numeric_order(){
    for tag in ["v2.0-beta.1","1.2.1+build","1.2/../../","1..2","1.02","2.1.0.0","v1","1.999999","2.0 #x"]{assert!(manifest::version(tag).is_err(),"{tag}");}
    assert!(manifest::upgrade("v1.10","1.9.9").is_ok());
    for (tag,current)in [("v1.1","1.1.0"),("v0.9","1.1")]{assert!(manifest::upgrade(tag,current).is_err());}
    assert!(manifest::external(OUTER,"v1.2.0","1.1").is_ok());
    assert!(manifest::external(OUTER,"v2.0","1.1").is_err());
}
#[test] fn rejects_ambiguous_schema_sizes_and_paths(){
    let good=std::str::from_utf8(OUTER).unwrap();
    let run=|s:&str|manifest::external(s.as_bytes(),"v1.2","1.1");
    for(a,b)in [
        ("\"product\":\"WaveBar\"","\"product\":\"WaveBar\",\"product\":\"WaveBar\""),
        ("\"schema\":1","\"schema\":true"),("\"schema\":1","\"other\":1,\"schema\":1"),
        ("\"schema\":1","\"schema\":01"),("\"schema\":1","\"schema\":\"1\""),("\"schema\":1","\"schema\":1.0"),
        ("\"entry\":\"WaveBar.exe\"","\"entry\":\"else.exe\""),("\"entry\":\"WaveBar.exe\"","\"entry\":\"WaveBar\\u002eexe\""),
        ("Portable.zip","Portable(2).zip"),("1.2.0","1.2"),
        ("\"size\":42","\"size\":536870913"),("\"size\":42","\"size\":0"),
        ("\"path\":\"WaveBar.exe\"","\"path\":\"WaveBar-1.2/WaveBar.exe\""),
        ("WaveBar-Installed.sig","WaveBar-Installed.json"),("Update.exe","WaveBar.exe")
    ]{let s=good.replacen(a,b,1);assert_ne!(good,s);assert!(run(&s).is_err(),"{b}");}
    let entry=|path:&str|format!(r#"{{"path":"{path}","size":0,"sha256":"{}"}}"#,"0".repeat(64));
    let add=|p:&[&str]| format!("{},{}]}}",&good[..good.len()-2],p.iter().map(|p|entry(p)).collect::<Vec<_>>().join(","));
    for path in ["../WaveBar.exe","Docs/NUL.md","Docs/CON .md","Docs/../f","Resources/COM1.txt","Docs/a:b","Docs//x","Docs/a\\b","Docs/.git/index","Docs/abc.","Docs/abc ","Docs/dir/PRN","Docs/LPT9","Docs/FILE~1","User/fonts.ttf","Source/%2E%2E/file"] {
        assert!(run(&add(&[path])).is_err(),"{path}");
    }
    assert!(run(&add(&["Docs/A.md","Docs/b.txt"])).is_ok());
    for p in [&["Docs/A","Docs/a"] as &[&str],&["Docs/Foo","Docs/Foo/bar"],&["Docs/Foo/bar","Docs/Foo"],&["Docs/X/a","Docs/x/b"]] {assert!(run(&add(p)).is_err(),"{p:?}");}
    assert!(run(&(good.to_owned()+"{}")).is_err());
    assert!(manifest::external(&[0xff],"v1.2","1.1").is_err());
}
#[test] fn only_trusted_release_asset_redirects(){
    for host in ["release-assets.githubusercontent.com","objects.githubusercontent.com"] {
        let s=format!("https://{host}/github-production-release-asset/42/x-y?z=%2F%2B");
        assert_eq!(transport::redirect(&s).unwrap().0,host);
    }
    for s in ["http://release-assets.githubusercontent.com/github-production-release-asset/1/a","https://release-assets.githubusercontent.com.evil.example/github-production-release-asset/1/a",
        "https://127.0.0.1/x","https://evil@release-assets.githubusercontent.com/github-production-release-asset/1/a","https://release-assets.githubusercontent.com:443/github-production-release-asset/1/a",
        "https://release-assets.githubusercontent.com/github-production-release-asset/../x","https://release-assets.githubusercontent.com/github-production-release-asset/1/%2e%2e",
        "/redirect","https://release-assets.githubusercontent.com/github-production-release-asset/x#f","https://objects.githubusercontent.com/bad"] {assert!(transport::redirect(s).is_err(),"{s}");}
}
fn metadata()->String{
    let mut assets=Vec::new();
    for(name,size)in[(JSON,OUTER.len()),(SIG,64),("WaveBar-1.2-Portable.zip",DATA.len())] {
        assets.push(format!(r#"{{"name":"{name}","state":"uploaded","size":{size},"browser_download_url":"https://github.com/lawerudge/WaveBar/releases/download/v1.2/{name}"}}"#));
    }
    format!(r#"{{"tag_name":"v1.2","draft":false,"prerelease":false,"body":"Hello\n世界","assets":[{}]}}"#,assets.join(","))
}
#[test] fn release_metadata_filters_and_unicode(){
    let m=metadata();let parse=|v:&str|transport::decode_release(v.as_bytes(),"v1.2");
    let r=parse(&m).unwrap();assert_eq!(r.notes,"Hello\n世界");assert_eq!(r.archive_size,DATA.len()as u64);
    for(a,b)in[("prerelease\":false","prerelease\":true"),("draft\":false","draft\":true"),("v1.2","v1.3"),("uploaded","new"),
        ("github.com/lawerudge","github.com/else"),("WaveBar-Update.json","unrelated.json"),("size\":64","size\":63"),("size\":64","size\":64.5"),("size\":64","size\":9999999999")] {
        assert!(parse(&m.replacen(a,b,1)).is_err(),"{b}");
    }
    assert!(parse("not JSON").is_err());
    let mut m=m.clone();let extra=m.split("\"assets\":[").nth(1).unwrap().split("},").next().unwrap().to_owned()+"}";
    m.truncate(m.len()-2);m.push(',');m.push_str(&extra);m.push_str("]}");assert!(parse(&m).is_err());
}
fn prep()->Prepared{
    Prepared{metadata:transport::decode_release(metadata().as_bytes(),"v1.2").unwrap(),
        signed:verified_outer(OUTER,&sig()).unwrap(),bytes:OUTER.to_vec(),sig:sig().to_vec()}
}
struct TestArea(PathBuf);
impl TestArea{fn new()->Self{
    let path=std::env::temp_dir().join(format!("wavebar-offline-unit-{}",crypto::nonce().unwrap()));
    std::fs::create_dir(&path).unwrap();Self(path)
}}
impl Drop for TestArea{fn drop(&mut self){
    // Isolated, self-generated files only. Do not recurse into user folders.
    let _=std::fs::remove_dir(self.0.join(".wavebar-update"));let _=std::fs::remove_dir(&self.0);
}}
#[test] fn signed_transfer_is_streamed_with_exact_progress_and_receipts(){
    let a=TestArea::new();let stage=new_stage_path(&a.0).unwrap();let p=prep();let c=AtomicBool::new(false);let mut log=Vec::new();
    let b=p.download_with(&stage,&c,|n,t|log.push((n,t)),|sink|{sink(&DATA[..7])?;sink(&DATA[7..])}).unwrap();
    assert_eq!(log,[(0,42),(7,42),(42,42)]);assert_eq!(std::fs::read(&b.archive).unwrap(),DATA);assert_eq!(std::fs::read(&b.manifest).unwrap(),OUTER);
    assert_eq!(std::fs::read(&b.signature).unwrap(),sig());assert!(p.download_with(&stage,&c,|_,_|{},|_|panic!("reused stage")).is_err());
    let mut f=File::open(&b.archive).unwrap();
    let mut entry=FileEntry{path:"test".into(),size:DATA.len()as u64,sha256:p.signed.asset.sha256.clone()};
    verify_managed_file(&mut f,&entry).unwrap();let mut copy=Vec::new();f.read_to_end(&mut copy).unwrap();assert_eq!(copy,DATA);
    entry.sha256="0".repeat(64);assert_eq!(verify_managed_file(&mut f,&entry),Err(Error::Digest));drop(f);
    let keep=stage.join("unknown-owned.txt"); std::fs::write(&keep,b"do not touch").unwrap(); b.discard_unhanded();
    assert_eq!(std::fs::read(&keep).unwrap(),b"do not touch"); assert_eq!(std::fs::read_dir(&stage).unwrap().count(),1); std::fs::remove_file(keep).unwrap();std::fs::remove_dir(&stage).unwrap();
}
#[test] fn failed_or_cancelled_transfer_never_leaves_a_verified_bundle(){
    let a=TestArea::new();let p=prep();
    for mode in 0..5{
        let stage=new_stage_path(&a.0).unwrap();let c=AtomicBool::new(mode==0);
        let got=p.download_with(&stage,&c,|n,_|{if mode==1 && n!=0{c.store(true,Ordering::Release)}},|sink|match mode{
            0=>panic!("cancelled before any transfer"),1=>{sink(&DATA[..8])?;sink(&DATA[8..])},2=>sink(b"short"),3=>sink(&[b'x';42]),_=>sink(&[b'x';43])});
        assert_eq!(got.unwrap_err(),[Error::Cancelled,Error::Cancelled,Error::Size,Error::Digest,Error::Size][mode]);
        assert!(!stage.exists());
    }
    assert!(Stage::create(&a.0.join("not-a-nonce")).is_err());assert!(new_stage_path(Path::new("relative/path")).is_err());
}

#[test] fn github_decoder_strict_numbers_unicode_and_budget(){
    let s=metadata().replace("Hello\\n世界","\\uD83C\\uDF0A");
    assert_eq!(transport::decode_release(s.as_bytes(),"v1.2").unwrap().notes,"🌊");
    for bad in [br#""\uD800""#.as_slice(),br#""\uDEFF""#,br#""\udc00\ud800""#,br#""\q""#,
        br#"{"a":1,"\u0061":2}"#,br#"[0,]"#,br#"{"x":1,}"#,b"[+1]",b"[01]",b"[1.]",b"[1e]",b"-",b"null true",b"\"\n\"",b"\"\xff\""] {
        assert!(super::github_json::parse(bad).is_err(),"{bad:?}");
    }
    for ok in [b"null".as_slice(),b"false",b"-42",b"0.25E+2",br#"{"x":[null,true,-1,{}]}"#]{assert!(super::github_json::parse(ok).is_ok());}
    assert!(super::github_json::parse(("[".repeat(34)+&"]".repeat(34)).as_bytes()).is_err());
    assert!(super::github_json::parse(&vec![b' ';(1<<20)+1]).is_err());
    assert!(super::github_json::parse(("[0".to_owned()+&",0".repeat(65536)+"]").as_bytes()).is_err());
}
#[test] fn staging_parent_file_or_invalid_id_is_never_overwritten(){
    let a=TestArea::new();
    let parent=a.0.join(".wavebar-update");std::fs::write(&parent,b"user file").unwrap();
    assert_eq!(new_stage_path(&a.0),Err(Error::Stage));assert_eq!(std::fs::read(&parent).unwrap(),b"user file");
    std::fs::remove_file(&parent).unwrap();let valid=new_stage_path(&a.0).unwrap();
    for s in ["short","00112233445566778899aabbccddeeff.exe","00112233445566778899AABBCCDDEEFF"]{
        assert!(Stage::create(&parent.join(s)).is_err());
    }
    assert!(Stage::create(&a.0.join(valid.file_name().unwrap())).is_err());
}