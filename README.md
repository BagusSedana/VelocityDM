# VelocityDM

High-speed, clean-room cross-platform desktop download manager for **Windows** and **macOS Apple Silicon (M1 / M2 / M3 Pro)** inspired by Internet Download Manager (IDM) and Ghost Downloader 3 — built with **Rust (`tokio`)**, **Tauri v2**, **React 19 + TypeScript + Tailwind CSS v4**, and a **Chrome / Edge / Brave Manifest V3** browser extension.

## Key Features

- **Seamless Quick-Paste Workspace & Multi-Window Architecture**
  - Paste any download URL directly into the top command bar, choose **Auto / Video Best MP4 / 1080p / 720p / Audio MP3 (320k) / M4A**, and start in one click — or open the full **Download File Info**, dedicated **Download Progress**, **Batch**, **Scheduler**, and **Floating Drop Basket** windows.
- **High-Speed Multi-Segment HTTP Core (`crates/core`)**
  - Dynamic work-stealing across 1–32 concurrent connections, **zero-merge direct positional I/O** (`seek_write` + NTFS sparse on Windows, `write_at` on macOS/Unix), crash-safe atomic `.vdmmeta`, SQLite WAL persistence, ETag/Last-Modified validation, Relink expired URLs, and live global + per-task speed limiters.
- **Fast 3-Layer Download Security Shield (Zero Lag for Media!)**
  - **Layer 1 (< 2 ms):** Local magic-byte vs. extension spoofing detector (catches `.mp4`/`.mp3`/`.pdf` files disguised over `MZ` Windows PE, macOS Mach-O, ELF, or shell/batch scripts), double-extension (`movie.mp4.exe`) and Unicode RTLO (`U+202E`) detector, plus OS Mark-of-the-Web (`Zone.Identifier` on Windows / `com.apple.quarantine` on macOS).
  - **Layer 2 (~150 ms, zero file upload):** Fast streaming SHA-256 + instant hash reputation check against **MalwareBazaar** (free, no key) and optional **VirusTotal v3** API key.
  - **Layer 3 (Smart Selective OS AV):** Runs Windows Defender (`MpCmdRun.exe`) / macOS Gatekeeper Quarantine **only** on executables, archives, and suspicious files — verified MP3/MP4/images skip heavy AV so everyday downloads complete instantaneously.
- **Universal Non-DRM Protocol Feature Packs**
  - `HttpPack` (10): direct HTTP/HTTPS multi-segment engine.
  - `HlsPack` (20): native `.m3u8` master/media playlist parser, disk-streamed parallel segment downloader, `#EXT-X-MAP` support, encrypted-stream guard, and automatic `ffmpeg` MP4 remux.
  - `GoogleDrivePack` (25): auto-resolves `drive.google.com` public share links and large-file virus-scan confirmation forms into multi-segment transfers.
  - `YtDlpPack` (30): YouTube, YouTube Music, SoundCloud, Bilibili, TikTok, Vimeo, Twitch, X/Twitter, Reddit & more with MP4/MP3 output and **1-click `yt-dlp` installation** inside **Options → Media & mirrors**. *(DRM-protected streaming services such as Spotify are intentionally not bypassed.)*
- **Browser Integration (`extension/`)**
  - Chrome / Edge / Brave Manifest V3 extension with `onDeterminingFilename` interception (forwarding `Cookie`, `Referer`, `User-Agent`), `Alt`-click bypass, context menu, and video/HLS media sniffer connected over an authenticated Local WebSocket Bridge (`127.0.0.1:17320..17324`, 40-bit pairing code `VDM-XXXX-XXXX`, brute-force lockout).

## Installation & Usage

### Windows (x64)
Download from [GitHub Releases](../../releases) or run the built standalone executable via **Windows File Explorer**:
```
target\release\velocity-dm.exe
```

### macOS Apple Silicon (M1 / M2 / M3 Pro)
Download `VelocityDM_*_aarch64.dmg` from [GitHub Releases](../../releases) (or GitHub Actions artifacts), drag **VelocityDM.app** to Applications, and install optional `ffmpeg` via Homebrew if desired:
```bash
brew install ffmpeg yt-dlp
```
*(VelocityDM automatically checks `/opt/homebrew/bin`, `/usr/local/bin`, and its own app `bin/` folder.)*

### Chrome / Edge / Brave Extension (MV3)
1. Open `chrome://extensions` or `edge://extensions`.
2. Enable **Developer mode** and click **Load unpacked**.
3. Select the built folder `extension/dist`.
4. In VelocityDM open **Options → Browser extension**, copy the pairing code (`VDM-XXXX-XXXX`), and enter it once in the extension popup.

## Development & Verification

```bash
# Rust core + Tauri workspace tests
cargo test --workspace

# Desktop frontend tests & production build
npm test && npm run build

# Browser extension tests & MV3 bundle
npm --prefix extension test && npm --prefix extension run build

# Build desktop app locally
npx tauri build
```
