<p align="center"><a href="../../README.md">English</a> · <a href="./README.ru.md">Русский</a> · <strong>简体中文</strong><br>
<a href="./README.pl.md">Polski</a> · <a href="./README.uk.md">Українська</a> · <a href="./README.de.md">Deutsch</a> · <a href="./README.es.md">Español</a> · <a href="./README.fr.md">Français</a></p>

<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/hero-zh-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="../assets/readme/hero-zh-light.webp">
<img src="../assets/readme/hero-zh-dark.webp" width="100%" alt="WaveBar · 在 Windows 任务栏上查看同步歌词和翻译，控制音乐播放。">
</picture></p>

<p align="center"><strong>在 Windows 任务栏上查看同步歌词和翻译，控制音乐播放。</strong></p>

<p align="center"><a href="https://github.com/lawerudge/WaveBar/releases/latest"><img src="../assets/readme/get-zh.svg" alt="获取 Windows 版 WaveBar"></a><br>
<sub>Windows 10 / 11 x64 · 水平任务栏 · 便携 ZIP 压缩包 · 免费开源</sub></p>

<p align="center"><a href="#wavebar-start">安装</a> · <a href="#wb-demo">演示</a> · <a href="#wb-players">播放器</a> · <a href="#wb-gallery">样式</a> · <a href="#wb-help">帮助</a> · <a href="https://github.com/lawerudge/WaveBar/releases">所有版本</a></p>

<a name="get-started"></a>

<a name="wavebar-start"></a>

## 安装

1. 打开[最新版本](https://github.com/lawerudge/WaveBar/releases/latest)，在 **Assets** 中下载文件名以 `Portable.zip` 结尾的压缩包。
2. 右键单击 ZIP 文件，选择「全部解压缩…」，然后指定一个新文件夹。
3. 打开解压后的文件夹，双击 `WaveBar.exe`，然后播放一首歌。

![三步即可开始使用 · 下载 Portable.zip · 解压文件 · 运行 WaveBar.exe](../assets/readme/install-zh.webp)

在网页上听歌？请先[连接浏览器](../browser-extension.md)。单击系统托盘中的 WaveBar 图标即可打开设置。

<details>
<summary>Windows 弹出警告或 WaveBar 无法启动？</summary>

由于可执行文件未签名，Windows 可能会提示发布者未知。请从官方发布页下载，保持 Windows 安全防护开启，并[验证下载的文件](../installation.md#check-the-download)。请将解压后的文件保存在同一文件夹内，从该文件夹启动程序。

[详细安装指南](../installation.md) · [故障排除](../troubleshooting.md)

</details>

<a name="wb-demo"></a>

## 看看 WaveBar 如何工作

[![看看 WaveBar 如何工作](../assets/readme/guided-preview.webp)](../assets/readme/guided-preview.mp4)

[观看 20 秒演示](../assets/readme/guided-preview.mp4) · 演示无声，使用虚构曲目和原创封面。

<a name="wb-players"></a>

## 支持的播放器

- **桌面应用** — 在 Spotify、Apple Music 或其他能向 Windows 提供播放信息的播放器中播放歌曲。
- **网页播放器** — 如需使用 YouTube Music 等受支持的网站，请打开 WaveBar 的「连接」设置，按照[扩展程序指南](../browser-extension.md)完成设置，然后刷新音乐标签页。
- **实验性支持** — QQ 音乐和网易云音乐仅支持网页版。

## 从封面到歌词

<table>
<tr><td width="44%"><img src="../assets/readme/track-2.webp" width="100%" alt="逐词高亮"></td><td width="56%"><strong>逐词高亮</strong><p>Word Sync 会高亮当前唱到的词。如果只有逐行时间戳，可以使用整行高亮或估算每个词的时间。</p></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-3.webp" width="100%" alt="对照翻译"></td><td width="56%"><strong>对照翻译</strong><p>同时查看原文和译文。本地翻译需要下载模型并安装 Microsoft Visual C++ Runtime x64。</p><a href="../translation.md">设置翻译</a></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-5.webp" width="100%" alt="控制播放"></td><td width="56%"><strong>控制播放</strong><p>将鼠标悬停在小组件上即可暂停、切歌或调节音量。可用按钮取决于播放器。</p></td></tr>
</table>

<details>
<summary>封面配色、配置和直播</summary>

<table>
<tr><td width="44%"><img src="../assets/readme/track-1.webp" width="100%" alt="封面配色"></td><td width="56%"><strong>封面配色</strong><p>让高亮颜色随专辑封面变化，也可以为所有歌曲选择固定颜色。</p></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-4.webp" width="100%" alt="保存配置"></td><td width="56%"><strong>保存配置</strong><p>将字体、封面形状和小组件宽度保存到同一套配置中。可以使用内置字体或导入自己的字体。</p></td></tr>
<tr><td width="44%"><img src="../assets/readme/track-6.webp" width="100%" alt="游戏和 OBS"></td><td width="56%"><strong>游戏和 OBS</strong><p>游戏建议使用无边框窗口模式。OBS 只接收小组件画面，不含声音。请仅直播已获授权的歌词。</p><a href="../obs.md">OBS 指南</a></td></tr>
</table>

</details>

<a name="wb-gallery"></a>

## 小组件样式

<table>
<tr><td width="50%"><img src="../assets/readme/look-1.webp" width="100%" alt="飘雪"><br><strong>飘雪</strong><br><sub>圆形 · Lora</sub></td><td width="50%"><img src="../assets/readme/look-2.webp" width="100%" alt="像素字体"><br><strong>像素字体</strong><br><sub>方形 · Pixelify Sans · 均衡器</sub></td></tr>
<tr><td width="50%"><img src="../assets/readme/look-3.webp" width="100%" alt="万圣节"><br><strong>万圣节</strong><br><sub>方形 · Russo One</sub></td><td width="50%"><img src="../assets/readme/look-4.webp" width="100%" alt="卡拉 OK"><br><strong>卡拉 OK</strong><br><sub>圆角方形 · Rubik · 均衡器</sub></td></tr>
<tr><td width="50%"><img src="../assets/readme/look-5.webp" width="100%" alt="极光"><br><strong>极光</strong><br><sub>圆形 · Cuprum</sub></td><td width="50%"><img src="../assets/readme/look-6.webp" width="100%" alt="单词 · 浅色"><br><strong>单词 · 浅色</strong><br><sub>圆角方形 · Rubik</sub></td></tr>
</table>

### 任务栏位置

<table>
<tr><td width="50%"><img src="../assets/readme/edge-1.webp" width="100%" alt="左侧"><br><strong>左侧</strong></td><td width="50%"><img src="../assets/readme/edge-2.webp" width="100%" alt="右侧"><br><strong>右侧</strong></td></tr>
</table>

[自定义 WaveBar](../configuration.md)

<a name="wb-help"></a>

## 常见问题

<details>
<summary>为什么没有显示歌词？</summary>

请在播放卡片中检查歌手和歌名，然后重试。有些歌曲没有同步歌词。也可以导入带时间戳的 LRC 或 SRT 文件。

[故障排除](../troubleshooting.md)

</details>

<details>
<summary>哪些数据会发送到外部？</summary>

在线搜索可能会向服务提供方发送歌名、歌手、专辑和时长。本地模型在电脑上运行。启用 MyMemory 备用翻译后，该服务可能会收到从网上获取的未翻译歌词片段和语言代码。导入的本地歌词不会发送给 MyMemory。

[隐私](../privacy.md)

</details>

<details>
<summary>如何在 OBS 中显示歌词？</summary>

歌词默认关闭。每次会话都需要确认提示，并确保拥有相应的直播权限。优先使用匹配的本地 LRC 或 SRT 文件。如果没有匹配的本地文件，且已启用歌词显示和在线搜索，正在使用的 OBS 来源可以查询 LRCLIB，不会使用其他在线来源或在线翻译。

[OBS 指南](../obs.md)

</details>

<details>
<summary>如何更新或卸载 WaveBar？</summary>

WaveBar 会在启动时检查更新。单击「反馈」上方的版本号即可手动检查。如果你使用的官方版本支持直接更新，WaveBar 会先验证签名，再请你确认。

如需使用新副本，请等待下载结束，关闭 WaveBar，将整个压缩包解压到新文件夹。确认配置和模型正常后再删除原文件夹。路径变更后，请重新设置浏览器连接和开机启动。

关闭 WaveBar，在应用文件夹中运行 `Uninstall.exe`。默认保留本地模型和各个 WaveBar 副本共用的个人设置。

[更新和卸载](../installation.md#update-or-move)

</details>

[更多问题](../faq.md) · [报告问题](https://github.com/lawerudge/WaveBar/issues) · [更新日志](../CHANGELOG.md)

## 源代码和反馈

[从源码构建](../BUILD.md) · [参与贡献](../../.github/CONTRIBUTING.md) · [安全策略](../../.github/SECURITY.md) · [GPL-3.0-or-later](../../LICENSE) · [第三方声明](../../legal/English/README.md)

请提供 Windows 和 WaveBar 的版本、播放器名称及复现步骤。提交前请删除个人信息和 OBS 私密链接。

<details>
<summary>仓库结构</summary>

- [`src/App/`](../../src/App/) — 应用和 Rust 源代码
- [`src/Updater/`](../../src/Updater/) — 更新程序
- [`src/Uninstaller/`](../../src/Uninstaller/) — 卸载程序
- [`tools/ReleaseTools/`](../../tools/ReleaseTools/) — 发布工具
- [`docs/`](../) — 使用指南和更新日志
- [`legal/`](../../legal/) — 许可证和声明
- [`.github/`](../../.github/) — 问题模板和项目指南

</details>

<details>
<summary>源码压缩包、许可证和致谢</summary>

便携压缩包中的 `Source` 文件夹提供应用、更新程序和卸载程序的源代码。同一发布页也免费提供以 `-Source.zip` 和 `-Windows-Crate-Sources.zip` 结尾的独立压缩包，后者包含构建时使用的确切版本的 Windows Cargo 软件包。运行 WaveBar 只需下载便携压缩包。

WaveBar 采用 GPL-3.0-or-later 许可证。小组件的定位方式和部分设计参考了 ferloom 的 [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor)。字体、库和模型各有相应条款。播放器商标归各自所有者所有，不属于本应用的许可范围。展示商标仅表示兼容性，不代表合作或认可。获取歌词不等于拥有直播权限。

[OBS 指南](../obs.md)

</details>
