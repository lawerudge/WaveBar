# Portable WaveBar guide

[Back to WaveBar](../README.md)

## Requirements

- Windows 10 or Windows 11, x64, with a horizontal taskbar.
- A compatible player and active Windows media session.
- Microsoft Visual C++ Runtime x64 for local translation. Models download separately. Python does not need to be installed separately.

## Run WaveBar

1. Download the complete portable ZIP from [GitHub Releases](https://github.com/lawerudge/WaveBar/releases) when available. Compare its SHA-256 with the published checksum.
2. Close any running copy of WaveBar and wait for active language-package preparation to finish.
3. Extract the entire archive to a writable local folder. Do not launch the executable directly from the ZIP viewer or copy it away from its accompanying files.
4. Launch WaveBar-1.0.exe, start a song and open settings from the tray icon.
5. For browser playback, follow [WaveBar Music connection instructions](browser-extension.md). Translation packages are downloaded separately as needed. [Translation](translation.md).

### Check the download

From the folder containing the ZIP, run this in PowerShell.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath '.\WaveBar-1.0-Portable.zip'
```

Compare the result with the ZIP entry in the release's `SHA256SUMS.txt`. Stop if they differ. Both executables are unsigned. A checksum helps check that the file is unchanged. It does not authenticate the publisher. Keep Windows security checks enabled.

## Update or move

Close WaveBar and wait for any active downloads. Back up profiles and personal files. Extract the new complete release archive to a writable folder; avoid blindly overwriting changed or in-use files. Language models may be stored alongside the executable, while settings and appearance profiles are shared through the current Windows user account. Do not delete valid models or copy old model folders blindly. If browser integration or autostart was configured, reconfigure it for the actual executable location as needed.

## Remove

Exit WaveBar normally. Run Uninstall.exe from the extracted WaveBar folder. It verifies the matching application and release files before removal. Both optional boxes start unchecked: downloaded local models and shared personal settings/profiles/fonts/lyrics are preserved by default. Removing shared data affects other versions and requires separate confirmation. Unknown or changed files are not removed blindly. After closing the window, remove the remaining Uninstall.exe manually if desired.

Without that tool, disable optional autostart and browser integration if you enabled them; remove the extension in the browser's own extension manager. Back up files you want to keep. Delete the extracted application folder only after all WaveBar processes are closed. Shared settings, caches and operating-system registration may remain; deleting the folder does not erase every local record. Do not delete shared data blindly, particularly if another WaveBar version or profile depends on it. [Privacy](privacy.md).

[Configuration](configuration.md) · [Troubleshooting](troubleshooting.md)
