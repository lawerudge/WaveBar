# Lyrics and translation

[Back to WaveBar](../README.md)

Choose Translation or Both languages in the playback card. A matching existing translation takes priority. WaveBar may then use downloaded local models. Language detection can occasionally need correction.

## Languages

Local translation supports English, Russian, Japanese, Ukrainian, Polish, German, Simplified Chinese, Spanish and French. Translation routes may be direct or pass through English. The app interface supports eight languages (all of those except Japanese), plus a system-language option.

## Offline models

In translation settings, download a package for the desired language pair or preload the available packages. Local translation requires Microsoft Visual C++ Runtime x64. Once the model and engine are ready, translation runs on the PC; obtaining online lyrics and downloading missing packages still requires connectivity.

Check package count and installed size in settings. Unneeded language packages can be removed with confirmation.

## Optional online fallback

MyMemory can be allowed separately as a fallback for untranslated fragments of online lyrics. Disable it for local-only translation. Imported local lyrics are excluded from automatic translation requests. See [Privacy](privacy.md).

## Optional local files

If lyrics are not available, retry the search from the card. If you already have a compatible timed text or translated file, LRC and SRT imports are available. They are optional; you do not need to find a file for every song.

## Word Sync

Lookups return different types of timestamp information. Exact word-by-word highlighting needs word timestamps. With line-only timestamps, WaveBar can follow whole lines or estimate word timings.
