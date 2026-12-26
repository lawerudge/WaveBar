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
Close WaveBar and its related windows normally. Do not delete unknown files blindly. See [Installation](installation.md).

In a [bug report](https://github.com/lawerudge/WaveBar/issues), include the WaveBar version, Windows version, player, relevant setting and steps to reproduce. Do not post private media history, local OBS links, personal paths, or credentials.
