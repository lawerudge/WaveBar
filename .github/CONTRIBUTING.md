# Contributing to WaveBar

## Report a problem

Check [troubleshooting](../docs/troubleshooting.md) and search [existing issues](https://github.com/lawerudge/WaveBar/issues) first. Include the WaveBar version, Windows version, player or browser, steps to reproduce and what you expected. For a layout issue, add display scaling and taskbar placement.

Remove account names, listening history, local paths and OBS links from screenshots and logs. See the [security policy](SECURITY.md) for sensitive reports.

## Propose a change

1. Start a branch from the latest `main` branch. Keep each change focused.
2. Follow [BUILD.md](../docs/BUILD.md). Keep generated binaries, downloaded models, settings and local caches out of Git.
3. Follow the existing code style. Prefer clear names, small functions and explicit error handling. Avoid unnecessary dependencies and unrelated refactoring.
4. Run checks relevant to the change. Describe what you tested and which players or Windows versions you used. If a check needs a live account, say whether you ran it.
5. For documentation changes, check links in the [English](../README.md), [Russian](../docs/readme/README.ru.md) and [Simplified Chinese](../docs/readme/README.zh-CN.md) README files.
6. Explain the purpose of the change, its impact and any remaining limitations in your pull request. Include screenshots or recordings for visible UI changes.
7. Use fictional tracks and media you have permission to share in examples.

Do not include API keys, access tokens, passwords, credentials or other secrets in commits, pull requests or test files. Report security vulnerabilities privately according to [SECURITY.md](SECURITY.md).

## Pull request guidelines

- Use a clear title that describes the change.
- Link related issues when applicable.
- Keep pull requests focused and avoid combining unrelated changes.
- Mention breaking changes and any migration requirements.
- Update relevant documentation when changing user-facing behavior.

## Questions and discussions

For general questions and development discussions, use GitHub Discussions or an existing relevant issue. Before opening a new issue, check whether the topic has already been discussed.

The checksums in [SOURCE-SHA256.txt](../SOURCE-SHA256.txt) describe the reviewed corresponding-source archive. For a future release, review the exact source inventory again; keep published snapshots unchanged.
