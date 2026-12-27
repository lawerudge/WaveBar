<p align="center">
  <strong>English</strong> · <a href="./README.ru.md">Русский</a> · <a href="./README.zh-CN.md">简体中文</a>
</p>

<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/assets/readme/hero-en-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="./docs/assets/readme/hero-en-light.webp">
  <img src="./docs/assets/readme/hero-en-dark.webp" width="100%" alt="WaveBar player card above synced taskbar lyrics. Every track has a colour.">
</picture></p>

<p align="center"><strong>Synced lyrics, translations and playback controls on the Windows taskbar.</strong></p>

<p align="center">
  <a href="https://github.com/lawerudge/WaveBar/releases"><strong>Releases</strong></a> · <a href="#wavebar-start">Quick start</a> · <a href="https://github.com/lawerudge/WaveBar/issues">Report a problem</a>
</p>

**Windows 10 / 11 x64** · Horizontal taskbar · Portable ZIP · Free to use · [GPL-3.0-or-later](./LICENSE)

## See WaveBar in action

<img src="./docs/assets/readme/guided-preview.webp" width="100%" alt="WaveBar player card above synced taskbar lyrics">

<sub>Fictional tracks, original artwork. An 18-second silent, looping preview.</sub>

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

Open this repository’s [**Releases**](https://github.com/lawerudge/WaveBar/releases) section. Once version 1.1 is published, under **Assets** choose **WaveBar-1.1-Portable.zip**. The files labelled **Source code** are for developers.

1. Save the ZIP and open PowerShell in the download folder. Compare the output below with the entry for that ZIP in the release’s `SHA256SUMS.txt`.

   ```powershell
   Get-FileHash -Algorithm SHA256 -LiteralPath '.\WaveBar-1.1-Portable.zip'
   ```

2. If the hashes differ, stop. The Windows executables are not Authenticode-signed, so Windows may show a warning. A matching hash checks file integrity but does not verify the publisher. Signed update manifests use a separate publisher key. Keep Windows security protections enabled.
3. Wait for any language downloads to finish, then close any running copy of WaveBar. Extract the **whole ZIP** to a new folder you can write to.
4. Run `WaveBar.exe`, play a song in a compatible player and open settings from the system tray icon. Keep the extracted files together.

**Updates.** WaveBar checks [GitHub Releases](https://github.com/lawerudge/WaveBar/releases) in the background when it starts. To check now, click the version card above Feedback. If a newer stable release is available with valid signed update metadata and a matching installation receipt, review its version, download size and notes. Confirm **Update and restart** to download and install it. A check alone never replaces files. To move from 1.0 to 1.1, download the full ZIP and extract it into a new folder.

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

To migrate from 1.0, close WaveBar and extract the complete 1.1 ZIP into a new folder. Reconfigure browser integration and autostart if the path changed. Your old folder is not deleted. From a verified official 1.1 installation, an approved signed update keeps the existing path and preserves local models and personal files. To remove it, close the app and run `Uninstall.exe` from its folder. Downloaded models and shared personal settings are kept by default. Some settings and caches live outside the portable folder.

</details>

## Source and feedback

[Build from source](./BUILD.md) · [Changelog](./CHANGELOG.md) · [Licence](./LICENSE) · [Third-party notices](./legal/English/README.md)

The portable ZIP includes the application, updater and removal-tool source in `Source/WaveBar-1.1-Source.zip`. The matching release also provides `WaveBar-1.1-Source.zip` and `WaveBar-1.1-Windows-Crate-Sources.zip` (67 exact Windows Cargo packages) separately with equivalent access at no charge; those source-only downloads are not needed to run WaveBar. WaveBar is distributed under GPL-3.0-or-later. The widget placement technique and parts of its design draw on [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor) by ferloom. Fonts, libraries and models have their own terms. Player marks remain the property of their respective holders, are excluded from the WaveBar source licence and identify the associated players. No affiliation, endorsement or additional permission is asserted. Access to lyrics does not itself confer rights to reproduce, translate or broadcast them. See [OBS](./docs/obs.md).

[Report a bug](https://github.com/lawerudge/WaveBar/issues) with your Windows and WaveBar versions, player and steps to reproduce. Remove personal information and private OBS links first. If WaveBar earns a spot on your taskbar, consider giving it a star.
