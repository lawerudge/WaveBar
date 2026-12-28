# Privacy and permissions

[Back to WaveBar](../README.md)

WaveBar does not collect listening statistics or send usage analytics. No WaveBar account or paid API key is required. The following network features are distinct from usage analytics.

## Data on your PC

Audio-signal analysis for visual effects runs in memory without microphone capture or audio recording. Prepared translation models operate locally.

Settings and appearance profiles use the current user's Windows registry, under `HKCU\Software\NowPlayingTaskbar`. Cached lyrics, covers and fonts are kept under `%LOCALAPPDATA%\WaveBar`. The prepared browser extension folders and manifest are beside the running executable; browser registration stays local. Downloaded translation models are stored in `translator-v2` beside the executable. The standalone removal tool preserves local models and personal settings and profiles by default; both cleanup options start unchecked. Deleting the extracted folder manually does not automatically erase shared settings, caches or operating-system registration. Portable is the distribution method, not a zero-footprint guarantee.

## Network features

- Online lyrics search sends relevant track metadata such as title, artist, album and duration to lyrics providers (including LRCLIB, Better Lyrics and NetEase as applicable). If Spotify queue lookup and online search are enabled, a next-track lookup may occur.
- Model downloads use internet connectivity.
- If separately authorised, the MyMemory online fallback can receive missing lyric fragments found online and language codes. Imported local files are excluded.

Online providers can also receive ordinary network metadata, including IP address and client information. The receiving providers operate under their own privacy policies and terms; WaveBar does not send telemetry to its own server. The default LRCLIB User-Agent is `WaveBar/1.2 (https://github.com/lawerudge/WaveBar)`; the existing override is preserved. This is application identification, not an account or a per-user identifier. Disable the relevant online features when you want to avoid these requests.

## Browser permissions

WaveBar Music reads playback information on allowed sites and communicates with a helper on your computer using native messaging. The extension uses site access, activeTab and scripting. The helper receives details such as the active domain, tab identifier, track title and artist. Additional HTTPS sites require permission.

## OBS output

OBS exports only visual pixels. After the user acknowledges the warning for the current enabled OBS session, a matching local lyric file can be displayed. If a viewer is connected, lyrics are enabled and local-only mode is off, OBS may make an additional independent LRCLIB timed-lyrics request using title, artist, album and duration. No other online provider, online translation or queue teaser is used in OBS. The warning choice is not saved and does not grant any rights. The ordinary desktop widget and its persisted preferences are not changed. The user must have the necessary rights to broadcast any text or artwork and follow the relevant service and platform rules. The local OBS link must be kept private.

Promotional illustrations, if included, use fictional tracks without a music stream. GitHub handles repository and release traffic under its own terms. This document describes the application; it is not a claim that external services never process personal data.

## Update checks

WaveBar checks for a newer stable release at https://api.github.com/repos/lawerudge/WaveBar/releases/latest. The check sends ordinary connection information, including the IP address and an application identifier, but not account credentials, listening data or profile contents. Release metadata and signatures may be retrieved to validate an offer. The portable ZIP is downloaded only after you confirm the update. GitHub handles release traffic under its own terms.
