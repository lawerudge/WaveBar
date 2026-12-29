# Building WaveBar

WaveBar is a portable Windows x64 application. The repository groups the
application, updater and uninstaller under [`src/`](../src/), and the build and
release tools under [`tools/`](../tools/). Download a reviewed portable build
from the [latest release](https://github.com/lawerudge/WaveBar/releases/latest).

## Build the application from the repository

On Windows x64, install the stable Rust GNU toolchain, LLVM-MinGW (including
windres), the required native import libraries and the Windows .NET Framework
C# compiler for the embedded translation helper. A compatible MSVC environment
can be used as described in the [corresponding-source build guide](../tools/source-layout/BUILD.md).

From the repository root:

```powershell
cargo build --manifest-path .\src\App\Cargo.toml --release --locked --bin WaveBar
```

Add `--offline` only if all locked dependencies are already cached.
Place generated targets, QA data, models and release output outside the reviewed
source directories. Do not copy binaries into the repository.

## Prepare a corresponding-source archive

The repository layout is independent of the installed portable package and
the extracted corresponding-source archive. [SOURCE-SHA256.txt](../SOURCE-SHA256.txt)
is the reviewed **legacy archive inventory**, not a checksum of the Git
checkout. The staging tool validates every mapped path and its SHA-256,
rejects additional unreviewed files and recreates the legacy archive structure
(`App/`, `Updater/`, `Uninstaller/`, `ReleaseTools/` and the archive's root files).
It never collects the `.git` directory or local profiles.

Validate the reviewed source mapping without writing:

```powershell
python .\tools\stage-source.py
```

Export to a new directory outside the repository:

```powershell
python .\tools\stage-source.py --destination 'C:\path\to\new\wavebar-source'
python .\tools\pack-source.py --source 'C:\path\to\new\wavebar-source'
```

The second command verifies an exact source archive in memory. Add
`--output` followed by a new external ZIP path after independent review.
Run the portable packaging tools from the resulting corresponding-source
directory. Its [build guide](../tools/source-layout/BUILD.md) and
[allowlisted portable files](../tools/PORTABLE-FILES.txt) describe the
reviewed release layout in full. They are also embedded in the corresponding-source
archive; the repository guide is not a replacement for that archive's instructions.

For a new release, review the exact source inventory and regenerate its
SHA-256 manifest from reviewed release inputs before exporting. A changed
source must fail validation until its inventory is reviewed; do not generate
a manifest just to silence an unexplained mismatch. Published tags and archived
release manifests remain immutable historical records.

## Portable build and update contract

The installed filenames stay `WaveBar.exe`, `Update.exe` and `Uninstall.exe`.
Build from a new, empty staging directory, preserving the specific release's
`Docs/`, `Resources/`, and `Source/` layout. The updater, uninstaller and
signature verification use the same reviewed public key and resources.
The corresponding-source archive and dependency-source archive remain available
with each release. Follow the [archive build guide](../tools/source-layout/BUILD.md)
for exact versioned asset names, verification, key matching and detached
signatures. Never use a fixture key or include personal data in a release.
No staging or verification command uploads anything to GitHub.
