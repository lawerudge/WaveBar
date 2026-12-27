# OBS Studio integration

[Back to WaveBar](../README.md)

OBS Studio is optional. WaveBar provides a visual widget, not a music stream. Access to lyrics through LRCLIB or other providers does not give a blanket right to publish or broadcast them. Only use text you have written, text in the public domain where applicable, or material you have permission to broadcast.

1. Open **Connections** in WaveBar.
2. Enable OBS output and apply the change. Read the warning about lyrics rights and platform rules. **Understood** acknowledges the warning for this OBS session; it does not grant or certify any license. **Cancel**, Escape or closing the notice leaves OBS enabled without lyrics.
3. Copy the local link displayed by WaveBar. A session restored after restarting WaveBar starts without lyrics; using **Copy link** lets you acknowledge the warning for the new session.
4. In OBS, add a Browser source with width 1000 and height 96.
5. Keep Local file disabled and paste the link in the URL field.

After the warning is acknowledged, OBS can display a matching local LRC/SRT file from WaveBar’s local lyrics store. If no local file is available, a viewing OBS source can independently request timed lyrics from LRCLIB when lyrics display and online lookup are enabled. WaveBar checks recording metadata and discards stale results; other online providers, online translations and queue teaser text are not used in OBS. The local-only lyrics setting prevents these LRCLIB requests. If the warning is declined, or a suitable result is unavailable, OBS displays normal track metadata according to your widget settings. The ordinary desktop widget keeps its existing providers and behavior. The warning decision is only for the current enabled OBS session; restart WaveBar or turn OBS output off/on to make a new decision.

The source renders the widget only, without audio or the player control card. Keep its local link private and do not show it on stream. Position and scale the source in OBS as needed. If nothing appears, first confirm WaveBar is running, the output is enabled and the URL is correct. Reload the OBS browser source if necessary.

Spotify is intended for personal use; broadcasting music may violate its terms. Artwork, recordings, and other materials can have separate rights. The application cannot assess your license or grant broadcasting permission. LRCLIB's own terms distinguish its software/service from third-party lyrics: https://lrclib.net/terms .
