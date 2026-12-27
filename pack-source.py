"""Package an audited, clean corresponding-source tree; never infer permission from a suffix."""
import argparse
import hashlib
import io
import os
from pathlib import Path, PurePosixPath
import re
import stat
import zipfile

MANIFEST = "SOURCE-SHA256.txt"
OMIT = {".git", ".env", "target", "node_modules", "__pycache__", ".vs", ".idea"}
def regular(path: Path, directory: bool=False) -> bool:
    info = path.lstat()
    return (stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode)) and not (getattr(info, "st_file_attributes", 0) & 0x400)

def checked(path: str) -> str:
    pieces = path.split("/")
    if not path or len(path) > 480 or PurePosixPath(path).is_absolute() or any(
        not part or part in {".", ".."} or part.casefold() in OMIT or part!=part.rstrip(" .")
        or len(part)>255 or re.search(r'[<>:"\\|?*\x00-\x1f]',part)
        or part.split(".")[0].casefold() in {"con","prn","aux","nul",*["com"+str(i) for i in range(1,10)],*["lpt"+str(i) for i in range(1,10)]}
        for part in pieces):
        raise ValueError(f"Invalid source path: {path!r}")
    return path

def scan(root: Path) -> dict[str,Path]:
    for anc in (root, *root.parents):
        if not regular(anc, True):
            raise ValueError("Source path contains a linked/non-directory ancestor")
    files={}
    for folder, dirs, names in os.walk(root,followlinks=False,onerror=fail):
        for part in dirs + names:
            node=Path(folder,part)
            name=checked(node.relative_to(root).as_posix())
            if not regular(node,part in dirs):
                raise ValueError(f"Unexpected source entry: {name}")
            if part not in dirs: files[name]=node
    if len(set(f.casefold() for f in files)) != len(files):
        raise ValueError("Case-colliding source paths")
    return files

def fail(error): raise error

def package(root: Path, output: Path|None):
    files=scan(root)
    m=files.pop(MANIFEST).read_bytes()
    audited={}
    for line in m.decode("utf-8-sig").splitlines():
        obj=re.fullmatch(r"([0-9a-f]{64})  (.+)",line)
        if not obj: raise ValueError("Malformed source record")
        name=checked(obj[2])
        if name in audited:raise ValueError("Duplicate source record")
        audited[name]=obj[1]
    if set(audited)!=set(files) or len(audited)<1:
        raise ValueError(f"Source tree != audited manifest (+{len(set(files)-set(audited))}, -{len(set(audited)-set(files))}); do not stage private files")
    if output is not None:
        if root in output.parents or output==root:
            raise ValueError("Write archives outside the source tree")
        if output.suffix.lower()!=".zip" or not regular(output.parent,True) or any(not regular(p, True) for p in output.parents):
            raise ValueError("Select an existing, ordinary output directory")
        if output.exists(): raise FileExistsError(output)
    buffer=io.BytesIO()
    with zipfile.ZipFile(buffer,"w",compression=zipfile.ZIP_DEFLATED,compresslevel=9) as archive:
        for name in sorted([*files,MANIFEST]):
            data=m if name==MANIFEST else files[name].read_bytes()
            if name!=MANIFEST and hashlib.sha256(data).hexdigest()!=audited[name]:
                raise ValueError(f"Source differs from manifest: {name}")
            item=zipfile.ZipInfo(name,date_time=(1980,1,1,0,0,0))
            item.create_system=3;item.external_attr=0o100644<<16
            archive.writestr(item,data,compress_type=zipfile.ZIP_DEFLATED,compresslevel=9)
    with zipfile.ZipFile(buffer) as archive:
        if archive.testzip() is not None: raise ValueError("Source ZIP did not pass CRC verification")
    result=buffer.getvalue(); digest=hashlib.sha256(result).hexdigest()
    if output is not None:
        with output.open("xb") as dest:dest.write(result)
        if hashlib.sha256(output.read_bytes()).hexdigest()!=digest:raise IOError("File verification failed")
    print(f"{len(files)+1} files; {len(result)} bytes; SHA256 {digest}")

if __name__=="__main__":
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--source",type=Path,default=Path(__file__).absolute().parent)
    ap.add_argument("--output",type=Path,help="new ZIP outside --source; omit to verify only")
    opt=ap.parse_args()
    package(opt.source.absolute(),opt.output.absolute() if opt.output else None)
