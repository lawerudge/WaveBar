# Changelog

## WaveBar 1.2.1

### Bug fixes and minor update

- Added text gradients with ready-made presets and custom two-colour settings.
- Update history can now be viewed offline in Settings.
- Fixed WaveBar display in some games and improved fullscreen window detection.
- Improved track switching and shuffle handling (shuffle issues are partially fixed).
- Improved word synchronisation and WordSync version selection.
- Optimised the code and reduced unnecessary background activity.
- Improved updates: files are replaced in the same folder, preserving settings and existing shortcuts.

[English](release-notes/1.2.1/README.en.md) · [Русский](release-notes/1.2.1/README.ru.md) · [简体中文](release-notes/1.2.1/README.zh-CN.md) · [Polski](release-notes/1.2.1/README.pl.md) · [Українська](release-notes/1.2.1/README.uk.md) · [Deutsch](release-notes/1.2.1/README.de.md) · [Español](release-notes/1.2.1/README.es.md) · [Français](release-notes/1.2.1/README.fr.md)

## WaveBar 1.2

- **Playback progress.** Track changes discard stale playback positions and protect seeking from out-of-order observations. The displayed progress stays responsive to the active media session.
- **Shuffle.** Better synchronization with the active player and protection against duplicate or stale toggle requests.
- **Artwork.** Keep the last valid cover while a new track’s cover is loading; transition directly to the new artwork with a 160 ms crossfade. Use the existing neutral music-note fallback only when no cover is available.
- **Player card.** Retain the original cover size, center Play/Pause over the language selector, align the optional control columns and keep the playback controls stable when Shuffle or Copy is hidden. When Sync is shown and the translation button is absent, Sync occupies the right slot.
- **Animation rate.** Keep Auto (monitor), 60, 144, 240 and 360 FPS. Existing removed rate settings migrate to Auto. Manual rates are independent of monitor refresh; actual achieved rates depend on the machine. Reduce eligible idle work only after ten minutes with the card closed, without reducing visual quality of the taskbar text and artwork.
- **Effects.** More varied independent particle paths, denser optional snow, snow accumulation and pointer sweep across all three artwork shapes.
- **Fullscreen.** More specific fullscreen-window detection distinguishes browser video from game surfaces. Exclusive fullscreen support still varies by game and display mode.
- **Karaoke.** Keep completed underlining and its layout until the active lyric line changes, avoiding a vertical jump as the underline finishes.
- **Efficiency and compatibility.** Release retired private font family names, avoid unnecessary video scans and prevent stale browser disconnections from replacing newer session state.

See [installation](installation.md), [configuration](configuration.md) and [troubleshooting](troubleshooting.md).

## WaveBar 1.1

- **Distribution.** Original Rust and MinGW-w64 runtime notices accompany the portable build and corresponding source. A separate Windows Cargo source archive is provided for all 67 exact registry dependency packages in the reviewed build.
- **Portable app.** Stable executable name `WaveBar.exe`, standalone `Update.exe` and `Uninstall.exe`. No Setup program. The 1.0-to-1.1 migration is manual into a separate folder.
- **Updates.** Background check and manual version-card check; review version, size and notes, then explicitly confirm download and restart. In-place updates require matching signed manifests and validated official release files, preserve personal files and local models, and support interrupted-update recovery.
- **OBS.** A session-only rights warning gates lyric display; cancellation leaves only track metadata. Matching local LRC/SRT takes precedence; otherwise the connected OBS viewer may request matching timed LRCLIB lyrics if enabled. No other online lyric provider, online translation or queue teaser is used in OBS. Desktop sources are unchanged. This does not grant broadcast rights.
- **Placement.** The compact OBS warning is anchored to its owner window's monitor. The OBS fallback uses track metadata when no suitable lyrics are available.
- **Privacy.** The optional independent OBS LRCLIB request sends track metadata. The update check does not send listening data or profile contents; the portable ZIP is downloaded only with user approval.

See [installation](installation.md), [OBS](obs.md), and [privacy](privacy.md).

## WaveBar 1.0

### Changes in the current portable package

- **Start with Windows.** The switch updates the current user's startup entry immediately, without waiting for Apply. WaveBar asks before replacing another copy's entry and does not override a disable decision made in Windows.
- **Browser setup.** The guide and its companion tab stay paired whether the guide or the helper tab opens first. If WaveBar cannot identify its tabs or the user moves away, it leaves the current tab alone.
- **Firefox.** The WaveBar Music extension reports version 1.0 in Firefox. Chromium keeps its existing internal extension version. The uninstaller recognizes the updated Firefox manifest as well as known older ones.
- **Updates.** WaveBar checks its official GitHub release page in the background when it starts. Click the version card above Feedback to check again or to open a newer stable release. Updates are never downloaded or installed automatically.
- **Profile list.** Adjacent divider lines no longer protrude past the rounded highlight of a selected or hovered profile.
- **Fonts and presets.** Imported WaveBar fonts and personal presets share the same remove button. Its × turns slightly red only when the pointer is directly over it. Keyboard focus keeps its regular color. Built-in items do not show a remove button. Removing an imported font asks for confirmation and leaves its original file untouched.
- **Dropdown lists.** Font and profile lists use a narrower scrollbar gutter and less padding at the ends of the track.

### Earlier changes in 1.0

- Show timed lyrics on a horizontal Windows taskbar. Follow by line or highlight words when timing information is available.
- Read a translation alongside the original. Download local models on demand or import an LRC or SRT file.
- Open the playback card on hover to control compatible desktop players and connected browser tabs.
- Set up profiles, cover colours and fonts. Configure the widget and player card separately.
- Share the visual widget with OBS through a local Browser source.
- Run the app from an extracted portable ZIP. The separate removal tool keeps shared personal data and downloaded models by default.

See the [portable guide](installation.md) and [privacy details](privacy.md).

#### Previous update check

- Opening settings checks the latest public stable release in lawerudge/WaveBar. A new sidebar notice opens its version-specific GitHub page. Manual checks remain available in Application.
