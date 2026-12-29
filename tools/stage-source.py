"""Recreate the reviewed corresponding-source archive layout from the repository.

SOURCE-SHA256.txt is the allowlist for the archive, not for the Git checkout.
No unreviewed sources, .git, local profiles, or build outputs are exported.
"""
import argparse
import hashlib
import re
import stat
from pathlib import Path, PurePosixPath, PureWindowsPath

SOURCE_ROOTS = {
    "App": "src/App",
    "Updater": "src/Updater",
    "Uninstaller": "src/Uninstaller",
    "ReleaseTools": "tools/ReleaseTools",
}
ROOT_FILES = {
    "BUILD.md": "tools/source-layout/BUILD.md",
    "PORTABLE-FILES.txt": "tools/PORTABLE-FILES.txt",
    "pack-source.py": "tools/pack-source.py",
}
MANIFEST = "SOURCE-SHA256.txt"
OMIT = {".git", ".env", "target", "node_modules", "__pycache__", ".vs", ".idea"}


def regular(path: Path, directory: bool = False) -> bool:
    info = path.lstat()
    kind = stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode)
    return bool(kind and not (getattr(info, "st_file_attributes", 0) & 0x400))


def directory(path: Path) -> None:
    for parent in (path, *path.parents):
        if not regular(parent, True):
            raise ValueError(f"Non-directory or linked ancestor: {parent}")


def checked(name: str) -> str:
    pieces = name.split("/")
    win = PureWindowsPath(name)
    if (not name or len(name) > 480 or PurePosixPath(name).is_absolute()
            or win.is_absolute() or win.drive
            or any(not part or part in {".", ".."} or part.casefold() in OMIT
                   or part != part.rstrip(" .") or len(part) > 255
                   or re.search(r'[<>:"\\|?*\x00-\x1f]', part)
                   or part.split(".")[0].casefold() in {
                       "con", "prn", "aux", "nul",
                       *["com"+str(i) for i in range(1,10)],
                       *["lpt"+str(i) for i in range(1,10)]
                   } for part in pieces)):
        raise ValueError(f"Invalid source path: {name!r}")
    return name


def mapped(name: str) -> str:
    if name in ROOT_FILES:
        return ROOT_FILES[name]
    top, sep, rest = name.partition("/")
    if not sep or top not in SOURCE_ROOTS:
        raise ValueError(f"Archive path is outside the reviewed layout: {name!r}")
    return SOURCE_ROOTS[top] + "/" + rest


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inventory(repo: Path):
    directory(repo)
    manifest = repo / MANIFEST
    if not regular(manifest):
        raise ValueError("Invalid source manifest")
    manifest_bytes = manifest.read_bytes()
    entries = {}
    seen = set()
    for line in manifest_bytes.decode("utf-8-sig").splitlines():
        obj = re.fullmatch(r"([0-9a-f]{64})  (.+)", line)
        if not obj:
            raise ValueError("Malformed source record")
        sha, name = obj[1], checked(obj[2])
        if name.casefold() in seen:
            raise ValueError("Duplicate or case-colliding source record")
        seen.add(name.casefold())
        relative = mapped(name)
        src = repo / relative
        directory(src.parent)
        if not regular(src) or digest(src) != sha:
            raise ValueError(f"Source differs from manifest: {name}")
        entries[name] = (src, sha)
    if not set(ROOT_FILES) <= set(entries):
        raise ValueError("Source manifest omits the archive build guide or packaging tools")
    # Reject unexpected source files instead of silently omitting them.
    for archive_root, repository_root in SOURCE_ROOTS.items():
        path = repo / repository_root
        directory(path)
        got = set()
        for item in path.rglob("*"):
            if item.is_dir() and regular(item, True):
                continue
            if not regular(item):
                raise ValueError(f"Unexpected source entry: {item}")
            got.add(archive_root + "/" + item.relative_to(path).as_posix())
        want = {name for name in entries if name.startswith(archive_root + "/")}
        if got != want:
            raise ValueError(f"Source tree != reviewed allowlist in {archive_root}: "
                             f"+{len(got-want)}, -{len(want-got)}")
    if len(set(str(p[0]).casefold() for p in entries.values())) != len(entries):
        raise ValueError("Mapped source paths collide")
    return entries, manifest_bytes


def stage(repo: Path, destination: Path | None) -> None:
    entries, manifest = inventory(repo)
    if destination is None:
        print(f"Verified {len(entries)} archive paths against reviewed SHA-256 manifest")
        return
    directory(destination.parent)
    if (destination.exists() or destination == repo or repo in destination.parents
            or destination in repo.parents):
        raise ValueError("Choose a NEW directory outside the repository")
    destination.mkdir()
    for name in sorted(entries):
        source, sha = entries[name]
        data = source.read_bytes()
        if hashlib.sha256(data).hexdigest() != sha:
            raise ValueError(f"Source changed while staging: {name}")
        output = destination / name
        output.parent.mkdir(parents=True, exist_ok=True)
        with output.open("xb") as f:
            f.write(data)
        if digest(output) != sha:
            raise IOError(f"Staged file verification failed: {name}")
    with (destination / MANIFEST).open("xb") as f:
        f.write(manifest)
    actual = {p.relative_to(destination).as_posix() for p in destination.rglob("*") if p.is_file()}
    if actual != set(entries) | {MANIFEST}:
        raise ValueError("Staged source inventory differs")
    print(f"Verified {len(actual)} files in legacy corresponding-source layout at {destination}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).absolute().parent.parent)
    parser.add_argument("--destination", type=Path, help="New source stage outside --repo; omit to validate only")
    opt = parser.parse_args()
    stage(opt.repo.absolute(), opt.destination.absolute() if opt.destination else None)
