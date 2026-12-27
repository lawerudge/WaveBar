"""Windows release packaging. This tool verifies signatures; it never creates or uses a private key."""
import argparse, ctypes, hashlib, io, json, os, re, stat, struct, zipfile
from pathlib import Path
from ctypes import wintypes as w

PIN = "48617bb0cc09d52bf037ceb4049b2c152d6645233039607a9d312e3d4c910b33"
RECEIPT,SIG = "WaveBar-Installed.json","WaveBar-Installed.sig"
MANIFEST,MSIG = "WaveBar-Update.json","WaveBar-Update.sig"
MAX_FILE, MAX_TOTAL, MAX_ZIP = 512<<20, 1<<30, 512<<20
H=lambda b:hashlib.sha256(b).hexdigest()
def need(c,msg):
    if not c:raise ValueError(msg)
def compact(v):
    need(re.fullmatch(r"(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){2}",v),"Use a stable numeric major.minor.patch version")
    return v.rsplit(".",1)[0] if v.endswith(".0") else v
def plain(path,folder=False):
    st=path.lstat()
    need((stat.S_ISDIR if folder else stat.S_ISREG)(st.st_mode) and not (getattr(st,"st_file_attributes",0)&0x400),f"Link or wrong filesystem type: {path.name}")
    if not folder:need(st.st_nlink==1,"Hard-linked staging file: "+path.name)
    return st
def dircheck(path):
    for x in (path,*path.parents):plain(x,True)
def exact_names(stage):
    dircheck(stage);names=set()
    def fail(e):raise e
    for d,ds,fs in os.walk(stage,followlinks=False,onerror=fail):
        for n in ds:plain(Path(d,n),True)
        for n in fs:
            p=Path(d,n);plain(p);names.add(p.relative_to(stage).as_posix())
    need(len(names)==len(set(n.casefold() for n in names)),"Case-colliding paths");return names
def rel(n):
    need(0<len(n)<=480 and re.fullmatch(r"[\x20-\x7e]+",n) and not re.search(r'[<>:"\\|?*]',n),"Invalid release filename")
    for p in n.split("/"):
        need(p not in (".","..","") and p==p.rstrip(" .") and len(p)<=255 and not re.fullmatch(r"(?i:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])",p.split(".")[0]),"Invalid path component")
    return n
def read(p,maxlen):
    n=plain(p).st_size;need(n<=maxlen,"File too large: "+p.name)
    with p.open("rb") as f:b=f.read(maxlen+1)
    need(len(b)==n,"Changed while reading: "+p.name);return b
def inventory_list(allowpath,v):
    rows=read(allowpath,256<<10).decode("utf-8-sig").splitlines();names=set(rel(n) for n in rows)
    need(len(rows)==len(names)==len(set(n.casefold() for n in rows)) and 1<=len(rows)<=1020,"Duplicate or invalid release list")
    need({"WaveBar.exe","Update.exe","README.md",f"Source/WaveBar-{compact(v)}-Source.zip"}<=names,"Missing program, updater, README or matching source")
    need({n for n in names if "/" not in n}=={"WaveBar.exe","Update.exe","README.md"},"Unexpected root filename in embedded catalog")
    need(all("/" not in n or n.startswith(("Docs/","Resources/")) or n==f"Source/WaveBar-{compact(v)}-Source.zip" for n in names),"Unexpected release root")
    return names|{"Uninstall.exe"}
def record(n,b):return {"path":n,"size":len(b),"sha256":H(b)}
def records(stage,names):
    result=[];total=0
    for n in sorted(names):
        b=read(stage/n,MAX_FILE);total+=len(b);need(total<=MAX_TOTAL,"Staged payload too large")
        if n.endswith(".exe"):need(len(b)>0,"Empty executable: "+n)
        result.append(record(n,b))
    return result
def encoded(v,files,asset=None):
    value={"schema":1,"product":"WaveBar","version":v,"entry":"WaveBar.exe","files":files}
    if asset is not None:value["asset"]=asset
    return (json.dumps(value,separators=(",",":"),ensure_ascii=True)+"\n").encode("utf-8")
def sigcheck(data,sig,pub):
    need(os.name=="nt","Detached signature verification requires Windows CNG")
    need(len(sig)==64 and len(pub)==64 and H(pub)==PIN,"Wrong public key, signature format, or publisher fingerprint")
    bcrypt=ctypes.WinDLL("bcrypt.dll",winmode=0x800)
    h=ctypes.c_void_p;ph=ctypes.POINTER(h);v=ctypes.c_void_p;u=w.ULONG
    def api(n,arg):
        f=getattr(bcrypt,n);f.argtypes=arg;f.restype=ctypes.c_long;return f
    op=api("BCryptOpenAlgorithmProvider",[ph,w.LPCWSTR,w.LPCWSTR,u])
    imp=api("BCryptImportKeyPair",[h,h,w.LPCWSTR,ph,v,u,u])
    verify=api("BCryptVerifySignature",[h,v,v,u,v,u,u])
    free=api("BCryptDestroyKey",[h]);close=api("BCryptCloseAlgorithmProvider",[h,u])
    provider=h();key=h();need(op(ctypes.byref(provider),"ECDSA_P256",None,0)==0,"CNG ECDSA unavailable")
    try:
        blob=struct.pack("<II",0x31534345,32)+pub
        need(imp(provider,None,"ECCPUBLICBLOB",ctypes.byref(key),blob,len(blob),0)==0,"Invalid public key")
        digest=hashlib.sha256(data).digest()
        need(verify(key,None,digest,len(digest),sig,len(sig),0)==0,"Publisher signature did not verify")
    finally:
        if key:free(key)
        close(provider,0)
def new(p,b):
    dircheck(p.parent)
    with p.open("xb") as f:f.write(b)
    need(H(read(p,MAX_ZIP))==H(b),"Output readback mismatch")
def make_zip(stage,rows,wrapper):
    buffer=io.BytesIO()
    with zipfile.ZipFile(buffer,"w",compression=zipfile.ZIP_DEFLATED,compresslevel=9,allowZip64=False) as z:
        for x in rows:
            n=x["path"];b=read(stage/n,MAX_FILE);need(record(n,b)==x,"File changed while creating archive")
            zi=zipfile.ZipInfo(wrapper+"/"+n,date_time=(1980,1,1,0,0,0));zi.create_system=3;zi.external_attr=0o100644<<16
            z.writestr(zi,b,compress_type=zipfile.ZIP_DEFLATED,compresslevel=9)
    b=buffer.getvalue();need(0<len(b)<=MAX_ZIP,"Archive outside supported size");return b
def check_zip(data,rows,wrapper):
    expected={wrapper+"/"+x["path"]:x for x in rows}
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        need(len(z.infolist())==len(expected) and set(z.namelist())==set(expected),"ZIP contents differ from signed inventory")
        for i in z.infolist():
            x=expected[i.filename];need(not i.is_dir() and not i.flag_bits & 1 and i.file_size==x["size"] and i.compress_type in (zipfile.ZIP_DEFLATED,zipfile.ZIP_STORED) and (i.external_attr>>16)&0o170000 in (0,0o100000),"Unexpected ZIP member")
            with z.open(i) as s:b=s.read(x["size"]+1)
            need(record(x["path"],b)==x,"ZIP member content mismatch")
def run(mode,stage,out,allow,v,pubfile,dependency_sources=None,dependency_sha256=None):
    wrapper="WaveBar-"+compact(v);assetname=wrapper+"-Portable.zip";names=inventory_list(allow,v)
    need(stage.name==wrapper,"Stage directory must match release wrapper: "+wrapper)
    need(stage!=out and stage not in out.parents and out not in stage.parents,"Use separate, non-nested staging and output directories")
    dircheck(out)
    need(bool(dependency_sources)==bool(dependency_sha256),"Specify both dependency source archive and reviewed SHA-256")
    dependency_name=f"WaveBar-{compact(v)}-Windows-Crate-Sources.zip"
    dependency_bytes=None
    if dependency_sources is not None:
        need(mode=="verify","The standalone dependency source asset is verified at the final verify step only")
        need(dependency_sources.name==dependency_name and re.fullmatch(r"[0-9a-f]{64}",dependency_sha256),"Unexpected dependency source name or SHA-256")
        need(stage!=dependency_sources and stage not in dependency_sources.parents,"Dependency source asset must not be installed")
        dircheck(dependency_sources.parent)
        dependency_bytes=read(dependency_sources,MAX_ZIP)
        need(H(dependency_bytes)==dependency_sha256,"Dependency source asset differs from the reviewed digest")
    output_names=exact_names(out)
    if mode in ("inner","check-inner","outer"):
        need(not output_names,"Use an empty release-output directory for staging")
    elif mode=="check-outer":
        need(output_names=={assetname,MANIFEST},"Expected only the ZIP and unsigned outer manifest")
    else:
        required={assetname,MANIFEST,MSIG}
        allowed=required|{"SHA256SUMS.txt",f"WaveBar-{compact(v)}-Source.zip"}
        if dependency_bytes is not None:allowed.add(dependency_name)
        need(required<=output_names<=allowed,"Unexpected release-output inventory")
    expected=names if mode=="inner" else names|({RECEIPT} if mode=="check-inner" else {RECEIPT,SIG})
    got=exact_names(stage);need(got==expected,"Staging inventory differs: unexpected="+repr(sorted(got-expected))+" missing="+repr(sorted(expected-got)))
    rows=records(stage,names);inner=encoded(v,rows)
    if mode=="inner":new(stage/RECEIPT,inner);print("Unsigned inner receipt; obtain separate publisher approval/signature:",stage/RECEIPT);return
    if mode=="check-inner":
        need(read(stage/RECEIPT,1<<20)==inner,"Receipt is not the exact canonical inventory")
        print("Read-only verification passed; unsigned inner bytes SHA256",H(inner));return
    pub=read(pubfile,64);inner_sig=read(stage/SIG,64)
    need(read(stage/RECEIPT,1<<20)==inner,"Receipt is not the exact canonical inventory");sigcheck(inner,inner_sig,pub)
    rows=sorted(rows+[record(RECEIPT,inner),record(SIG,inner_sig)],key=lambda x:x["path"])
    if mode=="outer":
        need(not any((out/n).exists() for n in [assetname,MANIFEST,MSIG]),"Refusing to overwrite previous release artifacts")
        data=make_zip(stage,rows,wrapper)
    else:data=read(out/assetname,MAX_ZIP)
    check_zip(data,rows,wrapper)
    outer=encoded(v,rows,{"name":assetname,"size":len(data),"sha256":H(data)})
    if mode=="outer":new(out/assetname,data);new(out/MANIFEST,outer);print("Verified inner; generated ZIP and unsigned outer manifest:",out/MANIFEST);return
    need(read(out/MANIFEST,1<<20)==outer,"Outer manifest differs from the verified ZIP/receipt")
    if mode=="check-outer":
        print("Read-only verification passed; unsigned outer bytes SHA256",H(outer));return
    sigcheck(outer,read(out/MSIG,64),pub)
    proof=[(assetname,H(data)),(f"WaveBar-{compact(v)}-Source.zip", next(x["sha256"] for x in rows if x["path"].startswith("Source/"))),(MANIFEST,H(outer)),(MSIG,H(read(out/MSIG,64)))]
    source_name=proof[1][0]; source_bytes=read(stage/"Source"/source_name,MAX_FILE)
    if (out/source_name).exists():need(read(out/source_name,MAX_FILE)==source_bytes,"Standalone source differs from embedded source")
    if dependency_bytes is not None:
        if (out/dependency_name).exists():need(read(out/dependency_name,MAX_ZIP)==dependency_bytes,"Standalone dependency source differs from the reviewed asset")
        proof.append((dependency_name,dependency_sha256))
    sums="".join(f"{h}  {n}\n" for n,h in proof).encode()
    if (out/"SHA256SUMS.txt").exists():need(read(out/"SHA256SUMS.txt",16<<10)==sums,"Existing checksum file differs")
    if not (out/source_name).exists():new(out/source_name,source_bytes)
    if dependency_bytes is not None and not (out/dependency_name).exists():new(out/dependency_name,dependency_bytes)
    if not (out/"SHA256SUMS.txt").exists():new(out/"SHA256SUMS.txt",sums)
    print(f"Verified both signatures; {len(rows)} signed inventory paths, ZIP and standalone source. No upload performed.")
if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__);p.add_argument("step",choices=["inner","check-inner","outer","check-outer","verify"])
    p.add_argument("--stage",type=Path,required=True);p.add_argument("--output",type=Path,required=True)
    p.add_argument("--list",type=Path,default=Path(__file__).absolute().parent.parent/"PORTABLE-FILES.txt")
    p.add_argument("--version",required=True);p.add_argument("--public-key",type=Path,help="64-byte public X||Y; required for outer, check-outer and verify")
    p.add_argument("--dependency-sources",type=Path,help="Reviewed standalone Windows registry source archive, outside portable staging; final verify only")
    p.add_argument("--dependency-sha256",help="Reviewed lowercase SHA-256 of the standalone dependency source archive")
    a=p.parse_args()
    if not a.public_key and a.step not in ("inner","check-inner"):p.error("Provide the approved public key via --public-key.")
    run(a.step,a.stage.absolute(),a.output.absolute(),a.list.absolute(),a.version,a.public_key.absolute() if a.public_key else None,a.dependency_sources.absolute() if a.dependency_sources else None,a.dependency_sha256)
