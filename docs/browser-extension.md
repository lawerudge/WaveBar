# WaveBar Music browser extension

[Back to WaveBar](../README.md)

The portable WaveBar archive does not automatically install a browser extension. After you launch WaveBar, open Connections, select your browser and open the WaveBar Music setup guide. Watch the local video at the beginning of the guide. It does not open the browser's extension manager automatically.

1. Use the explicit Extensions action when available to open the selected browser's extension page separately. Some browsers block internal browser links from local HTML; if it does not open, navigate to the browser's extension manager yourself using the guide.
2. Follow the guide to allow unpacked or temporary extensions and enable developer mode where required.
3. Click Copy path in WaveBar and explicitly choose the browser to copy the prepared extension folder (Chromium-based browsers) or manifest file (Firefox). The copied path points to the prepared folder or manifest beside the running WaveBar executable. Cancelling leaves the clipboard unchanged; copying does not change host binding. Open the browser's own file/folder picker and select it; review the requested permissions.
4. Reload the tab where music is playing.

WaveBar does not enable developer mode, approve browser permissions, or operate the extension file picker automatically.

## Browser requirements

- Chromium-based browsers: use the unpacked WaveBar Music extension when requested (the `Browser` folder prepared by the app). Open the browser's Extensions manager and use its Load unpacked command. Browser policy may require enabling developer mode or approving installation manually.
- Firefox 128+: the current temporary add-on uses the app's `Browser-Firefox/manifest.json`; Firefox may require reloading after a restart.

WaveBar cannot bypass browser security policies. Review the permissions and confirm them in the browser.

## Supported websites

Spotify, Yandex Music, Apple Music, VK Music, YouTube Music, SoundCloud, Deezer, TIDAL, Qobuz, Amazon Music, QQ Music, NetEase Cloud Music, LINE Music and Zvuk are recognition targets. YouTube videos and VK Video are excluded. QQ Music and NetEase Cloud Music are experimental web targets; their desktop clients are not currently supported. Other HTTPS music sites can require explicit access and may not provide compatible media information.

An active Windows media session and matching tab metadata are required. Browser volume adjustments may affect other tabs.

[Privacy and permissions](privacy.md) · [Troubleshooting](troubleshooting.md)
