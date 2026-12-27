# Frequently asked questions

[Back to WaveBar](../README.md)

<details>
<summary>Is WaveBar free, and does it run on Windows 10?</summary>

Yes, WaveBar is free with no subscription. The target platforms are Windows 10 and 11 (x64) with a horizontal taskbar; see the [portable guide](installation.md) for details.

</details>

<details>
<summary>How do I connect a browser?</summary>

Use the local guide under Connections, then choose your browser when copying the actual extension path. The browser's own permission and file-selection steps remain under your control. See [browser setup](browser-extension.md).

</details>

<details>
<summary>Why is Word Sync unavailable for some songs?</summary>

Word Sync needs timing information for individual words. With line timings only, WaveBar can follow whole lines or estimate when words begin.

</details>

<details>
<summary>Can I add a translation or my own lyrics?</summary>

Yes. Choose Translation or Both languages on the player card. A local LRC or SRT file is optional if you already have timed text or a translation. See [translation](translation.md).

</details>

<details>
<summary>Can I use my own font?</summary>

Yes. TTF, OTF, TTC and OTC files are supported, as are WOFF and WOFF2 on systems with compatible DirectWrite support. Files may be up to 32 MB.

</details>

<details>
<summary>Do I need OBS Studio?</summary>

No. OBS integration is optional. For lyrics, acknowledge the session warning and ensure you have rights to broadcast the material. The desktop widget is unaffected. [Add the lyric widget to a stream](obs.md).

</details>

<details>
<summary>How do I remove WaveBar?</summary>

Exit WaveBar. Run the supplied Uninstall.exe from the extracted folder. It preserves downloaded language models and shared personal settings/profiles/fonts/lyrics by default; both optional boxes start unchecked. Removing shared data requires separate confirmation. See [the portable guide](installation.md).

</details>
