<p align="center">
  <strong>English</strong> · <a href="./README.ru.md">Русский</a> · <a href="./README.zh-CN.md">简体中文</a>
</p>

<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/assets/readme/hero-en-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="./docs/assets/readme/hero-en-light.webp">
  <img src="./docs/assets/readme/hero-en-dark.webp" width="100%" alt="WaveBar player card above synced taskbar lyrics. Every track has a colour.">
</picture></p>

<p align="center"><strong>Synced lyrics, translations and playback controls on the Windows taskbar.</strong></p>

**WaveBar 1.2 · Latest stable release**

<p align="center"><strong><a href="https://github.com/lawerudge/WaveBar/releases/download/v1.2.0/WaveBar-1.2-Portable.zip">Download WaveBar 1.2 for Windows (portable)</a></strong></p>

<p align="center">
  <a href="https://github.com/lawerudge/WaveBar/releases">All releases</a> · <a href="#wavebar-start">Quick start</a> · <a href="https://github.com/lawerudge/WaveBar/issues">Report a problem</a>
</p>

**Windows 10 / 11 x64** · Horizontal taskbar · Portable ZIP · Free to use · [GPL-3.0-or-later](./LICENSE)

## What’s new in WaveBar 1.2

- More responsive playback progress with stale positions discarded when tracks change.
- Smooth album-art changes, centered playback controls and aligned Sync and translation buttons.
- Auto, 60, 144, 240 and 360 FPS options, more natural particles, and steadier karaoke highlighting.
- Better fullscreen detection, shuffle synchronization, browser-session handling and imported-font memory use.

1.1 users can check for the signed 1.2 update from the version card in WaveBar.

## See WaveBar in action

<img src="./docs/assets/readme/guided-preview.webp" width="100%" alt="WaveBar player card above synced taskbar lyrics">

<sub>Fictional tracks, original artwork. A 20-second silent, looping preview.</sub>

[Watch the silent MP4](./docs/assets/readme/guided-preview.mp4)

## From artwork to lyrics

<table>
<tr><td width="46%"><img src="./docs/assets/readme/track-1.webp" width="100%" alt="Colours from the cover"></td><td width="54%"><sub>Track 01</sub><h3>Colours from the cover</h3><p>Match the widget’s accent to the artwork, or keep a colour of your own.</p></td></tr>
<tr><td width="54%"><sub>Track 02</sub><h3>Karaoke that follows each word</h3><p>Word Sync highlights words when their timestamps are available. With line timings only, follow the current line or use estimated word timing.</p></td><td width="46%"><img src="./docs/assets/readme/track-2.webp" width="100%" alt="Karaoke that follows each word"></td></tr>
<tr><td width="46%"><img src="./docs/assets/readme/track-3.webp" width="100%" alt="Lyrics in two languages"></td><td width="54%"><sub>Track 03</sub><h3>Lyrics in two languages</h3><p>Read a translation under the original. Local translation needs a separate model download and Microsoft Visual C++ Runtime x64.</p></td></tr>
<tr><td width="54%"><sub>Track 04</sub><h3>Profiles for different screens</h3><p>Save a font, cover shape and widget width as a profile. Choose from 13 built-in fonts or import your own.</p></td><td width="46%"><img src="./docs/assets/readme/track-4.webp" width="100%" alt="Profiles for different screens"></td></tr>
<tr><td width="46%"><img src="./docs/assets/readme/track-5.webp" width="100%" alt="Playback at your fingertips"></td><td width="54%"><sub>Track 05</sub><h3>Playback at your fingertips</h3><p>Hover to open the player card. Pause, skip or adjust the volume without switching windows. Available controls depend on the player.</p></td></tr>
<tr><td width="54%"><sub>Track 06</sub><h3>Lyrics in games and streams</h3><p>Use a borderless window for games; exclusive fullscreen support varies. OBS can show just the visual widget, without audio. Lyrics require a per-session acknowledgement and rights to broadcast the material.</p></td><td width="46%"><img src="./docs/assets/readme/track-6.webp" width="100%" alt="Lyrics in games and streams"></td></tr>
</table>

## Widget gallery

<table>
<tr><td width="50%"><img src="./docs/assets/readme/look-1.webp" width="100%" alt="Snow"><br><strong>Snow</strong><br><sub>Circle · Lora</sub></td><td width="50%"><img src="./docs/assets/readme/look-2.webp" width="100%" alt="Pixel type"><br><strong>Pixel type</strong><br><sub>Square · Pixelify Sans · Equalizer</sub></td></tr>
<tr><td width="50%"><img src="./docs/assets/readme/look-3.webp" width="100%" alt="Halloween"><br><strong>Halloween</strong><br><sub>Square · Russo One</sub></td><td width="50%"><img src="./docs/assets/readme/look-4.webp" width="100%" alt="Karaoke"><br><strong>Karaoke</strong><br><sub>Rounded square · Rubik · Equalizer</sub></td></tr>
<tr><td width="50%"><img src="./docs/assets/readme/look-5.webp" width="100%" alt="Northern lights"><br><strong>Northern lights</strong><br><sub>Circle · Cuprum</sub></td><td width="50%"><img src="./docs/assets/readme/look-6.webp" width="100%" alt="One word · light"><br><strong>One word · light</strong><br><sub>Rounded square · Rubik</sub></td></tr>
</table>

## Taskbar placement

Choose the edge that fits your desktop.

<table><tr><td width="50%"><img src="./docs/assets/readme/edge-1.webp" width="100%" alt="Left edge"><br><strong>Left edge</strong></td><td width="50%"><img src="./docs/assets/readme/edge-2.webp" width="100%" alt="Right edge"><br><strong>Right edge</strong></td></tr></table>

## Supported players

Browser players need the WaveBar Music extension. Depending on your player, you can use desktop apps such as Spotify or Apple Music, or supported websites such as YouTube Music. QQ Music and NetEase Cloud Music support is experimental and limited to the web players.

[Browser setup](./docs/browser-extension.md) · [Translation](./docs/translation.md) · [OBS](./docs/obs.md) · [Privacy](./docs/privacy.md) · [Troubleshooting](./docs/troubleshooting.md)

<a name="wavebar-start"></a>

## Get started

1. [Download the portable ZIP](https://github.com/lawerudge/WaveBar/releases/download/v1.2.0/WaveBar-1.2-Portable.zip).
2. Extract **all files** to a new folder. If WaveBar is already running, let its downloads finish and close it first.
3. Open `WaveBar.exe`, play music in a compatible player and use the WaveBar icon in the system tray to open settings.

No installer is needed. Windows may show an unsigned publisher warning; download only from the official release and keep Windows protection enabled. [Download verification and detailed guide](./docs/installation.md).

**Updates.** WaveBar checks for updates automatically at startup. Click the version number above Feedback to check manually. A new stable version is installed only after signature verification and your confirmation. Upgrading from 1.0? Download and extract the complete 1.2 ZIP into a new folder.

## Common questions

<details>
<summary>How do I use a browser player?</summary>

Open Connections, choose your browser and follow the WaveBar Music guide. Review the extension permissions in your browser and reload the music tab.

</details>

<details>
<summary>What if no lyrics appear?</summary>

Check the song title and artist, then retry from the card. If you have timed lyrics, import an LRC or SRT file. Some tracks have no synced lyrics.

</details>

<details>
<summary>What leaves my PC?</summary>

Online lyrics searches can send the title, artist, album and duration to providers. After acknowledging the OBS notice, a connected OBS source may make a separate LRCLIB lookup using track metadata. Prepared local models run on your PC. If you enable the optional MyMemory fallback, it can receive untranslated excerpts of online lyrics and language codes. Imported local lyrics are excluded from that fallback.

</details>

<details>
<summary>Can I show lyrics in OBS?</summary>

OBS starts without lyrics until you acknowledge its warning for the current enabled session. A matching local LRC/SRT takes precedence; otherwise, an active OBS viewer may query LRCLIB when lyrics and online lookup are enabled. Other online sources and online translations are excluded from OBS, not the desktop widget. The acknowledgement does not grant broadcast rights. Use only material you are authorised to broadcast. [OBS guide](./docs/obs.md).

</details>

<details>
<summary>How do I update or remove WaveBar?</summary>

Verified official installations from 1.1 onward support in-place updates; local models and personal files are kept. If you move from 1.0, your old folder remains; reconnect the browser and autostart if the path changed. To uninstall, close WaveBar and run `Uninstall.exe` from its folder. Models and shared personal settings are kept by default; some settings and caches live outside the app folder. [Detailed guide](./docs/installation.md).

</details>

## Source and feedback

[Build from source](./BUILD.md) · [Changelog](./docs/CHANGELOG.md) · [Licence](./LICENSE) · [Third-party notices](./legal/English/README.md)

<details>
<summary>Repository map for developers</summary>

- [`App/`](./App/) — the Windows application and its Rust source, resources and tests.
- [`Updater/`](./Updater/) — the standalone update helper.
- [`Uninstaller/`](./Uninstaller/) — the standalone removal tool.
- [`ReleaseTools/`](./ReleaseTools/) — portable packaging and release verification tools.
- [`docs/`](./docs/) — user guides and version history.
- [`legal/`](./legal/) — licences and third-party notices.
- [`.github/`](./.github/) — issue templates, [contribution guidelines](./.github/CONTRIBUTING.md) and [security policy](./.github/SECURITY.md).

</details>

The portable ZIP includes the application, updater and removal-tool source in `Source/WaveBar-1.2-Source.zip`. The matching release also provides `WaveBar-1.2-Source.zip` and `WaveBar-1.2-Windows-Crate-Sources.zip` (67 exact Windows Cargo packages) separately with equivalent access at no charge; those source-only downloads are not needed to run WaveBar. WaveBar is distributed under GPL-3.0-or-later. The widget placement technique and parts of its design draw on [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor) by ferloom. Fonts, libraries and models have their own terms. Player marks remain the property of their respective holders, are excluded from the WaveBar source licence and identify the associated players. No affiliation, endorsement or additional permission is asserted. Access to lyrics does not itself confer rights to reproduce, translate or broadcast them. See [OBS](./docs/obs.md).

[Report a bug](https://github.com/lawerudge/WaveBar/issues) with your Windows and WaveBar versions, player and steps to reproduce. Remove personal information and private OBS links first. If WaveBar earns a spot on your taskbar, consider giving it a star.
