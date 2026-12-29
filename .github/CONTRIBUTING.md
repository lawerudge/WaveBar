# Contributing to WaveBar

## Report a problem

Check [troubleshooting](../docs/troubleshooting.md) and search [existing issues](https://github.com/lawerudge/WaveBar/issues) first. Include the WaveBar version, Windows version, player or browser, steps to reproduce and what you expected. For a layout issue, add display scaling and taskbar placement.

Remove account names, listening history, local paths and OBS links from screenshots and logs. See the [security policy](SECURITY.md) for sensitive reports.

## Propose a change

1. Start a branch from the latest main branch. Keep each change focused.
2. Follow [BUILD.md](../docs/BUILD.md). Keep generated binaries, downloaded models, settings and local caches out of Git.
3. Run checks relevant to the change. Describe what you tested and which players or Windows versions you used. If a check needs a live account, say whether you ran it.
4. For documentation changes, check links in the [English](../README.md), [Russian](../docs/readme/README.ru.md) and [Simplified Chinese](../docs/readme/README.zh-CN.md) README files.
5. Explain the change and any remaining limitations in your pull request. Use fictional tracks and media you have permission to share in examples.

The checksums in [SOURCE-SHA256.txt](../SOURCE-SHA256.txt) describe the reviewed corresponding-source archive. For a future release, review the exact source inventory again; keep published snapshots unchanged.
