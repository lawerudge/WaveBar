# Troubleshooting

[Back to WaveBar](../README.md)

## No lyrics
Confirm the player is active and title/artist information is correct. Retry lookup from the playback card. Some tracks have no suitable online lyrics; importing an LRC or SRT file is optional.

## Word Sync unavailable
Individual word timestamps may not exist. Use line display or estimated word timing where available. See [lyrics and translation](translation.md).

## No translation
Check the selected language and download the required model. Ensure Microsoft Visual C++ Runtime x64 is installed. If local translation is unavailable, the optional network fallback is available only with consent. Imported local lyric files do not use automatic translation.

## Browser player not recognised
Check that WaveBar Music is enabled for the correct site. Reload the music tab and start playback. Check browser permissions and the Windows media session. For Firefox, the temporary add-on may need to be loaded again after a restart. [Browser setup](browser-extension.md).

## Playback controls unavailable
The active player has to expose the requested command through its media session. Smart Shuffle is not universal; not all players support a third state.

## Widget missing in a game or OBS
Prefer borderless fullscreen in games. Use Ctrl + Alt to drag the widget. For OBS, verify the local link, browser-source dimensions and output switch. [OBS setup](obs.md).

## Uninstall or update blocked

**Update cannot be prepared in a deeply nested folder.** The Windows updater checks the future staging, backup and recovery paths before it replaces any release file. If the path is too long, the update is stopped without replacing the installed files. A verified unused download is removed; the small verified transaction records are cleaned on a subsequent normal launch or retry. Unverified or conflicting files are kept. Close WaveBar and use a complete official portable package in a short writable local path, for example D:\WaveBar. Keep the existing folder and your personal files; re-enable browser integration and autostart if the application path changes. If an update was already interrupted, do not move or delete the recovery folder; follow the recovery instructions below.

**An update was interrupted and WaveBar.exe is missing or will not start.** Close any WaveBar windows normally. Open the **original WaveBar installation folder** in Explorer and double-click the **Update.exe next to README.md and Uninstall.exe**, not a copy under `.wavebar-update` or in Downloads. Run it as your normal Windows user, not as administrator. With one interrupted update it can verify the saved transaction and recover the last intact version. When recovery has finished, start `WaveBar.exe` again. This is crash recovery, not a way to choose an older release. If recovery cannot verify the transaction, leave the folder and recovery data intact. Do not copy individual EXEs into it or delete the journal. Keep the old folder and extract a fresh official portable ZIP to a different folder if needed.

Close WaveBar and its related windows normally. Do not delete unknown files blindly. See [Installation](installation.md).

When the [GitHub issue tracker](https://github.com/lawerudge/WaveBar/issues) is available, include the WaveBar version, Windows version, player, relevant setting and steps to reproduce. Do not post private media history, local OBS links, personal paths, or credentials.
