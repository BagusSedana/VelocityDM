<div align="center">

<img src="docs/assets/hero-banner.png" alt="VelocityDM — Faster downloads, zero compromise." width="860" />

<br />
<br />

**The high-speed, security-first cross-platform download manager built in Rust.**
<br />
Paste any link or catch downloads straight from Chrome, Edge & Brave — with zero merge lag and 3-layer threat protection.

<br />

[![Build & Release](https://img.shields.io/github/actions/workflow/status/BagusSedana/VelocityDM/build-release.yml?label=Build%20%26%20Release&logo=github)](https://github.com/BagusSedana/VelocityDM/actions)
[![Release](https://img.shields.io/github/v/release/BagusSedana/VelocityDM?label=release&color=2f7cf6)](https://github.com/BagusSedana/VelocityDM/releases/latest)
[![License: PolyForm Noncommercial](https://img.shields.io/badge/license-PolyForm%20Noncommercial-f59e0b)](LICENSE)
[![Platforms](https://img.shields.io/badge/platform-Windows%20x64%20%7C%20macOS%20M1%E2%80%93M4-0ea5e9)](https://github.com/BagusSedana/VelocityDM/releases/latest)
[![Rust + Tauri v2](https://img.shields.io/badge/stack-Rust%20%2B%20Tauri%20v2-f97316?logo=rust)](Cargo.toml)

<br />

<a href="#architecture"><img src="docs/assets/card-engine.svg" alt="Rust Core Engine — 32x Zero-Merge I/O" height="66" /></a>
&nbsp;
<a href="#security-shield"><img src="docs/assets/card-shield.svg" alt="3-Layer Protection — Security Shield (<2ms)" height="66" /></a>
&nbsp;
<a href="#installation"><img src="docs/assets/card-platforms.svg" alt="Native Cross-Platform — Windows + Mac M3 Pro" height="66" /></a>

<br />
<br />

<img src="docs/assets/ecosystem-strip.svg" alt="Works seamlessly with YouTube, Instagram, Google Drive, TikTok, SoundCloud, Vimeo, HLS .m3u8, Bilibili, Twitch, X, Reddit, Chrome, Edge, Apple Silicon, Windows x64" width="820" />

<br />
<br />

[Install](#installation) •
[How to Use](#how-to-use) •
[Security Shield](#security-shield) •
[Browser Extension](#browser-extension) •
[Architecture](#architecture) •
[Releases](https://github.com/BagusSedana/VelocityDM/releases/latest)

**English** • [Bahasa Indonesia](README.id.md)

</div>

---

## Preview

<div align="center">
  <img src="docs/assets/app-showcase.png" alt="VelocityDM Dark Workstation UI Showcase" width="840" />
</div>

> **VelocityDM** is a clean-room native desktop download manager inspired by Internet Download Manager (IDM) and Ghost Downloader 3 — powered by an asynchronous **Rust (`tokio`)** transfer engine, **Tauri v2**, **React 19 + Tailwind CSS v4**, and a **Chrome / Edge / Brave Manifest V3** browser extension.

---

## Highlights

| Capability | What VelocityDM Does |
| :--- | :--- |
| **Instant 1ms Quick-Paste** | Paste a link and hit Download — tasks enter the queue in **~1 ms** with zero UI blocking while metadata, format selection, and extraction run asynchronously. |
| **32x Zero-Merge Multi-Segment Engine** | Up to **32 concurrent workers** with dynamic work-stealing write directly to exact disk offsets (`seek_write` + NTFS sparse on Windows, `write_at` on macOS/Unix). Zero post-download file concatenation. |
| **Universal Non-DRM Downloads** | Direct HTTP/HTTPS, **Google Drive** (auto virus-scan confirm), **YouTube / YouTube Music** (MP4 HD & 320k MP3/M4A), **Instagram** (Reels, Videos, full-res Photo Feeds & multi-slide Carousels), TikTok, SoundCloud, Vimeo, Bilibili, Twitch, X/Twitter, Reddit, **HLS `.m3u8`**, and **HTML `<video>` wrapper pages**. |
| **Fast 3-Layer Security Shield** | Inspects magic bytes, double extensions, Unicode RTLO spoofing (`<2 ms`), checks zero-upload SHA-256 reputation via **MalwareBazaar / VirusTotal**, and runs **selective OS AV** only on risky binaries — keeping MP4/MP3 media downloads instant. |
| **1-Click `yt-dlp` + `ffmpeg` Toolchain** | Automatically downloads and manages standalone `yt-dlp` and `ffmpeg` binaries on both Windows and macOS Apple Silicon — plus a built-in **ephemeral OS-DNS proxy** that fixes `curl_cffi` DNS timeouts on DoH / ISP networks. |
| **Browser Extension (MV3)** | Auto-catches Chrome / Edge / Brave downloads with full **`Cookie`, `Referer`, and `User-Agent`** forwarding for CAPTCHA-gated file hosts, login walls, and JavaScript SPA video players. |
| **Crash-Safe Resume & Scheduler** | Atomic `.vdmmeta` checkpoints + SQLite WAL persistence, `ETag` / `Last-Modified` change validation, expired-URL **Refresh Address (Relink)**, queues, daily schedules, and live global + per-task speed limits. |

---

<a id="installation"></a>
## Installation

Download the latest installers directly from **[GitHub Releases](https://github.com/BagusSedana/VelocityDM/releases/latest)**.

### Windows (x64)

Choose either installer from the [latest release](https://github.com/BagusSedana/VelocityDM/releases/latest):

| Format | Best For |
| :--- | :--- |
| `VelocityDM_*_x64-setup.exe` | Standard Windows installer (Start Menu shortcut + uninstaller) |
| `VelocityDM_*_x64_en-US.msi` | Enterprise / MSI package installer |
| `VelocityDM-*-Windows-x64-portable.exe` | Single standalone portable `.exe` (no installation required) |

### macOS Apple Silicon (M1 / M2 / M3 / M4)

#### Option 1 — 1-Line Terminal Install *(Recommended — zero Gatekeeper warning on macOS 15 Sequoia / 26 Tahoe)*

```bash
curl -fsSL https://raw.githubusercontent.com/BagusSedana/VelocityDM/main/scripts/install-macos.sh | bash
```

Automatically downloads the latest Apple Silicon build, installs `VelocityDM.app` to `/Applications`, clears macOS quarantine flags, and launches VelocityDM cleanly on **M1 / M2 / M3 / M4**.

#### Option 2 — Manual `.dmg` Download

1. Download **`VelocityDM-*-macOS-AppleSilicon.dmg`** from [GitHub Releases](https://github.com/BagusSedana/VelocityDM/releases/latest).
2. Open the `.dmg` and drag **VelocityDM.app** into **Applications**.
3. **First launch (ad-hoc signed open-source build):** Because browser downloads receive macOS `com.apple.quarantine`, **macOS 15 Sequoia / 26 Tahoe** displays *"VelocityDM" Not Opened* (Apple removed the old right-click → Open shortcut in macOS 15+). Allow it once using either method:
   - **Fastest (Terminal, once):**
     ```bash
     xattr -cr /Applications/VelocityDM.app
     ```
   - **Without Terminal (macOS 15+ / 26):** Click **Done** → open **System Settings → Privacy & Security** → scroll to **Security** → click **Open Anyway** next to `"VelocityDM" was blocked...`. *(On macOS 14 Sonoma or earlier, right-click `VelocityDM.app` → **Open** → **Open** still works.)*

*(Optional)* VelocityDM automatically downloads standalone `yt-dlp` and `ffmpeg` into its app data folder on first media download — or you can pre-install via Homebrew (automatically detected from `/opt/homebrew/bin`):
```bash
brew install ffmpeg yt-dlp
```
---

<a id="how-to-use"></a>
## How to Use

### 1. Direct Links, Google Drive, YouTube & Instagram (Quick-Paste Bar)

1. Copy any supported URL and paste it into the top **Quick-Paste Command Bar** (`Ctrl+N` / `Cmd+N`).
2. For media platforms (**YouTube, Instagram, TikTok, SoundCloud, Vimeo, etc.**), 1-click format pills appear immediately below the bar:
   - **`Best MP4`** · **`1080p MP4`** · **`720p MP4`** · **`Audio MP3`** · **`Audio M4A`** · **`Auto`**
3. Click **Download** (or click **Details** / `Ctrl+Shift+N` to customize folder, connections, filename, or queue).

> **Media Engine Setup (1-Click):** On first YouTube/Instagram download, VelocityDM auto-installs `yt-dlp` and `ffmpeg` automatically. You can also check or update both anytime under **Options → Media & mirrors → Install yt-dlp + ffmpeg**.

### 2. What Works via Direct Paste vs. Browser Extension?

| Source Type | How to Download |
| :--- | :--- |
| **Direct files** (`.zip`, `.rar`, `.exe`, `.iso`, `.mp4`, `.m3u8`) | Paste URL directly into VelocityDM |
| **Google Drive** public share links (`drive.google.com/file/d/...`) | Paste URL directly into VelocityDM (auto-bypasses large-file scan page) |
| **YouTube / YouTube Music / SoundCloud / TikTok / Vimeo / X / Reddit** | Paste URL → choose MP4 or MP3 → click **Download** |
| **Instagram** Reels, Videos, Single Photo Feeds & Multi-Slide Carousels | Paste `/reel/...` or `/p/...` URL → downloads video, full-res `.jpg`, or all carousel slides |
| **HTML `<video>` wrapper pages** (e.g. `cdn.vifey.de/...mp4`) | Paste URL directly — VelocityDM unwraps the embedded `<source>` MP4 automatically |
| **File hosts with CAPTCHA / countdown / login** (e.g. Workupload, MediaFire web pages, game/app portals) & **JS SPA video players** | Open in **Chrome / Edge / Brave** with the **VelocityDM Extension** paired, complete any verification on the page, then click Download — VelocityDM catches the real file + browser cookies automatically |
| **Spotify** (`open.spotify.com`) | DRM streams are **not** bypassed; VelocityDM displays 1-click **Search on YouTube** / **Search on SoundCloud** shortcuts using Spotify's public track title |

### 3. Batch Downloads & Daily Scheduler

- **Batch Downloads:** Click **Batch** in the toolbar to paste a list of URLs or expand numeric ranges like `https://example.com/archive.part[01-10].rar`.
- **Queues & Scheduler:** Click **Scheduler** to assign tasks to queues, configure daily start/stop windows, and trigger post-queue actions (**Exit app**, **Sleep**, **Hibernate**, or **Shutdown**).

---

<a id="browser-extension"></a>
## Browser Extension (Chrome / Edge / Brave)

Install once so browser downloads (apps, games, archives, authenticated downloads) and page videos hand off straight into VelocityDM with full session cookies:

1. Download and unzip **`VelocityDM-Browser-Extension-MV3.zip`** from [GitHub Releases](https://github.com/BagusSedana/VelocityDM/releases/latest) (or use `extension/dist` when building from source).
2. Open `chrome://extensions` (or `edge://extensions` / `brave://extensions`).
3. Enable **Developer mode** (top right) → click **Load unpacked** → select the extracted folder.
4. In VelocityDM desktop, open **Options → Browser extension** and click **Copy code** (`VDM-XXXX-XXXX`).
5. Click the **VelocityDM** icon in your browser toolbar, paste the pairing code, and click **Connect**.

**Extension features:**
- Automatic download interception with `Cookie`, `Referer`, and `User-Agent` forwarding
- Hold **`Alt`** while clicking any link to bypass VelocityDM and use the browser's default downloader
- Floating video / HLS `.m3u8` **Media Sniffer** overlay on playing `<video>` elements
- Right-click **Download with VelocityDM** context menu
- Local WebSocket Bridge (`127.0.0.1:17320..17324`) protected by Origin checks, 40-bit pairing code, and 5-attempt brute-force lockout

---

<a id="security-shield"></a>
## Fast 3-Layer Security Shield

VelocityDM verifies every completed download automatically **without slowing down large videos or MP3s**:

| Layer | Latency | What It Inspects | Applies To |
| :--- | :--- | :--- | :--- |
| **Layer 1: Local Inspection** | **`< 2 ms`** | Magic-byte vs. extension spoofing (catches `.exe` / ELF / Mach-O / scripts disguised as `.mp4`, `.mp3`, `.pdf`), double extensions (`movie.mp4.exe`), Unicode RTLO (`U+202E`) stripping, unexpected HTML-as-binary warnings, and OS Mark-of-the-Web (`:Zone.Identifier` on Windows / `com.apple.quarantine` on macOS). | Every file |
| **Layer 2: Hash Reputation** | **`~150 ms`** | Streaming local SHA-256 lookup against **MalwareBazaar** (free, zero API key) + optional **VirusTotal v3** API key. **Zero file bytes are ever uploaded.** | Every file |
| **Layer 3: Selective OS AV** | **Smart / Selective** | Runs **Windows Defender CLI (`MpCmdRun.exe`)** silently with `CREATE_NO_WINDOW` *only* on risky binaries (`.exe`, `.msi`, scripts, archives, or spoofed files). Clean verified `.mp4` / `.mp3` / `.jpg` skip heavy AV scans completely. | Risky binaries & archives only |

- Files flagged **`Malicious`** are blocked from accidental double-click opening and present a 1-click **Delete threat** button.
- Configure toggles or add an optional VirusTotal API key under **Options → Security shield**.

---

<a id="architecture"></a>
## Architecture

```mermaid
flowchart LR
    subgraph Clients["User Interfaces"]
        UI["Tauri v2 Desktop App<br/>(React 19 + TypeScript + Tailwind v4)"]
        EXT["Chrome / Edge / Brave<br/>MV3 Extension"]
    end

    subgraph Core["Rust Engine (crates/core — tokio)"]
        TS["TaskService & Scheduler<br/>(SQLite WAL + .vdmmeta)"]
        WS["Authenticated Local WS Bridge<br/>(127.0.0.1:17320..17324)"]
        subgraph Packs["Protocol Feature Packs"]
            HTTP["HttpPack (10)<br/>32x Work-Stealing + HTML Unwrap"]
            HLS["HlsPack (20)<br/>Parallel .m3u8 + FFmpeg Remux"]
            GD["GoogleDrivePack (25)<br/>Share & Virus-Confirm Resolver"]
            YT["YtDlpPack (30)<br/>YouTube, IG Video/Feed + OS-DNS Proxy"]
        end
        SEC["3-Layer Security Shield<br/>(Magic Bytes · SHA-256 · Selective AV)"]
    end

    UI <-->|Tauri IPC & Events| TS
    EXT <-->|Pairing Code Auth + Cookies| WS
    WS --> TS
    TS --> Packs
    Packs -->|Zero-Merge Positional I/O| Disk[("Local Disk")]
    Disk --> SEC
```

---

## Build from Source

**Prerequisites:** Rust stable (`rustup`), Node.js 22+, and platform Tauri v2 prerequisites (WebView2 on Windows; Xcode Command Line Tools on macOS).

```bash
# Clone repository
git clone https://github.com/BagusSedana/VelocityDM.git
cd VelocityDM

# Install dependencies (desktop + browser extension)
npm ci
npm --prefix extension ci

# Run all automated tests (Rust 50 tests + Frontend & Extension 19 tests)
cargo test --workspace
npm test
npm --prefix extension test

# Build browser extension bundle (outputs to extension/dist)
npm --prefix extension run build

# Build production desktop app
npx tauri build
```

---

## License

VelocityDM is **source-available** under the **[PolyForm Noncommercial License 1.0.0](LICENSE)** — Copyright © 2026 [BagusSedana](https://github.com/BagusSedana).

- ✅ **Allowed (noncommercial):** personal use, study, research, teaching, hobby projects, and noncommercial forks or modifications.
- 📌 **Credit is required:** any copy, fork, or modified version must keep the `LICENSE` file and its `Required Notice:` line, and clearly credit **[@BagusSedana](https://github.com/BagusSedana)** with a link to this repository.
- 💼 **Commercial use requires written permission:** selling, bundling into a paid product or service, or any use for commercial advantage needs prior approval. Open an [issue](https://github.com/BagusSedana/VelocityDM/issues) to request permission.

> Releases up to and including **v0.2.9** were published under the MIT License; copies obtained under those releases remain under MIT. All later versions are licensed under PolyForm Noncommercial 1.0.0.
