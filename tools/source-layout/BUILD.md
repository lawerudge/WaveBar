# Building portable WaveBar 1.2.1 for Windows x64

These instructions apply to WaveBar 1.2.1. This is a local development candidate, not an official release. See [published releases](https://github.com/lawerudge/WaveBar/releases) for signed distributions. Keep QA builds, caches and evidence outside the source tree. Rebuild and independently review the allowlisted source inventory before packaging; a previous release manifest is not a 1.2.1 release receipt.

The distribution contains the application (`WaveBar.exe`), the standalone updater (`Update.exe`), the standalone uninstaller (`Uninstall.exe`) and their corresponding source. There is no Setup program. `App/maintenance` contains shared provisioning code and historical packaging tools; it is not the source of the portable uninstaller.

## Application

On Windows x64, with the stable Rust GNU toolchain, LLVM-MinGW (including windres), system DWM/UxTheme import libraries and the Windows .NET Framework C# compiler for the embedded translation helper:

```powershell
cd App
cargo build --release --locked --bin WaveBar
```

Use `--offline` only if the locked dependencies are already cached. Cargo uses opt-level 3, LTO and a single codegen unit. Windows SDK and the stable MSVC Rust toolchain are an alternative build environment. A zero patch is omitted from display labels; a nonzero patch remains visible (e.g. 1.2.1). Windows numeric file/product versions keep all three components, plus a trailing zero. The released filename is `WaveBar.exe`; do not rename it to include the version. Compiler and linker versions and embedded timestamps can change a rebuilt executable's digest.

## Portable packaging order

Build in a **new, empty** local staging directory, never in an installed copy or a folder of unrelated files. No signing private key belongs in this source or the release. The application and helper must contain the same independently verified **public** update key. A rebuild with another key is a different trust domain; it cannot safely update an official installation.

1. Prepare the corresponding source ZIP (including updater and uninstaller source), official legal notices, resources, and application. Run `python pack-source.py --output C:\path\to\clean\WaveBar-1.2.1\Source\WaveBar-1.2.1-Source.zip` from the clean corresponding-source tree. Omitting `--output` validates without writing. The tool requires the entire tree to match its reviewed SHA-256 manifest and refuses to overwrite an existing ZIP.
2. Build the matching updater with the same checked-in public key, app icon and Rubik font used by the application. In Windows PowerShell, from the extracted source directory:

   ~~~~powershell
   .\Updater\Build-Helper.ps1 -PublicKey '.\App\src\updater_release\public64.bin' -UiResourcesDir '.\App\res' -Output 'C:\path\to\clean\WaveBar-1.2.1\Update.exe'
   ~~~~

   The destination must not exist. Do not select fixture mode for release builds. Place the resulting updater beside the application.
3. Populate every path in `PORTABLE-FILES.txt`, including the six exact original runtime notices from `App/runtime-notices/` copied byte-for-byte to `Docs/Licenses/English/runtime-notices/`, then run in Windows PowerShell from the extracted source directory:

   ```powershell
   .\Uninstaller\Build-PortableUninstall.ps1 -PackageRoot 'C:\path\to\clean\WaveBar-1.2.1' -ReleaseList '.\PORTABLE-FILES.txt'
   ```

   The standalone uninstaller embeds the SHA-256 and length of each listed file. Its own executable and the later signed receipt are not members of this embedded catalog. The two receipt files are removed only if the publisher signature, full embedded catalog and this exact uninstaller all match; invalid or foreign files are retained. Do not manually add personal files, generated browser folders, caches, downloaded models, settings, or developer tools.
4. Sign the installation receipt (`WaveBar-Installed.json` and detached `WaveBar-Installed.sig`). The receipt lists the shipped payload **including Uninstall.exe**; it excludes itself and its signature. An install without a verifiable receipt is not an authenticated source for an in-place update.
5. Produce `WaveBar-1.2.1-Portable.zip` with exactly one top-level directory `WaveBar-1.2.1/`. For later releases, use major.minor for a zero patch and major.minor.patch for a nonzero patch. Manifest paths are relative to the application folder, not the ZIP wrapper.
6. Generate and sign `WaveBar-Update.json` / `WaveBar-Update.sig`, binding the exact version, ZIP, byte count, SHA-256 and complete managed inventory (including the inner receipt and signature). Generate human-readable `SHA256SUMS.txt` after the final artifacts exist.
7. Verify both detached signatures against the pinned publisher public key, all hashes and paths, and the complete archive using the updater's own verification code. Test another-version-to-candidate on disposable copies only. Never publish a QA signing key, synthetic release, provisional source list, or unsigned update as a production release.

The publisher's release-manifest signature is **not** Authenticode. The license for WaveBar is in `App/LICENSE` (GPL-3.0-or-later). Third-party works and marks retain their own terms.


## Unsigned inputs and verification

Run the following on Windows. The packaging tool takes no private-key parameter and does not sign, publish, or modify any installed copy. Use separate, non-nested stage and output directories. The public file is 64 raw bytes (P-256 X || Y); every production verifier must agree on its fingerprint. Do not select a test public key.

~~~~powershell
$stage = 'C:\path\to\package-stage\WaveBar-1.2.1'
$out = 'C:\path\to\release-output'
$pub = 'C:\path\to\WaveBar-Update-P256.pub'
python .\ReleaseTools\prepare-portable.py inner --stage $stage --output $out --version 1.2.1
~~~~

1. First use Windows PowerShell 5.1 to run `ReleaseTools/Verify-PortableBinaries.ps1 -Stage $stage -Version 1.2.1`. This checks the Windows version, stable executable, embedded publisher keys, updater logo/font, and every entry of the embedded uninstaller catalog without launching any staged program. Run the same packaging command with `check-inner` in place of `inner`. It rechecks the clean staged files and prints the digest of the unsigned exact receipt without writing. Independently validate the inputs and approve signing the **exact bytes** of staging's **WaveBar-Installed.json**. Store the resulting detached 64-byte raw ECDSA P-256/SHA-256 (r || s) signature as **WaveBar-Installed.sig** beside it. Do not reserialize or change even a newline.
2. Run the next step; it must verify the inner signature using the pinned public key before writing the immutable ZIP and unsigned outer manifest.

~~~~powershell
python .\ReleaseTools\prepare-portable.py outer --stage $stage --output $out --version 1.2.1 --public-key $pub
~~~~

Set `$reviewedDependencySha256` to the independently reviewed 64-hex digest for the matching 1.2.1 dependency archive; do not reuse an old release hash without verifying the exact package list and archive. Without it, stop before the verify step.

3. Run the same command with `check-outer` in place of `outer`. It verifies the inner signature, every ZIP member and the exact bytes of the outer manifest without writing. After the same independent review and approval, sign the exact bytes of **release-output/WaveBar-Update.json**. Put the detached **WaveBar-Update.sig** beside it. Finally:

~~~~powershell
python .\ReleaseTools\prepare-portable.py verify --stage $stage --output $out --version 1.2.1 --public-key $pub --dependency-sources 'C:\path\to\reviewed\WaveBar-1.2.1-Windows-Crate-Sources.zip' --dependency-sha256 $reviewedDependencySha256
~~~~

A successful final check is required, not just successful ZIP creation. It compares every member of the ZIP with its signed record, validates both signatures, and supplies the matching separate source ZIP and SHA256SUMS.txt. The six release assets are the portable ZIP, corresponding-source ZIP, WaveBar-1.2.1-Windows-Crate-Sources.zip, SHA256SUMS.txt, WaveBar-Update.json and WaveBar-Update.sig. The extra source-only asset is outside portable staging and the signed updater inventory; retain it with equivalent no-charge access on the same release page. Final public verification must supply `--dependency-sources` and `--dependency-sha256` (reviewed digest), not the legacy five-asset verify command alone. The two installation-receipt files belong inside the portable ZIP. A manual source rebuild is not an official release unless the publisher signs it. No test-key artifact or private test fixture belongs in the release.

## Migration and shared state

Version 1.0 can notify users about a newer public stable version and open its release page. It does not contain this update helper. To migrate from 1.0, use a fresh folder and explicitly reselect browser integration and autostart as needed. Do not relocate existing browser-host or Run entries, erase the old version or move local models without the user's action. A 1.1+ update operates in place, keeping the application path, local state and non-release files intact. Existing browser extension version identifiers and the current-user application/settings identity are independent of the desktop release version.

## Native runtime notices and Windows dependency source

Historical baseline: for the published 1.1 Windows R2 build, `WaveBar-1.1-Windows-Crate-Sources.zip` contains all 67 exact .crate sources from Cargo compiler-artifact records, matched to Cargo.lock. Verify the final integrated production build package set against INDEX.json and every digest before public distribution. Copy the six original `App/runtime-notices/` files unchanged into portability's `Docs/Licenses/English/runtime-notices/` directory. Rebuild updater and uninstaller from the reviewed source and the pinned public update key; the embedded uninstaller catalog must be regenerated from updated PORTABLE-FILES.txt and exact rebuilt staged files, including the new source ZIP. Generate a fresh unsigned inner inventory, obtain signature approval only after all inputs are final, build/verify the final outer inventory, then use the reviewed dependency archive in final verification:

~~~~powershell
python .\ReleaseTools\prepare-portable.py verify --stage $stage --output $out --version 1.2.1 --public-key $pub --dependency-sources 'C:\path\to\reviewed\WaveBar-1.2.1-Windows-Crate-Sources.zip' --dependency-sha256 $reviewedDependencySha256
~~~~

The dependency-source archive is independently hashed into SHA256SUMS.txt as an adjacent source-only asset, never installed or included in the signed update payload. Do not copy it into portable staging. The publisher must maintain equivalent no-charge source access under GPLv3 section 6(d), see https://www.gnu.org/licenses/gpl-3.0.html#section6. See `App/WaveBar-1.0-Licensing-and-Attribution.en.md` and original runtime notices for Rust standard library and MinGW-w64 details. Re-evaluate the exact sources and licences if the build inputs change.
