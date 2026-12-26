# OBS Studio integration

[Back to WaveBar](../README.md)

OBS Studio is optional. WaveBar can provide a visual lyric-widget source for a live stream or recording.

1. Open Connections in WaveBar.
2. Enable OBS output and apply the change.
3. Copy the local link displayed by WaveBar.
4. In OBS, add a Browser source with width 1000 and height 96.
5. Keep Local file disabled and paste the link in the URL field.

The source renders the widget only, without audio or the player control card. Keep its local link private and do not show it on stream. Position and scale the source in OBS as needed.

If nothing appears, first confirm WaveBar is running, the output is enabled and the URL is correct. Reload the OBS browser source if necessary.
