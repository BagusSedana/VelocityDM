<div align="center">

<img src="docs/assets/hero-banner.png" alt="VelocityDM — Faster downloads, zero compromise." width="860" />

<br />
<br />

**Download manager modern berkecepatan tinggi berbasis Rust untuk Windows & macOS Apple Silicon.**
<br />
Paste link apa saja atau tangkap download otomatis dari Chrome, Edge & Brave — tanpa jeda penggabungan file dan dilindungi Security Shield 3-lapis.

<br />

[![Build & Release](https://img.shields.io/github/actions/workflow/status/BagusSedana/VelocityDM/build-release.yml?label=Build%20%26%20Release&logo=github)](https://github.com/BagusSedana/VelocityDM/actions)
[![Release](https://img.shields.io/github/v/release/BagusSedana/VelocityDM?label=release&color=2f7cf6)](https://github.com/BagusSedana/VelocityDM/releases/latest)
[![License: PolyForm Noncommercial](https://img.shields.io/badge/license-PolyForm%20Noncommercial-f59e0b)](LICENSE)
[![Platforms](https://img.shields.io/badge/platform-Windows%20x64%20%7C%20macOS%20M1%E2%80%93M4-0ea5e9)](https://github.com/BagusSedana/VelocityDM/releases/latest)
[![Rust + Tauri v2](https://img.shields.io/badge/stack-Rust%20%2B%20Tauri%20v2-f97316?logo=rust)](Cargo.toml)

<br />

<a href="#arsitektur"><img src="docs/assets/card-engine.svg" alt="Rust Core Engine — 32x Zero-Merge I/O" height="66" /></a>
&nbsp;
<a href="#keamanan-3-lapis"><img src="docs/assets/card-shield.svg" alt="3-Layer Protection — Security Shield (<2ms)" height="66" /></a>
&nbsp;
<a href="#instalasi"><img src="docs/assets/card-platforms.svg" alt="Native Cross-Platform — Windows + Mac M3 Pro" height="66" /></a>

<br />
<br />

<img src="docs/assets/ecosystem-strip.svg" alt="Mendukung YouTube, Instagram, Google Drive, TikTok, SoundCloud, Vimeo, HLS .m3u8, Bilibili, Twitch, X, Reddit, Chrome, Edge, Apple Silicon, Windows x64" width="820" />

<br />
<br />

[Instalasi](#instalasi) •
[Cara Pakai](#cara-pakai) •
[Keamanan 3-Lapis](#keamanan-3-lapis) •
[Extension Browser](#extension-browser) •
[Arsitektur](#arsitektur) •
[Rilis Terbaru](https://github.com/BagusSedana/VelocityDM/releases/latest)

[English](README.md) • **Bahasa Indonesia**

</div>

---

## Tampilan Aplikasi

<div align="center">
  <img src="docs/assets/app-showcase.png" alt="Tampilan Dark Mode VelocityDM" width="840" />
</div>

> **VelocityDM** adalah aplikasi download manager lintas platform yang terinspirasi dari Internet Download Manager (IDM) dan Ghost Downloader 3 — dibangun dengan engine asinkron **Rust (`tokio`)**, **Tauri v2**, **React 19 + Tailwind CSS v4**, serta **Extension Chrome / Edge / Brave (Manifest V3)**.

---

## Fitur Utama

| Fitur | Penjelasan |
| :--- | :--- |
| **Adding Instan (~1 ms)** | Paste link dan klik Download — langsung masuk daftar unduhan dalam **~1 ms** tanpa menunggu loading lama, sementara ekstraksi media berjalan di latar belakang. |
| **Engine 32-Segmen Zero-Merge** | Hingga **32 koneksi paralel** dengan *dynamic work-stealing* menulis langsung ke offset disk (`seek_write` + NTFS sparse di Windows, `write_at` di macOS) — tidak ada jeda penggabungan file saat selesai 100%. |
| **Download Universal (Non-DRM)** | Direct HTTP/HTTPS, **Google Drive** (otomatis melewati konfirmasi file besar), **YouTube & YouTube Music** (MP4 HD & MP3 320k/M4A), **Instagram** (Reels, Video, Feed Foto resolusi penuh & Carousel multi-slide), TikTok, SoundCloud, Vimeo, Bilibili, Twitch, X/Twitter, Reddit, **HLS `.m3u8`**, serta **halaman player HTML `<video>`**. |
| **Security Shield 3-Lapis Cepat** | Deteksi pemalsuan ekstensi/magic-byte (`<2 ms`), cek reputasi hash SHA-256 via **MalwareBazaar / VirusTotal** tanpa upload file, dan **scan AV selektif** hanya untuk file berisiko agar download MP4/MP3 tetap ngebut. |
| **Auto-Install `yt-dlp` + `ffmpeg`** | Mengunduh dan memasang `yt-dlp` & `ffmpeg` otomatis 1-klik di Windows maupun macOS Apple Silicon, dilengkapi **OS-DNS tunnel lokal** agar terbebas dari error DNS ISP/DoH. |
| **Integrasi Browser (MV3)** | Menangkap klik download dari Chrome / Edge / Brave lengkap dengan **`Cookie`, `Referer`, dan `User-Agent`** untuk situs file-host dengan CAPTCHA/login serta pemutar video JavaScript. |
| **Resume Aman & Scheduler** | Checkpoint `.vdmmeta` atomik + SQLite WAL, validasi `ETag`/`Last-Modified`, fitur **Refresh address** untuk link kadaluarsa, antrean jadwal harian, dan pembatas kecepatan live. |

---

<a id="instalasi"></a>
## Instalasi

Unduh installer resmi dari halaman **[GitHub Releases](https://github.com/BagusSedana/VelocityDM/releases/latest)**.

### Windows (x64)

| File Installer | Keterangan |
| :--- | :--- |
| `VelocityDM_*_x64-setup.exe` | Installer standar Windows (membuat shortcut Start Menu) |
| `VelocityDM_*_x64_en-US.msi` | Paket installer MSI |
| `VelocityDM-*-Windows-x64-portable.exe` | Versi portable 1 file `.exe` (langsung double-click tanpa install) |

### macOS Apple Silicon (M1 / M2 / M3 / M4)

#### Opsi 1 — Install 1 Baris via Terminal *(Direkomendasikan — bebas warning Gatekeeper di macOS 15 Sequoia / 26 Tahoe)*

```bash
curl -fsSL https://raw.githubusercontent.com/BagusSedana/VelocityDM/main/scripts/install-macos.sh | bash
```

Otomatis mengunduh rilis Apple Silicon terbaru, memasang `VelocityDM.app` ke `/Applications`, membersihkan karantina macOS, dan langsung membuka aplikasi tanpa popup di **M1 / M2 / M3 / M4**.

#### Opsi 2 — Unduh `.dmg` Manual

1. Unduh **`VelocityDM-*-macOS-AppleSilicon.dmg`** dari [GitHub Releases](https://github.com/BagusSedana/VelocityDM/releases/latest).
2. Buka `.dmg` lalu geser **VelocityDM.app** ke folder **Applications**.
3. **Saat pertama kali dibuka (build open-source ad-hoc signed):** File `.dmg` yang diunduh lewat browser otomatis mendapat flag karantina macOS sehingga **macOS 15 Sequoia / 26 Tahoe** menampilkan popup *"VelocityDM" Not Opened* (Apple sudah menghapus cara lama klik kanan → Open sejak macOS 15+). Izinkan sekali saja dengan salah satu cara berikut:
   - **Paling cepat (Terminal, sekali saja):**
     ```bash
     xattr -cr /Applications/VelocityDM.app
     ```
   - **Tanpa Terminal (macOS 15+ / 26):** Klik **Done** → buka **System Settings → Privacy & Security** → scroll ke bagian **Security** → klik **Open Anyway** di sebelah pesan `"VelocityDM" was blocked...`. *(Di macOS 14 Sonoma ke bawah, cara lama klik kanan `VelocityDM.app` → **Open** → **Open** masih berlaku.)*

*(Opsional)* `yt-dlp` dan `ffmpeg` akan terpasang otomatis saat pertama kali download media, atau bisa dipasang lebih dulu via Homebrew:
```bash
brew install ffmpeg yt-dlp
```
---

<a id="cara-pakai"></a>
## Cara Pakai

### 1. Paste Link Langsung (Quick-Paste Bar)

1. Copy link apa saja lalu paste di kolom URL paling atas (`Ctrl+N` / `Cmd+N`).
2. Untuk link media (**YouTube, Instagram, TikTok, SoundCloud, Vimeo, dll.**), tombol pil format langsung muncul di bawah kolom URL:
   - **`Best MP4`** · **`1080p MP4`** · **`720p MP4`** · **`Audio MP3`** · **`Audio M4A`** · **`Auto`**
3. Klik **Download** (atau klik **Details** untuk memilih folder simpan, jumlah koneksi, nama file, atau antrean).

> Kamu juga bisa mengecek atau memperbarui `yt-dlp + ffmpeg` kapan saja di **Options → Media & mirrors → Install yt-dlp + ffmpeg**.

### 2. Panduan Sumber Link (Paste Langsung vs. Extension Browser)

| Jenis Sumber | Cara Download |
| :--- | :--- |
| **Direct link file/video** (`.zip`, `.rar`, `.exe`, `.iso`, `.mp4`, `.m3u8`) | Paste link langsung di VelocityDM |
| **Google Drive** publik (`drive.google.com/file/d/...`) | Paste link langsung di VelocityDM |
| **YouTube / YouTube Music / SoundCloud / TikTok / X / Reddit** | Paste link → pilih MP4 / MP3 → klik **Download** |
| **Instagram** (Video, Reels, Feed Foto & Carousel Multi-Slide) | Paste link `/reel/...` atau `/p/...` → otomatis unduh video MP4, foto JPG resolusi asli, atau seluruh slide carousel |
| **Halaman player video HTML** (mis. `cdn.vifey.de/...mp4`) | Paste link langsung — VelocityDM otomatis mengambil file MP4 aslinya |
| **Situs file-host dengan CAPTCHA / countdown / login** (mis. Workupload, situs download game/aplikasi) & **video player SPA JS** | Buka di **Chrome / Edge / Brave** dengan **Extension VelocityDM** aktif, selesaikan verifikasi di situs lalu klik Download — VelocityDM langsung menangkap file asli beserta cookie browser |
| **Spotify** (`open.spotify.com`) | Audio DRM tidak dibypass; tersedia tombol pintas **Search on YouTube** / **Search on SoundCloud** otomatis dari judul publik lagu |

---

<a id="extension-browser"></a>
## Extension Browser (Chrome / Edge / Brave)

Pasang sekali saja agar semua download file game, aplikasi, arsip, maupun video di browser otomatis masuk ke VelocityDM dengan cookie sesi lengkap:

1. Unduh dan ekstrak **`VelocityDM-Browser-Extension-MV3.zip`** dari [GitHub Releases](https://github.com/BagusSedana/VelocityDM/releases/latest) (atau gunakan folder `extension/dist`).
2. Buka `chrome://extensions` (atau `edge://extensions` / `brave://extensions`).
3. Aktifkan **Developer mode** → klik **Load unpacked** → pilih folder hasil ekstrak.
4. Di VelocityDM desktop, buka **Options → Browser extension** lalu klik **Copy code** (`VDM-XXXX-XXXX`).
5. Klik ikon **VelocityDM** di toolbar browser, paste Pairing Code, lalu klik **Connect**.

---

<a id="keamanan-3-lapis"></a>
## Keamanan 3-Lapis (Security Shield)

Setiap file yang selesai diunduh diperiksa otomatis **tanpa memperlambat download video atau MP3**:

| Lapis | Kecepatan | Pemeriksaan | Berlaku Untuk |
| :--- | :--- | :--- | :--- |
| **Lapis 1: Inspeksi Lokal** | **`< 2 ms`** | Deteksi pemalsuan magic-byte vs ekstensi (mis. `.exe`/script disamarkan jadi `.mp4`/`.mp3`/`.pdf`), ekstensi ganda (`movie.mp4.exe`), karakter tersembunyi Unicode RTLO (`U+202E`), peringatan file HTML palsu, serta Mark-of-the-Web OS (`Zone.Identifier` / `com.apple.quarantine`). | Semua file |
| **Lapis 2: Reputasi Hash** | **`~150 ms`** | Pencocokan SHA-256 lokal ke database malware **MalwareBazaar** (gratis, tanpa API key) + opsional **VirusTotal v3**. **File tidak pernah di-upload ke internet.** | Semua file |
| **Lapis 3: Scan AV Selektif** | **Selektif** | Menjalankan **Windows Defender CLI (`MpCmdRun.exe`)** secara diam-diam *hanya* untuk file berisiko (`.exe`, `.msi`, script, arsip, atau file mencurigakan). File media bersih (`.mp4`, `.mp3`, `.jpg`) langsung lolos instan. | File berisiko saja |

- File terdeteksi **`Malicious`** dikunci dari klik buka tidak sengaja dan dilengkapi tombol 1-klik **Delete threat**.

---

<a id="arsitektur"></a>
## Arsitektur

```mermaid
flowchart LR
    subgraph Clients["Antarmuka Pengguna"]
        UI["Tauri v2 Desktop App<br/>(React 19 + TypeScript + Tailwind v4)"]
        EXT["Extension Chrome / Edge / Brave<br/>(Manifest V3)"]
    end

    subgraph Core["Rust Engine (crates/core — tokio)"]
        TS["TaskService & Scheduler<br/>(SQLite WAL + .vdmmeta)"]
        WS["Local WebSocket Bridge<br/>(127.0.0.1:17320..17324)"]
        subgraph Packs["Protocol Feature Packs"]
            HTTP["HttpPack (10)<br/>32x Work-Stealing + HTML Unwrap"]
            HLS["HlsPack (20)<br/>Parallel .m3u8 + FFmpeg Remux"]
            GD["GoogleDrivePack (25)<br/>Share & Virus-Confirm Resolver"]
            YT["YtDlpPack (30)<br/>YouTube, IG Video/Feed + OS-DNS Proxy"]
        end
        SEC["Security Shield 3-Lapis<br/>(Magic Bytes · SHA-256 · Selective AV)"]
    end

    UI <-->|Tauri IPC & Events| TS
    EXT <-->|Pairing Auth + Cookies| WS
    WS --> TS
    TS --> Packs
    Packs -->|Zero-Merge Positional I/O| Disk[("Penyimpanan Lokal")]
    Disk --> SEC
```

---

## Lisensi

VelocityDM bersifat **source-available** dengan lisensi **[PolyForm Noncommercial License 1.0.0](LICENSE)** — Copyright © 2026 [BagusSedana](https://github.com/BagusSedana).

- ✅ **Boleh (non-komersial):** pemakaian pribadi, belajar, riset, mengajar, proyek hobi, serta fork atau modifikasi non-komersial.
- 📌 **Wajib mencantumkan kredit:** setiap salinan, fork, atau versi modifikasi harus menyertakan file `LICENSE` beserta baris `Required Notice:`, dan mencantumkan kredit ke **[@BagusSedana](https://github.com/BagusSedana)** dengan tautan ke repositori ini.
- 💼 **Penggunaan komersial wajib izin tertulis:** menjual, memasukkan ke produk/jasa berbayar, atau pemakaian untuk keuntungan komersial harus mendapat izin lebih dulu. Ajukan izin lewat [issue](https://github.com/BagusSedana/VelocityDM/issues).

> Rilis sampai dengan **v0.2.9** diterbitkan dengan Lisensi MIT; salinan yang diperoleh dari rilis tersebut tetap berlisensi MIT. Semua versi setelahnya berlisensi PolyForm Noncommercial 1.0.0.
