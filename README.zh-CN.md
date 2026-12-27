<p align="center">
  <a href="https://github.com/harmless-beep/Kora">
    <img src="assets/brand/kora-banner.svg" width="680" alt="Kora — 支持 YouTube Music 与本地曲库的原生音乐播放器">
  </a>
</p>
<p align="center">
  <strong>听见每个音符，跟上每一句歌词。</strong><br>
  用 Rust 打造的原生桌面播放器，YouTube Music 与本地曲库都能在这里听。
</p>
<p align="center">
  <a href="https://github.com/harmless-beep/Kora/releases"><img src="https://img.shields.io/github/v/release/harmless-beep/Kora?style=flat-square&color=FF6B5E" alt="Release"></a>
  <a href="https://github.com/harmless-beep/Kora/actions/workflows/rust-ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/harmless-beep/Kora/rust-ci.yml?style=flat-square&label=CI" alt="Rust CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0--or--later-58657a?style=flat-square" alt="AGPL-3.0-or-later"></a>
</p>
<p align="center">
  <a href="README.md">English</a> · <b>简体中文</b>
</p>
<p align="center">
  <a href="https://github.com/harmless-beep/Kora/releases/latest"><strong>下载 Kora</strong></a> · <a href="#安装">安装</a> · <a href="#从源码构建">从源码构建</a> · <a href="#快捷键">快捷键</a>
</p>

[![Kora 首页与 YouTube Music 推荐](assets/readme/discover.webp)](assets/screenshots/discover.png)

## Kora 能做什么

Kora 是基于 [Rustle](https://github.com/Fei-xiangShi/Rustle) 的派生版本，围绕 **YouTube Music** 重新打造，并换上全新的 Kora 品牌形象：珊瑚色与深紫色调、会随音乐律动的动态 Logo，以及会呼吸的环境主题。

- **YouTube Music 在线播放** — 使用 Google 账号登录后可访问个人曲库、喜欢的歌曲和歌单；未登录也能浏览发现页、热门歌单、编辑精选、排行榜、艺人与专辑。
- **深度搜索** — 搜索 YouTube Music 的歌曲、艺人、专辑和歌单，一键播放、收藏或下载。
- **本地曲库** — 拖入文件、从文件管理器打开或通过命令行传入路径；文件夹监视让本地收藏保持同步。
- **下载与缓存** — 保存单曲与歌单离线收听，可配置音质（最高 320 kbps）与缓存上限。
- **沉浸式歌词** — GPU 加速的同步歌词，支持本地曲目的 LRC、YRC、QRC、TTML、ESLrc 与 LYS 格式。
- **动态主题** — 15 套内置配色（10 套深色、5 套浅色），以及随播放律动的玻璃氛围与音频可视化。
- **系统集成** — 媒体键、Windows 系统托盘、带 “在 Kora 中播放” 按钮的 Discord Rich Presence，以及完整的键盘快捷键。

### 原生性能

| 指标     |                Kora | Electron 播放器 |
| :------- | ------------------: | --------------: |
| 启动时间 |          **10 ms** |         2–5 秒 |
| 内存占用 |      **约 250 MB** |         500 MB+ |
| 磁盘占用 |       **约 15 MB** |         150 MB+ |
| CPU 占用 |          **<0.5%** |           3–5% |

<p align="center">
  <a href="assets/screenshots/playlist.png"><img src="assets/readme/playlist.webp" width="49%" alt="Kora 中的 YouTube Music 歌单"></a>
  <a href="assets/screenshots/about.png"><img src="assets/readme/about.webp" width="49%" alt="Kora 关于页面与版本信息"></a>
</p>

## 安装

从 [Releases](https://github.com/harmless-beep/Kora/releases/latest) 下载最新的 Windows 版本。

| 安装包 | 文件 | 说明 |
| :----- | :--- | :--- |
| Windows 安装程序 | [`Kora-0.6.1-windows-x86_64.msi`](https://github.com/harmless-beep/Kora/releases/latest/download/Kora-0.6.1-windows-x86_64.msi) | 推荐。按机器安装，创建开始菜单快捷方式，可选桌面快捷方式、音频文件关联以及卸载程序。 |
| 便携版可执行文件 | [`Kora-windows-x86_64.exe`](https://github.com/harmless-beep/Kora/releases/latest/download/Kora-windows-x86_64.exe) | 单个 `rustle.exe` 可执行文件，无需安装。 |
| 校验文件 | [`SHA256SUMS.txt`](https://github.com/harmless-beep/Kora/releases/latest/download/SHA256SUMS.txt) | 可用 `Get-FileHash` 校验下载内容。 |

需要 Windows 10/11 x86_64。使用 MSI 时请让 `rustle-cleanup.exe` 与 `rustle.exe` 保持在同一目录，以便卸载时按你的选择清理 Kora 数据。

> Kora 仅更改显示品牌：实际运行的程序仍是 `rustle.exe`，并沿用原有数据目录（`%APPDATA%\rustle`、`%LOCALAPPDATA%\rustle`），因此曲库、设置和缓存可以保留。

## 本地文件与歌词

可以拖入音频文件、使用系统“打开方式”，或从命令行传入文件路径。打开文件会将歌曲加入本地曲库，并替换当前播放队列。

| 支持方式         | 格式                                                     |
| :--------------- | :------------------------------------------------------- |
| 内置解码         | MP3、FLAC、AAC、M4A（AAC / ALAC）、Ogg Vorbis、WAV、AIFF |
| 可选 FFmpeg 解码 | Ogg、Opus、WMA                                           |
| 歌词             | LRC、YRC、QRC、TTML、ESLrc、LYS                          |

<details>
<summary>为本地文件配置 FFmpeg</summary>

本地 Ogg、Opus 或 WMA 文件无法由内置解码器打开时，Kora 会尝试从 `PATH` 查找 `ffmpeg`，无需安装 `ffprobe`。可在启动前设置 `RUSTLE_FFMPEG` 为可信的可执行文件绝对路径，或设为 `0` 禁用。此功能不下载程序，也不处理网络流。系统文件关联不单独注册依赖 FFmpeg 的 `.opus` 和 `.wma`。

</details>

## 快捷键

| 按键                                            | 播放控制        | 按键                           | 导航 |
| :---------------------------------------------- | :-------------- | :----------------------------- | :--- |
| <kbd>Space</kbd>                                | 播放 / 暂停     | <kbd>Ctrl</kbd> + <kbd>H</kbd> | 首页 |
| <kbd>Ctrl</kbd> + <kbd>N</kbd> / <kbd>P</kbd>   | 下一首 / 上一首 | <kbd>Ctrl</kbd> + <kbd>K</kbd> | 搜索 |
| <kbd>Ctrl</kbd> + <kbd>→</kbd> / <kbd>←</kbd> | 快进 / 快退     | <kbd>Q</kbd>                   | 队列 |
| <kbd>Ctrl</kbd> + <kbd>↑</kbd> / <kbd>↓</kbd> | 调高 / 降低音量 | <kbd>F11</kbd>                 | 全屏 |

## 从源码构建

需要 [Rust](https://rustup.rs) 1.98 或更新版本，以及 Windows C++ 构建工具链。Linux 构建还需要 CI 工作流中列出的系统库。

```powershell
git clone https://github.com/harmless-beep/Kora.git
cd Kora

# 直接从源码运行
cargo run --locked --release -p rustle

# 构建发布版本
cargo build --locked --release -p rustle -p rustle-cleanup
```

构建产物位于 `target\release\rustle.exe` 与 `target\release\rustle-cleanup.exe`。

提交 Pull Request 前请运行：

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 致谢与许可

- [Rustle](https://github.com/Fei-xiangShi/Rustle)（作者 Fei_xiangShi）— Kora 派生的上游 Rust/iced 音乐播放器。
- [iced](https://github.com/iced-rs/iced) · [rodio](https://github.com/RustAudio/rodio) · [symphonia](https://github.com/pdeljanov/Symphonia) · [wgpu](https://github.com/gfx-rs/wgpu) · [SQLx](https://github.com/launchbadge/sqlx) · [cosmic-text](https://github.com/pop-os/cosmic-text)
- [AMLL](https://github.com/Steve-xmh/applemusic-like-lyrics) — 歌词格式参考。

[反馈问题或提出建议](https://github.com/harmless-beep/Kora/issues)

Kora 以 [AGPL-3.0-or-later](LICENSE) 许可发布。
