# WaveBar 1.0: licensing and attribution

English companion to the specifically identified license, attribution, model provenance and provider-rights passages in the original Russian WaveBar documentation. The full Russian documents remain available in the source archive or in the release documentation. This companion does not replace the original license texts or third-party terms, does not create new permissions, and is not a statement that every upstream right has been independently established.

## WaveBar source license and font attribution

From `README.md`, section “License” (original lines 616–621):

GPL-3.0-or-later; see LICENSE. The widget placement technique and part of the design are based on BatteryHub (ferloom). The fonts are supplied under their own SIL Open Font License 1.1 licenses. Sources and digests are listed in `res/fonts/manifest.json`.

The original English `res/fonts/README.md` and thirteen original OFL files are retained in the source archive. See `WaveBar-1.0-Font-Licenses.en.txt` for the aggregate font notices. The original English player-mark attribution is also provided as `WaveBar-1.0-Player-Icons-Notices.txt` (an unchanged copy of `res/player-icons/README.txt`). It identifies the Spotify and Yandex Music artwork, sources and trademark ownership; the marks remain owned by their respective holders and are not covered by the license for the WaveBar source code. No endorsement or new permission is asserted.

## Local translation and third-party components

From `README.md`, the “Free local translation” paragraph (original line 103):

**Free local translation.** WaveBar supports nine languages in both directions: Russian, English, Japanese, Ukrainian, Polish, German, Simplified Chinese, Spanish, and French. If a verified direct translation pair is available, it is used; if unavailable or unsuccessful, a route via English is used (for example, Japanese → English → French). This is machine translation, so figurative expressions and song meaning may be rendered inaccurately. During the first eligible lookup, WaveBar prepares the `translator-v2` working folder alongside `WaveBar.exe` itself: the built-in helper downloads the Python/CTranslate2/SentencePiece engine (about 51 MB) from pinned official sources and only the missing models for the required route. Size depends on the selected model; for the 16 base models it is about 82–120 MB per leg. Additional verified variants: direct JA→RU (about 289 MB, converted locally) and improved EN→ZH (about 71 MB); previously installed packages act as a fallback. Reusing a ready route does not require downloading it again. The size and stage of the download are shown in translation settings; free disk space as more languages are added. Size, pinned archive hash and data structure are checked, and ready models are published atomically. An internet connection is needed for the initial download; the song lyrics are not passed to the download helper. There is no need to install Python separately. If the application folder cannot be written to, extract WaveBar into a writable folder. The standard system Microsoft Visual C++ Runtime is required; if it is missing, the program reports an error without installing it silently. Official installer: https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/ . Prepared routes work locally without an API key or network; free network fallback sources may be used for other source languages. Do not remove readiness markers or model files; retain the license notices in the `translator-v2` folder. The old v3 `translator` pack is not overwritten. The public archive does not repack third-party binaries, but obtains them directly from their publishers. If required, model data are prepared safely in a separate temporary folder, without global installation. Further details: `MODEL-PROVENANCE.ru.md` (English companion: `WaveBar-1.0-Model-Provenance.en.md`).

From `README.md`, the separate network fallback paragraph (original line 107):

No account, email, key, manual environment-variable configuration, or website registration is needed for translation or lookup. Translation is enabled voluntarily in settings or in the card; to cancel preparation, turn translation off. The MyMemory network fallback can be disabled independently. Transmission of missing fragments of network-sourced text is possible only after separate consent. No account, email, or key is required; the network service receives a request from the device. The free service has a limited quota; on 429 or exhaustion of the quota the program waits for the period specified by the service and does not repeat requests that are known to be futile. [MyMemory documentation](https://mymemory.translated.net/doc/usagelimits.php). Data from local files are not sent. Further details on priorities: `TRANSLATION-PRIORITIES.ru.md`.

## Component terms and provider access

From `TRANSLATION-PRIORITIES.ru.md`, “Installation and use” (original lines 7–10, applicable excerpts):

- The user extracts WaveBar, launches the program, and voluntarily enables translation. Registration, email, an API key, manual installation of libraries, changing environment variables or IP, and changing system files or the registry for the translator are not required. Do not install global components silently.
- Local models and supporting files are downloaded from pinned, verified sources into a separate program folder on demand or in advance as part of a voluntarily selected compact pack of up to 500 MB or a full pack. Turning translation off cancels preparation. Verify size, SHA-256, safe paths, terms of use, and a successfully completed model test before publishing a readiness file.
- An ordinary user does not need paid services or acceptance of separate registration terms. Comply with component licenses and preserve attribution notices; terms governing song lyrics and their translations must be checked separately. Do not bypass authorization, limits, or provider rules.
- The public scenario does not include DeepL, personal LibreTranslate, Cloudflare, or NLLB-200. MyMemory is permitted only as a free network fallback after explicit consent; do not request an email or key or send local user files. Keep the local original and result separate, together with their provenance.

From the same document, “Song lyrics and Word Sync” (original lines 14–16):

1. LRCLIB is the first attempt, with priority for valid word timings.
2. Better Lyrics / TTML → QQ → Kugou are fallback sources when the previous source did not provide a usable result. Denial of uncached TTML access without a key means moving to the next source, not bypassing authorization.
3. NetEase is the last existing fallback for the Asian catalog. Do not reduce the availability of Asian lyrics without a permitted, verified alternative; its unofficial nature requires caution before public commercial distribution. Do not add unofficial bypass APIs.

These are the project’s documented behavior criteria, not claims that all external catalogs are available or that every machine translation is accurate. The original requirements document expressly states this limitation.

From `START-HERE.md`, the documentation and licensing bullet (original line 17):

Documentation and licenses are in Docs. The built-in model installer uses approved catalogs and original publisher notices. Connecting user services remains voluntary.

## Where to find the original texts

- `LICENSE`: unchanged GNU GPL version 3 text; the project's stated license is GPL-3.0-or-later.
- `WaveBar-1.0-Library-Licenses.en.txt`: English project header with the original Rust dependency and tool notice text retained byte-for-byte.
- `WaveBar-1.0-Font-Licenses.en.txt`: English project header with original aggregate OFL texts and attribution retained byte-for-byte. The individual original OFL files are in the source archive.
- `THIRD-PARTY-NOTICES.txt`: existing English offline translation-pack notice, unchanged.
- `MODEL-CATALOG.tsv`, `MODEL-CATALOG-QUALITY.tsv`, and `model-notices/`: existing English source records, pinned archives, notices and available original CC BY 4.0 license, unchanged. See `WaveBar-1.0-Model-Provenance.en.md` and the retained original `MODEL-PROVENANCE.ru.md` for the full documented provenance and its limits.
- `WaveBar-1.0-Player-Icons-Notices.txt`: unchanged English player-mark notice.

## Native runtime notices and corresponding source availability

The Windows executable contains compiled Rust standard-library code and MinGW-w64 runtime/startup code in addition to Cargo dependencies. These are not just source-build tools. The original, unmodified native-runtime notices are supplied separately. The Rust copyright inventory and Rust MIT/Apache texts cover Rust standard-library code; the MinGW-w64 runtime notice covers its linked runtime portions. The GCC Runtime Library Exception and LLVM exception are supplemental notices about compiler/runtime-generated components; their inclusion does not claim that the full GCC/LLVM toolchains, every library named in them, or any Windows SDK is redistributed. The Windows system libraries remain separate. See the accompanying six exact files.

- Rust compiler/standard library release 1.100.1, commit 20ddd01716a87c0fcf06ae4752d85a4abc15bcdf: https://github.com/rust-lang/rust/tree/20ddd01716a87c0fcf06ae4752d85a4abc15bcdf/library — exact source component from Rust's release manifest: https://static.rust-lang.org/dist/2026-11-27/rust-src-1.100.1.tar.xz (SHA-256 7fa2b6310c255785f6567c5745b38a7c75070703f777d0c8c53a867019b31128). Original notices: https://rust-lang.org/policies/licenses/.
- MinGW-w64 runtime notices: https://github.com/mingw-w64/mingw-w64/blob/master/COPYING.MinGW-w64-runtime.txt. Runtime toolchain release used: llvm-mingw 20261215, x86_64 msvcrt variant: https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215. Retain the matching upstream source/build recipe for that release; the upstream current branch is not a substitute for exact release source if exact corresponding source is required.
- Historical 1.1 R2 dependency-source inventory: WaveBar-1.1-Windows-Crate-Sources.zip (SHA-256 dcfacb1dadccf3b2aec2ad0678273648e662159ae4972b9e67e8f861edf8a4b3) contains the 67 exact original registry packages matched to the reviewed R2 production Windows compiler-artifact inventory and Cargo.lock. Each archive preserves its own notices and terms. Build-only dependencies are included out of caution; this is not a claim that every one of the 67 is statically linked at run time.

For corresponding source of the matching binary, the source ZIP (WaveBar-1.2.1-Source.zip) includes the application, updater, uninstaller, build scripts and original notices; the dependency supplement is a separate source-only release asset, not an installed file. Keep both alongside the binary on https://github.com/lawerudge/WaveBar/releases at equivalent no-charge access. See GNU GPLv3 sections 1 and 6(d): https://www.gnu.org/licenses/gpl-3.0.html#section6. The distributor must ensure continued corresponding-source availability as required; a lockfile or license inventory alone is not source. When changing the actual build, recheck its exact compiled registry set and native runtime source/notice obligations before publishing. The supplement is not downloaded by the application and is not included in the installed or signed update payload. None of these notices grants rights to third-party music, player trademarks, or provider data; their separate rights and terms remain unchanged.

Original runtime notices in this source tree:
- [Apache-2.0.txt](runtime-notices/Apache-2.0.txt)
- [GCC-Runtime-Library-Exception-3.1.txt](runtime-notices/GCC-Runtime-Library-Exception-3.1.txt)
- [LLVM-Exception.txt](runtime-notices/LLVM-Exception.txt)
- [MinGW-w64-Runtime.txt](runtime-notices/MinGW-w64-Runtime.txt)
- [Rust-MIT.txt](runtime-notices/Rust-MIT.txt)
- [Rust-Standard-Library-Copyright.html](runtime-notices/Rust-Standard-Library-Copyright.html)
