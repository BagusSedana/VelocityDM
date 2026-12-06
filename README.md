# VelocityDM

High-speed, clean-room Windows desktop download manager inspired by **Internet Download Manager (IDM)** and **Ghost Downloader 3**, built with **Rust (`tokio`)**, **Tauri v2**, **React 19 + TypeScript + Tailwind CSS v4**, and a **Chrome / Edge / Brave Manifest V3** browser extension.

## Key Features

- **High-Speed Multi-Segment HTTP Core (`crates/core`)**
  - Dynamic work-stealing across 1–32 concurrent connections (automatically splits the slowest active segment once a worker finishes).
  - **Zero-merge direct positional I/O** (`FileExt::seek_write` + Windows NTFS sparse pre-allocation) — zero post-download merge wait or 2x disk overhead.
  - Crash-safe atomic `.vdmmeta` resume files + SQLite WAL state persistence + ETag / Last-Modified validator checks + Relink expired download addresses without losing progress.
  - Live global & per-download speed limiters (`CompositeLimiter`) without pausing active transfers.
  - Built-in SHA-256 & MD5 integrity verification and GitHub / HuggingFace mirror prefix rewriting.
- **IDM-Style Desktop Experience (`src-tauri` + `src/`)**
  - Multi-window architecture: **Main Window** (toolbar, category & queue sidebar, sortable TanStack task table, live segment inspector), **Download File Info** dialog, dedicated **Download Progress** window (status + live per-connection telemetry + live speed limiter + checksum), and **Floating Drop Basket** (`always-on-top`).
  - **Batch Downloads** with `[001-050]` & `[a-z]` range expansion and `.txt` URL list import.
  - **Queues & Daily Scheduler** (`HH:MM` local clock start/stop, per-queue concurrency caps, post-queue Exit / Sleep / Hibernate / Shutdown actions).
  - System tray integration, minimize-to-tray on close, Windows taskbar progress bar, and optional clipboard URL watcher.
- **Browser Integration (`extension/`)**
  - Manifest V3 extension for Chrome, Edge, and Brave with `chrome.downloads.onDeterminingFilename` interception (forwarding `Cookie`, `Referer`, and `User-Agent`), right-click context menu, `Alt`-click bypass, and automatic video/HLS media sniffer with floating page overlay.
  - Authenticated Local WebSocket Bridge (`127.0.0.1:17320..17324`) with strict `Origin` header enforcement, 40-bit pairing code (`VDM-XXXX-XXXX`), brute-force lockout, and persistent auth token.
- **Protocol Feature Packs**
  - `HttpPack` (priority 10): direct HTTP/HTTPS multi-segment engine.
  - `HlsPack` (priority 20): native `.m3u8` master/media playlist parser, disk-streamed parallel segment downloader, `#EXT-X-MAP` support, and automatic `ffmpeg` MP4 remux when installed.
  - `YtDlpPack` (priority 30): YouTube, Bilibili, Vimeo, TikTok & Twitch downloads via `yt-dlp` (on `PATH` or inside VelocityDM's `bin` folder).

## Quick Start

### 1. Run Standalone Desktop App (Windows)
Open Windows File Explorer and double-click:
```
target\release\velocity-dm.exe
```

### 2. Install Browser Extension (Chrome / Edge / Brave)
1. Open `chrome://extensions` or `edge://extensions`.
2. Enable **Developer mode** and click **Load unpacked**.
3. Select the folder `extension\dist`.
4. Open **Options → Browser extension** inside VelocityDM, copy the pairing code (`VDM-XXXX-XXXX`), and enter it once in the extension popup.

### 3. Optional Media Binaries
Place `yt-dlp.exe` and/or `ffmpeg.exe` on your system `PATH` (or in `%APPDATA%\com.velocitydm.desktop\bin\`) to enable YouTube/Bilibili extraction and automatic HLS → MP4 remuxing.

## Development & Testing

```powershell
# Rust core + Tauri workspace tests
cargo test --workspace

# Desktop frontend tests + production bundle
npm.cmd test
npm.cmd run build

# Browser extension tests + MV3 bundle
Push-Location extension
npm.cmd test
npm.cmd run build
Pop-Location

# Build standalone Windows release executable
npm.cmd run tauri build -- --no-bundle
```
