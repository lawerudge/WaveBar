# WaveBar bundled fonts

WaveBar registers thirteen font families privately in its own process. It leaves the Windows font library unchanged.
The first six families are from the Google Fonts revision recorded in manifest.json.
The additional families are [Monocraft](https://github.com/IdreesInc/Monocraft),
[Pixelify Sans](https://github.com/google/fonts/tree/main/ofl/pixelifysans),
[Geologica](https://github.com/google/fonts/tree/main/ofl/geologica) (Regular and Bold)
and [Russo One](https://github.com/google/fonts/tree/main/ofl/russoone).
Each folder contains the original font and its SIL Open Font License 1.1 notice.
See the source URL and SHA-256 digest for each file in manifest.json.

Lyric choices added without replacing any saved family:
- **Lora** (ID 32): book-style serif, Regular through Bold in one variable font.
- **Cuprum** (ID 33): a narrow sans for long lines, Regular through Bold in one variable font.
- **IBM Plex Mono** (ID 34): a non-pixel monospace, separate Regular and Bold files.

All three cover Cyrillic and Latin; Japanese/Chinese use the same available Windows
text fallback as other WaveBar fonts, not a downloaded language pack. Only the four
upright TTFs are embedded (569,884 bytes in total); no network or Windows installation
is required. They are original, unmodified Google Fonts files from the pinned revision
in the manifest, with per-file SHA-256 and Git blob identifiers. The original OFL files
are included in each source folder and in the app's font-license text.
