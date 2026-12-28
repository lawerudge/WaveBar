<p align="center">
  <a href="./README.md">English</a> · <a href="./README.ru.md">Русский</a> · <strong>简体中文</strong>
</p>

<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="./docs/assets/readme/hero-zh-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="./docs/assets/readme/hero-zh-light.webp">
  <img src="./docs/assets/readme/hero-zh-dark.webp" width="100%" alt="WaveBar 的播放卡片与任务栏同步歌词. 每首歌，都有自己的色彩。">
</picture></p>

<p align="center"><strong>在 Windows 任务栏上看同步歌词和译文，随手控制音乐播放。</strong></p>

**WaveBar 1.2 · 最新稳定版**

<p align="center"><strong><a href="https://github.com/lawerudge/WaveBar/releases/download/v1.2.0/WaveBar-1.2-Portable.zip">下载 WaveBar 1.2（Windows 便携版）</a></strong></p>

<p align="center">
  <a href="https://github.com/lawerudge/WaveBar/releases">所有版本</a> · <a href="#wavebar-start">快速上手</a> · <a href="https://github.com/lawerudge/WaveBar/issues">反馈问题</a>
</p>

**Windows 10 / 11 x64** · 水平任务栏 · 便携版 ZIP · 免费使用 · [GPL-3.0-or-later](./LICENSE)

## WaveBar 1.2 更新内容

- 切换歌曲时进度更加灵敏，避免旧歌曲的播放进度干扰当前歌曲。
- 专辑封面切换更流畅，播放控制按钮保持居中，同步与翻译按钮对齐。
- 支持自动、60、144、240 和 360 FPS；粒子效果更加自然，卡拉 OK 歌词下划线更加稳定。
- 改进全屏窗口识别、随机播放同步、浏览器会话处理和导入字体的内存管理。

1.1 用户可以点击 WaveBar 中的版本号，检查已签名的 1.2 更新。

## WaveBar 使用示例

<img src="./docs/assets/readme/guided-preview.webp" width="100%" alt="WaveBar 的播放卡片与任务栏同步歌词">

<sub>虚构曲目与原创封面。20 秒无声循环预览。</sub>

[观看无声 MP4](./docs/assets/readme/guided-preview.mp4)

## 从封面到歌词

<table>
<tr><td width="46%"><img src="./docs/assets/readme/track-1.webp" width="100%" alt="从封面取色"></td><td width="54%"><sub>曲目 01</sub><h3>从封面取色</h3><p>让小组件的强调色与专辑封面呼应，也可以固定为自己喜欢的颜色。</p></td></tr>
<tr><td width="54%"><sub>曲目 02</sub><h3>逐词跟唱</h3><p>歌词包含逐词时间戳时，Word Sync 会逐词高亮。只有逐行时间戳时，可以按行显示，也可以使用估算的逐词时间。</p></td><td width="46%"><img src="./docs/assets/readme/track-2.webp" width="100%" alt="逐词跟唱"></td></tr>
<tr><td width="46%"><img src="./docs/assets/readme/track-3.webp" width="100%" alt="原文与译文同屏"></td><td width="54%"><sub>曲目 03</sub><h3>原文与译文同屏</h3><p>译文显示在原文下方。本地翻译需要单独下载语言模型，并安装 Microsoft Visual C++ Runtime x64。</p></td></tr>
<tr><td width="54%"><sub>曲目 04</sub><h3>为不同屏幕保存配置</h3><p>将字体、封面形状和小组件宽度保存为配置。可选择 13 种内置字体，也可导入自己的字体。</p></td><td width="46%"><img src="./docs/assets/readme/track-4.webp" width="100%" alt="为不同屏幕保存配置"></td></tr>
<tr><td width="46%"><img src="./docs/assets/readme/track-5.webp" width="100%" alt="悬停即可控制播放"></td><td width="54%"><sub>曲目 05</sub><h3>悬停即可控制播放</h3><p>将鼠标悬停在小组件上即可打开播放卡片，无需切换窗口便能暂停、切歌或调节音量。可用功能取决于播放器。</p></td></tr>
<tr><td width="54%"><sub>曲目 06</sub><h3>游戏和直播中的歌词</h3><p>游戏建议使用无边框窗口；独占全屏的支持情况取决于游戏。OBS 可仅显示小组件画面，不含音频。</p></td><td width="46%"><img src="./docs/assets/readme/track-6.webp" width="100%" alt="游戏和直播中的歌词"></td></tr>
</table>

## 小组件样式

<table>
<tr><td width="50%"><img src="./docs/assets/readme/look-1.webp" width="100%" alt="飘雪"><br><strong>飘雪</strong><br><sub>圆形 · Lora</sub></td><td width="50%"><img src="./docs/assets/readme/look-2.webp" width="100%" alt="像素字体"><br><strong>像素字体</strong><br><sub>方形 · Pixelify Sans · 均衡器</sub></td></tr>
<tr><td width="50%"><img src="./docs/assets/readme/look-3.webp" width="100%" alt="万圣节"><br><strong>万圣节</strong><br><sub>方形 · Russo One</sub></td><td width="50%"><img src="./docs/assets/readme/look-4.webp" width="100%" alt="卡拉 OK"><br><strong>卡拉 OK</strong><br><sub>圆角方形 · Rubik · 均衡器</sub></td></tr>
<tr><td width="50%"><img src="./docs/assets/readme/look-5.webp" width="100%" alt="极光"><br><strong>极光</strong><br><sub>圆形 · Cuprum</sub></td><td width="50%"><img src="./docs/assets/readme/look-6.webp" width="100%" alt="单词 · 浅色"><br><strong>单词 · 浅色</strong><br><sub>圆角方形 · Rubik</sub></td></tr>
</table>

## 任务栏位置

可将小组件放在任务栏左侧或右侧。

<table><tr><td width="50%"><img src="./docs/assets/readme/edge-1.webp" width="100%" alt="左侧"><br><strong>左侧</strong></td><td width="50%"><img src="./docs/assets/readme/edge-2.webp" width="100%" alt="右侧"><br><strong>右侧</strong></td></tr></table>

## 支持的播放器

使用网页播放器时需要 WaveBar Music 扩展。你可以使用 Spotify、Apple Music 等兼容的桌面应用，也可以在支持的网站（如 YouTube Music）上播放。QQ 音乐和网易云音乐目前仅实验性支持网页版。

英文指南　[浏览器](./docs/browser-extension.md) · [翻译](./docs/translation.md) · [OBS](./docs/obs.md) · [隐私](./docs/privacy.md) · [常见问题排查](./docs/troubleshooting.md)

<a name="wavebar-start"></a>

## 快速上手

1. [下载 WaveBar 便携版 ZIP 压缩包](https://github.com/lawerudge/WaveBar/releases/download/v1.2.0/WaveBar-1.2-Portable.zip)。
2. 将**所有文件**解压到新文件夹。如果 WaveBar 已在运行，请等待下载完成后退出。
3. 双击 `WaveBar.exe`，用兼容的播放器播放音乐，再点击任务栏通知区域的 WaveBar 图标打开设置。

无需安装。Windows 可能提示发布者未签名；请仅从官方发行版下载，并保持 Windows 安全防护开启。[下载校验与详细指南（英文）](./docs/installation.md)。

**更新。** WaveBar 启动时会自动检查更新。点击「反馈」上方的版本号即可手动检查。新稳定版只有通过签名校验并获得你的确认后才会安装。从 1.0 升级到 1.2 时，请下载完整 ZIP 并解压到新文件夹。

## 常见问题

<details>
<summary>如何连接网页播放器？</summary>

在「连接」中选择浏览器，按照 WaveBar Music 指南操作。在浏览器中检查扩展程序请求的权限，然后刷新正在播放音乐的标签页。

</details>

<details>
<summary>为什么没有显示歌词？</summary>

请先核对歌名和歌手，再从播放卡片重新搜索。也可以导入带时间戳的 LRC 或 SRT 文件。部分歌曲没有同步歌词。

</details>

<details>
<summary>哪些数据会发送到网络？</summary>

在线搜索歌词时，服务提供方可能会收到歌名、歌手、专辑和歌曲时长。确认当前 OBS 会话的提示后，已连接的 OBS 来源可能会另行向 LRCLIB 发送歌曲元数据以查询歌词。准备好的本地模型在电脑上运行。只有在你单独启用 MyMemory 作为备用翻译服务后，在线歌词中尚未翻译的片段及语言代码才可能发送给该服务。自行导入的本地歌词不会通过此功能发送。

</details>

<details>
<summary>可以在 OBS 中显示歌词吗？</summary>

确认当前 OBS 会话的提示前，OBS 不显示歌词。优先使用匹配的本地 LRC/SRT 文件；否则，在歌词显示与在线搜索均已启用时，已连接的 OBS 来源可以向 LRCLIB 查询同步歌词。其他在线来源和在线翻译不会用于 OBS，桌面小组件不受影响。确认提示不授予公开传播权，请仅展示有权传播的内容。[OBS 指南](./docs/obs.md)。

</details>

<details>
<summary>如何更新或卸载？</summary>

从 1.1 开始，经过验证的官方安装支持原目录更新，保留本地模型和个人文件。从 1.0 升级时，旧文件夹不会被删除；路径发生变化时请重新连接浏览器、配置开机启动。卸载时退出 WaveBar，再运行其目录中的 `Uninstall.exe`。默认保留本地模型和共用个人设置；部分设置与缓存位于程序文件夹之外。[详细指南（英文）](./docs/installation.md)。

</details>

## 源代码与反馈

[构建说明（英文）](./BUILD.md) · [更新日志（英文）](./docs/CHANGELOG.md) · [许可证原文](./LICENSE) · [中文许可与署名说明](./legal/Chinese/README.md)

<details>
<summary>开发者仓库目录说明</summary>

- [`App/`](./App/) — Windows 应用、Rust 源代码、资源和测试。
- [`Updater/`](./Updater/) — 独立更新工具。
- [`Uninstaller/`](./Uninstaller/) — 独立卸载工具。
- [`ReleaseTools/`](./ReleaseTools/) — 便携版打包和发布验证工具。
- [`docs/`](./docs/) — 使用指南和版本历史。
- [`legal/`](./legal/) — 许可证和第三方声明。
- [`.github/`](./.github/) — 问题模板、[贡献指南（英文）](./.github/CONTRIBUTING.md)和[安全策略（英文）](./.github/SECURITY.md)。

</details>

便携版中的 `Source/WaveBar-1.2-Source.zip` 包含主程序、更新工具和卸载工具的源代码。同一发行版还免费提供独立的 `WaveBar-1.2-Source.zip` 和 `WaveBar-1.2-Windows-Crate-Sources.zip`（67 个与 Windows 构建完全匹配的 Cargo 依赖包源码）；运行 WaveBar 无需另外下载这些源码包。WaveBar 源代码采用 GPL-3.0-or-later 许可证。小组件的定位方式和部分设计参考了 ferloom 的 [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor) 项目。字体、库和模型各有适用条款。播放器商标归各自权利人所有，仅用于标识相应播放器，不包含在 WaveBar 源代码许可证中。WaveBar 不声称与权利人存在隶属关系、获得其认可或额外许可。能够获取歌词并不意味着拥有复制、翻译或公开传播歌词的权利。参见 [OBS](./docs/obs.md)。

如需[反馈问题](https://github.com/lawerudge/WaveBar/issues)，请提供 Windows 和 WaveBar 的版本、播放器名称及复现步骤。提交前请移除个人信息和 OBS 专用链接。如果 WaveBar 对你有帮助，欢迎为项目点一颗星。
