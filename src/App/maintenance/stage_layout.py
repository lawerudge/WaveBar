"""Build-time only: organize an already built flat release into a *new* staging directory.
python stage_layout.py <flat-1.0-release> <NEW-install-directory>
Then run Build-Maintenance.ps1 -PackageRoot <new> -ReleaseList <new>/Support/ReleaseFiles.txt.
Inputs are a trusted packager's SHA256SUMS receipt, not a scan of all files. Never touches installations/registry.
The shipping core is light; translator-v2 isn't duplicated. Installed models are per-install optional downloads.
"""
from pathlib import Path
import hashlib, os, re, stat, sys, zipfile
def plain(path, directory=False):
    for p in (path,*path.parents):
        m=p.lstat()
        if getattr(m,'st_file_attributes',0)&0x400 or stat.S_ISLNK(m.st_mode):
            raise ValueError(f'Linked path refused: {p}')
    if directory!=path.is_dir() or (not directory and not path.is_file()):raise ValueError(f'Unexpected file type: {path}')
def safe(raw):
    parts=raw.split('/')
    if any(not x or x in ('.','..') or x.rstrip('. ')!=x or re.search(r'[\\:\x00-\x1f*?"<>|]',x)
        or x.split('.')[0].upper() in {'NUL','AUX','PRN','CON',*(f'{a}{i}' for a in ('COM','LPT') for i in range(10))} for x in parts):
        raise ValueError('Unsafe release receipt path')
    return parts
def category(parts):
    name=parts[0]
    if parts==['WaveBar-1.0.exe']:return 'main'
    if name in ('source','QA') and len(parts)>1:return name
    if name=='model-notices' and len(parts)>1:return 'docs'
    if len(parts)==1 and (name in {'LICENSE','START-HERE.md','MODEL-CATALOG-QUALITY.tsv','MODEL-CATALOG.tsv','MODEL-PROVENANCE.ru.md','THIRD-PARTY-NOTICES.txt'}
       or re.fullmatch(r'WaveBar-1[.]0(?:[- —].+)[.](txt|md|png)',name)):return 'docs'
    if name=='translator-v2' and len(parts)>1:return 'optional'
    raise ValueError(f'Unknown build receipt entry; review explicitly: {"/".join(parts)}')
def lay_out(src,dst):
    if not src.is_absolute() or not dst.is_absolute() or '..' in src.parts+dst.parts:raise ValueError('Absolute normalized paths required')
    plain(src,True);plain(dst.parent,True)
    base=src.resolve(strict=True);dest=dst.absolute()
    if dest.exists() or dest==base or base in dest.parents or dest in base.parents:raise ValueError('Use a NEW sibling staging folder')
    sums=base/'SHA256SUMS.txt';plain(sums)
    if sums.stat().st_size>8_000_000:raise ValueError('Unexpected receipt size')
    seen=set();rows=[]
    for line in sums.read_text(encoding='utf-8-sig').splitlines():
        if not line:continue
        m=re.fullmatch(r'([A-Fa-f0-9]{64})  (.+)',line)
        if not m:raise ValueError('Invalid receipt line')
        hexa,raw=m.groups();parts=safe(raw);cat=category(parts)
        if raw.casefold() in seen:raise ValueError('Duplicate entry')
        seen.add(raw.casefold())
        if cat=='optional':continue
        p=base.joinpath(*parts);plain(p);rows.append((cat,parts,p,hexa.lower()))
    if sum(c=='main' for c,*_ in rows)!=1:raise ValueError('Expected exactly one WaveBar-1.0.exe')
    # No operation above writes. From here on only the newly created empty stage is written.
    dest.mkdir();(dest/'Support').mkdir();owned=[]
    def stream(source,out,want):
        h=hashlib.sha256()
        with source.open('rb') as f:
            while chunk:=f.read(262144):h.update(chunk);out.write(chunk)
        if h.hexdigest()!=want:raise ValueError(f'File changed versus receipt: {source.name}')
    for cat,parts,p,digest in rows:
        if cat not in ('main','docs'):continue
        rel='/'.join(parts) if cat=='main' else 'Docs/'+'/'.join(parts)
        output=dest/rel;output.parent.mkdir(parents=True,exist_ok=True)
        with output.open('xb') as f:stream(p,f,digest)
        owned.append(rel)
    for cat,label in [('source','Source'),('QA','QA')]:
        group=sorted((x for x in rows if x[0]==cat),key=lambda x:x[1])
        if not group:continue
        rel=f'Support/{label}.zip';owned.append(rel)
        with zipfile.ZipFile(dest/rel,'x') as z:
            for _,parts,p,h in group:
                info=zipfile.ZipInfo('/'.join(parts[1:]),(1980,1,1,0,0,0));info.compress_type=zipfile.ZIP_DEFLATED
                with z.open(info,'w') as f:stream(p,f,h)
    lst='Support/ReleaseFiles.txt';owned.append(lst)
    (dest/lst).write_text('\n'.join(sorted(owned))+'\n',encoding='utf-8')
    return len(owned)
if __name__=='__main__':print('Release-owned paths:',lay_out(Path(sys.argv[1]),Path(sys.argv[2])))
