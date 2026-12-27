# Privacy and permissions

[Back to WaveBar](../README.md)

WaveBar does not collect listening statistics or send usage analytics. No WaveBar account or paid API key is required. The following network features are distinct from usage analytics.

## Data on your PC

Audio-signal analysis for visual effects runs in memory without microphone capture or audio recording. Prepared translation models operate locally.

Settings and appearance profiles use the current user's Windows registry, under `HKCU\Software\NowPlayingTaskbar`. Cached lyrics, covers and fonts are kept under `%LOCALAPPDATA%\WaveBar`. The prepared browser extension folders and manifest are beside the running executable; browser registration stays local. Downloaded translation models are stored in `translator-v2` beside the executable. The supplied standalone Uninstall tool preserves downloaded models and shared settings/profiles/fonts/lyrics by default; both optional removal boxes start unchecked. Shared-data removal requires separate confirmation and may affect other WaveBar versions. Deleting the extracted folder manually does not automatically erase shared settings, caches or operating-system registration. Portable is the distribution method, not a zero-footprint guarantee.

## Network features

- Online lyrics search sends relevant track metadata such as title, artist, album and duration to lyrics providers (including LRCLIB, Better Lyrics and NetEase as applicable). If Spotify queue lookup and online search are enabled, a next-track lookup may occur.
- Model downloads use internet connectivity.
- If separately authorised, the MyMemory online fallback can receive missing lyric fragments found online and language codes. Imported local files are excluded.

Online providers can also receive ordinary network metadata, including IP address and client information. The receiving providers operate under their own privacy policies and terms; WaveBar does not send telemetry to its own server. The default LRCLIB User-Agent is `WaveBar/1.0 (https://github.com/lawerudge/WaveBar)`; the existing override is preserved. This is application identification, not an account or a per-user identifier. Disable the relevant online features when you want to avoid these requests.

## Browser permissions

WaveBar Music reads playback information on allowed sites and communicates with a helper on your computer using native messaging. The extension uses site access, activeTab and scripting. The helper receives details such as the active domain, tab identifier, track title and artist. Additional HTTPS sites require permission.

## OBS output

The token-protected loopback OBS URL supplies the visual lyric widget, not audio. Do not share that URL publicly.

Promotional illustrations, if included, use fictional tracks without a music stream. GitHub handles repository and release traffic under its own terms. This document describes the application; it is not a claim that external services never process personal data.

## Update checks

WaveBar requests the latest public stable release from GitHub at https://api.github.com/repos/lawerudge/WaveBar/releases/latest in the background when the application starts. Opening settings can refresh the result after six hours; clicking the version card or choosing Application → Check for updates requests a manual check. Concurrent requests are combined. GitHub receives the request, IP address and the WaveBar update-check user agent. The request includes no credentials, listening data or profile information. WaveBar compares versions locally. On a newer stable release, the card can open its official release page in your default browser. WaveBar does not download or install application updates automatically.
