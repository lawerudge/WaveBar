"""Offline audit of the font resources shipped with WaveBar. No font installation."""
from pathlib import Path
import hashlib
import json


def main():
    root = Path(__file__).resolve().parents[1] / "res" / "fonts"
    manifest = json.loads((root / "manifest.json").read_bytes())
    entries = manifest["files"]
    by_path = {row["file"]: row for row in entries}
    assert len(entries) == len(by_path), "duplicate resource"
    for relative, row in by_path.items():
        p = (root / relative).resolve()
        assert p.is_relative_to(root) and p.is_file(), relative
        data = p.read_bytes()
        assert len(data) == row["bytes"], relative
        assert hashlib.sha256(data).hexdigest() == row["sha256"], relative
    assert {p.relative_to(root).as_posix() for p in root.rglob("*.ttf")} == {
        p for p in by_path if p.endswith(".ttf")
    }, "untracked or missing TTF"
    names = ("lora", "cuprum", "ibmplexmono")
    revision = manifest["revision"]
    for name in names:
        prefix = "https://raw.githubusercontent.com/google/fonts/" + revision + "/ofl/" + name + "/"
        assert "SIL OPEN FONT LICENSE Version 1.1" in (root / name / "OFL.txt").read_text("utf-8")
        for relative, row in by_path.items():
            if relative.split("/")[0] != name:
                continue
            assert row["source"].startswith(prefix), relative
            data = (root / relative).read_bytes()
            git_object = b"blob " + str(len(data)).encode() + bytes([0]) + data
            assert hashlib.sha1(git_object).hexdigest() == row["git_blob"], relative
    print(f"{len(entries)} pinned font resources matched their recorded sizes and SHA-256 digests.")


if __name__ == "__main__":
    main()
