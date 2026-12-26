# WaveBar 1.0 corresponding source (portable)

`App/` contains the exact application source used to compile this release, excluding only the private operator instructions. It contains the original app-side maintenance source and embedded provisioning resources; historical maintenance packaging scripts are not the standalone tool shipped with this portable release. No Setup.exe or Setup application source is included.

To build the application on Windows x64, install the Rust stable MSVC toolchain and Visual Studio C++ Build Tools with Windows SDK. From `App`, run `cargo build --release --locked` (Cargo.lock pins the dependencies; the Cargo profile uses opt-level 3, LTO and one codegen unit). Build dependencies may need to be obtained from their publishers. Copy the produced WaveBar.exe into a clean portable release folder as `WaveBar-1.0.exe`. The shipped application SHA-256 is 3dc1e1335da49a0bd154b1729fe4dce3afa0c4c040aa8f20ec167e76bf073f13; linker timestamps can differ on rebuild.

`Uninstaller/` contains the exact standalone Uninstall source, native UI, localization and provisioning resources. It is the authoritative removal-tool source for this release. Using Windows PowerShell, from the extracted source directory run:

```powershell
.\Uninstaller\Build-PortableUninstall.ps1 -PackageRoot 'C:\path\to\clean\WaveBar-1.0' -ReleaseList '.\PORTABLE-FILES.txt'
```

The listed files must be present in the clean portable folder, including this source ZIP. The script compiles the helper with a fresh SHA-256 catalog of those files and does not install or remove anything. Never point it at a folder containing unrelated personal files. `PORTABLE-FILES.txt` lists package paths, not a hardcoded hash catalog, so rebuilt binaries are matched to their own release. The shipped helper itself is excluded from that catalog because it cannot remove an executing executable.

The source files and legal texts are provided unchanged where applicable; see `App/LICENSE` (GPL-3.0-or-later) and the original third-party licensing notices and embedded resource manifests.
