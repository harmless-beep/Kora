<p align="center">
  <a href="https://github.com/harmless-beep/Kora">
    <img src="assets/brand/kora-banner.svg" width="680" alt="Kora — native music player for YouTube Music and local files">
  </a>
</p>
<p align="center">
  <strong>Hear every note. Follow every word.</strong><br>
  A native Rust player for YouTube Music and your local library.
</p>
<p align="center">
  <a href="https://github.com/harmless-beep/Kora/releases"><img src="https://img.shields.io/github/v/release/harmless-beep/Kora?style=flat-square&color=FF6B5E" alt="Release"></a>
  <a href="https://github.com/harmless-beep/Kora/actions/workflows/rust-ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/harmless-beep/Kora/rust-ci.yml?style=flat-square&label=CI" alt="Rust CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0--or--later-58657a?style=flat-square" alt="AGPL-3.0-or-later"></a>
</p>
<p align="center">
  <b>English</b> · <a href="README.zh-CN.md">简体中文</a>
</p>
<p align="center">
  <a href="https://github.com/harmless-beep/Kora/releases/latest"><strong>Download Kora</strong></a> · <a href="#install">Install</a> · <a href="#build-from-source">Build</a> · <a href="#shortcuts">Shortcuts</a>
</p>

[![Kora home with YouTube Music discovery](assets/readme/discover.webp)](assets/screenshots/discover.png)

## What Kora does

Kora is a fork of [Rustle](https://github.com/Fei-xiangShi/Rustle) rebuilt around **YouTube Music**, wrapped in a freshly designed Kora identity: coral-on-plum artwork, an animated logo, and living ambient themes that breathe with the music.

- **YouTube Music streaming** — sign in with Google to unlock your library, likes, and playlists. Browse Discover, Hot Playlists, Official Picks, charts, artists, and albums even before signing in.
- **Search that goes deep** — find songs, artists, albums, and playlists from YouTube Music, then queue, collect, or download them in a click.
- **Local library** — drag files in, open them from your file manager, or pass paths on the command line. Folder watching keeps your collection in sync.
- **Downloads and cache** — save tracks and playlists for offline listening with configurable quality (up to 320 kbps) and cache size.
- **Immersive lyrics** — GPU-accelerated synced lyrics with LRC, YRC, QRC, TTML, ESLrc, and LYS support for local tracks.
- **Living themes** — 15 built-in color themes (ten dark, five light) plus animated glass ambience and audio visualizers that react to playback.
- **System integration** — media keys, Windows system tray, Discord Rich Presence with a "Play on Kora" button, and full keyboard shortcuts.

### Native performance

| Metric     |              Kora | Electron players |
| :--------- | ----------------: | ---------------: |
| Startup    |          **10 ms** |           2–5 s |
| Memory     |        **~250 MB** |          500 MB+ |
| Disk space |         **~15 MB** |          150 MB+ |
| CPU        |          **<0.5%** |            3–5% |

<p align="center">
  <a href="assets/screenshots/playlist.png"><img src="assets/readme/playlist.webp" width="49%" alt="YouTube Music playlist in Kora"></a>
  <a href="assets/screenshots/about.png"><img src="assets/readme/about.webp" width="49%" alt="Kora About page with logo and version"></a>
</p>

## Install

Download the latest Windows build from [Releases](https://github.com/harmless-beep/Kora/releases/latest).

| Package | File | Notes |
| :------ | :--- | :---- |
| Windows installer | [`Kora-0.6.1-windows-x86_64.msi`](https://github.com/harmless-beep/Kora/releases/latest/download/Kora-0.6.1-windows-x86_64.msi) | Recommended. Per-machine install, Start Menu shortcut, optional desktop shortcut, audio file associations, and a clean uninstaller. |
| Portable executable | [`Kora-windows-x86_64.exe`](https://github.com/harmless-beep/Kora/releases/latest/download/Kora-windows-x86_64.exe) | Single `rustle.exe` binary — no installer required. |
| Checksums | [`SHA256SUMS.txt`](https://github.com/harmless-beep/Kora/releases/latest/download/SHA256SUMS.txt) | Verify downloads with `Get-FileHash`. |

Windows 10/11 x86_64. Keep `rustle-cleanup.exe` next to `rustle.exe` when using the MSI so the uninstaller can clear Kora data if you ask it to.

> Kora is display-branded only: the running binary is still `rustle.exe` and existing data folders (`%APPDATA%\rustle`, `%LOCALAPPDATA%\rustle`) are reused so your library, settings, and cache survive the rename.

## Local files and lyrics

Drag audio files into Kora, open them from your file manager, or pass their paths on the command line. **Opening files adds them to your library and replaces the current queue.**

| Support                  | Formats                                                 |
| :----------------------- | :------------------------------------------------------ |
| Built-in audio           | MP3, FLAC, AAC, M4A (AAC / ALAC), Ogg Vorbis, WAV, AIFF |
| Optional FFmpeg fallback | Ogg, Opus, WMA                                          |
| Lyrics                   | LRC, YRC, QRC, TTML, ESLrc, LYS                         |

<details>
<summary>Configure FFmpeg for local files</summary>

If built-in decoding fails for local Ogg, Opus, or WMA files, Kora looks for `ffmpeg` on `PATH`. Set `RUSTLE_FFMPEG` to a trusted executable’s absolute path, or `0` to disable it. Kora does not download FFmpeg, require `ffprobe`, use it for streams, or register `.opus` and `.wma` file associations.

</details>

## Shortcuts

| Key                                             | Action              | Key                            | Action      |
| :---------------------------------------------- | :------------------ | :----------------------------- | :---------- |
| <kbd>Space</kbd>                                | Play / pause        | <kbd>Ctrl</kbd> + <kbd>H</kbd> | Home        |
| <kbd>Ctrl</kbd> + <kbd>N</kbd> / <kbd>P</kbd>   | Next / previous     | <kbd>Ctrl</kbd> + <kbd>K</kbd> | Search      |
| <kbd>Ctrl</kbd> + <kbd>→</kbd> / <kbd>←</kbd> | Seek forward / back | <kbd>Q</kbd>                   | Queue       |
| <kbd>Ctrl</kbd> + <kbd>↑</kbd> / <kbd>↓</kbd> | Volume up / down    | <kbd>F11</kbd>                 | Full screen |

## Build from source

Requires [Rust](https://rustup.rs) 1.98 or newer and a Windows C++ build toolchain. Linux builds additionally need the system libraries listed in the CI workflow.

```powershell
git clone https://github.com/harmless-beep/Kora.git
cd Kora

# Run from source
cargo run --locked --release -p rustle

# Build release binaries
cargo build --locked --release -p rustle -p rustle-cleanup
```

The binaries land in `target\release\rustle.exe` and `target\release\rustle-cleanup.exe`.

Run the checks before opening a pull request:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Credits and license

Kora would not exist without the people who built the pieces underneath it:

- [Rustle](https://github.com/Fei-xiangShi/Rustle) by Fei_xiangShi — the upstream Rust/iced music player Kora is forked from.
- [iced](https://github.com/iced-rs/iced), [rodio](https://github.com/RustAudio/rodio), [symphonia](https://github.com/pdeljanov/Symphonia), [wgpu](https://github.com/gfx-rs/wgpu), [SQLx](https://github.com/launchbadge/sqlx), and [cosmic-text](https://github.com/pop-os/cosmic-text).
- [AMLL](https://github.com/Steve-xmh/applemusic-like-lyrics) for the lyrics format reference.

[Report a bug or suggest a feature](https://github.com/harmless-beep/Kora/issues)

Kora is free software under the [AGPL-3.0-or-later](LICENSE).
