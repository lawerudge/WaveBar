# Portable WaveBar guide

Download WaveBar 1.2, extract the ZIP, and open WaveBar.exe. There is no installer.

[Back to WaveBar](../README.md)

## Requirements

- Windows 10 or Windows 11, x64, with a horizontal taskbar.
- A compatible player and active Windows media session.
- Microsoft Visual C++ Runtime x64 for local translation. Models download separately. Python does not need to be installed separately.

## Run WaveBar

1. [Download the WaveBar 1.2 portable ZIP](https://github.com/lawerudge/WaveBar/releases/download/v1.2.0/WaveBar-1.2-Portable.zip).

   Optional: [Check the download](#check-the-download) to verify its integrity.
2. Close any running copy of WaveBar and wait for active language-package preparation to finish.
3. Extract the entire archive to a writable local folder. Do not launch the executable directly from the ZIP viewer or copy it away from its accompanying files.
4. Launch WaveBar.exe, start a song and open settings from the tray icon.
5. For browser playback, follow [WaveBar Music connection instructions](browser-extension.md). Translation packages are downloaded separately as needed. [Translation](translation.md).

### Check the download

From the folder containing the ZIP, run this in PowerShell.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath '.\WaveBar-1.2-Portable.zip'
```

Compare the result with the ZIP entry in the release's `SHA256SUMS.txt`. Stop if they differ. The Windows executables are not Authenticode-signed. A checksum checks whether the file is unchanged; the signed update manifest uses a separate pinned publisher key. A checksum alone does not authenticate the publisher. Keep Windows security checks enabled.

## Update or move

Close WaveBar and wait for any active downloads. Back up profiles and personal files. To migrate from 1.0, extract the complete 1.2 release archive to a separate writable folder. Keep the old directory until you verify profiles, fonts, browser integration and local models. Reconfigure the browser and autostart for the new path as needed. Local models may live beside the old executable; do not delete them blindly.

For a verified official installation from 1.1 onward, the version card can offer a newer stable version with valid signed metadata. Review the version, size and notes before confirming **Update and restart**. The update helper replaces verified release files in place, preserving local models and personal files. If verification fails or the required signed assets are unavailable, do not bypass the checks; use a fresh official portable ZIP if appropriate. See [interrupted-update recovery](troubleshooting.md).

## Remove

Exit WaveBar normally. Run Uninstall.exe from the extracted WaveBar folder. It verifies the matching application and release files before removal. Both optional boxes start unchecked: downloaded local models and shared personal settings/profiles/fonts/lyrics are preserved by default. Removing shared data affects other versions and requires separate confirmation. Unknown or changed files are not removed blindly. After closing the window, remove the remaining Uninstall.exe manually if desired.

Without that tool, disable optional autostart and browser integration if you enabled them; remove the extension in the browser's own extension manager. Back up files you want to keep. Delete the extracted application folder only after all WaveBar processes are closed. Shared settings, caches and operating-system registration may remain; deleting the folder does not erase every local record. Do not delete shared data blindly, particularly if another WaveBar version or profile depends on it. [Privacy](privacy.md).

[Configuration](configuration.md) · [Troubleshooting](troubleshooting.md)
