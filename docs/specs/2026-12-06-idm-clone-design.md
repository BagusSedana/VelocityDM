# Rancangan Proyek: VelocityDM — IDM Clone Beracuan Ghost-Downloader-3 (Rust + Tauri v2)

> **Status:** Draft Rancangan Final (Flagship Architecture) — Siap masuk ke rencana implementasi & setup toolchain setelah disetujui.
> **Workspace:** `e:\Projects\IDMClone` (nama kerja: `VelocityDM` / `IDMClone`, bebas diganti kapan saja).
> **Referensi Utama:** `XiaoYouChR/Ghost-Downloader-3` (arsitektur *engine* modular, *zero-merge chunking*, *feature packs*, *local WebSocket bridge*, *signal/event-driven*) + **Internet Download Manager (IDM)** (kecepatan native, RAM tipis, alur kerja tabel padat, *Queues & Scheduler*, *Progress Dialog* per-segmen, *Floating Drop Basket*, *Refresh Download Address*, tombol *Download this video*).

---

## 1. Mengapa Rust + Tauri v2 Adalah Pilihan Terbaik ("The Best")

Untuk membangun **download manager kelas IDM** yang hidup di *system tray* 24/7, membuka 1–32 koneksi paralel berkecepatan tinggi, dan tetap ringan serta responsif:

| Kriteria | **Rust Core + Tauri v2 (React/TS)** *(Pilihan Utama)* | Go Core + Wails v3 (React/TS) | Python 3.13 + PySide6 (Stack GD3) |
|---|---|---|---|
| **Kecepatan & I/O Engine** | **Terbaik:** Async `tokio` tanpa GC pause & tanpa GIL; *positional write* langsung via Win32 `FileExt::seek_write` | Sangat cepat (goroutines), ada GC ringan | Kencang di `wreq`, ada overhead Python runtime |
| **RAM & Ukuran Binary** | **Terbaik:** Installer ~12–18 MB (WebView2 158 sudah ada di Windows ini), RAM ringan, startup instan | Sangat baik (~15–20 MB), RAM ringan | Lebih berat (~60–80 MB binary, ~80–120 MB RAM) |
| **Multi-Window ala IDM** | **Stabil & Native (Tauri v2):** Main Window, popup *File Info*, *Progress Window* per task, *Floating Drop Basket* transparan | Multi-window baru hadir di Wails v3 (ekosistem masih lebih muda) | Sangat matang (Qt native dialogs) |
| **Integrasi Windows Native** | Win32 API penuh (`windows-rs` + Tauri v2): **Taskbar green progress bar**, Recycle Bin, Sleep/Shutdown, System Tray, Autostart | Baik via `golang.org/x/sys/windows` | Baik via `pywin32` |
| **Ekstensi Browser & Frontend** | **100% TypeScript monorepo:** Desktop UI & Browser Extension MV3 berbagi tipe protokol yang sama | Sama-sama TS untuk UI & Extension | Terpisah (Python UI + TS Extension) |
| **Anti-Bot / TLS Spoofing** | Modular via `HttpTransport` trait: default pure-Rust `reqwest`/`rustls` + opsi upgrade `wreq` (BoringSSL JA3/JA4) | Pure-Go `utls`/`tls-client` tanpa C++ | Prebuilt wheel `wreq` |

> [!IMPORTANT]
> **Kebutuhan Toolchain Satu Kali (Mesin Ini):** Windows ini sudah memiliki `Git 2.56`, `Node v26`, `winget`, dan `Microsoft Edge WebView2 158`. Untuk memulai dengan Rust + Tauri v2, kita hanya perlu memasang **Rust (`rustup`)** dan **Visual Studio C++ Build Tools (MSVC)** lewat `winget` di langkah awal Fase 1.

> [!NOTE]
> **Implementasi Clean-Room:** `Ghost-Downloader-3` berlisensi **GPLv3**. Seluruh kode proyek ini ditulis bersih dari nol (*clean-room*) dalam Rust & TypeScript sehingga kamu bebas penuh menentukan lisensi (MIT / Apache-2.0 / komersial / privat).

---

## 2. Tujuan, Non-Tujuan, dan Anti-Goals

### Tujuan (Goals)
1. **Engine HTTP/HTTPS Berkecepatan Tinggi:** 1–32 segmen paralel, *in-place positional write* (**tanpa tahap merge**), *dynamic work-stealing* (segmen selesai langsung membelah segmen lambat), dan *pause/resume* aman lintas restart/crash.
2. **Pengalaman IDM Klasik dalam Balutan Modern:** Layout workstation padat (Light/Dark Windows 11), auto-kategorisasi file, *Queues & Scheduler*, *Speed Limiter* live, *Batch Download*, *Clipboard Monitor*, *Refresh Download Address (Relink)*, *Taskbar Progress Overlay*, *System Tray*, dan *Floating Drop Basket*.
3. **Integrasi Browser Andal:** Ekstensi Chrome/Edge/Brave (Manifest V3) untuk mencegat unduhan otomatis lengkap dengan cookies/headers/UA sesi login, *media sniffer* (MP4/M3U8/DASH), dan tombol mengambang *"Download this video"*.
4. **Arsitektur Modular (*Download Packs*):** Core HTTP tetap bersih dan ringan; dukungan HLS/DASH, `yt-dlp`, FTP, hingga BitTorrent (`librqbit` pure Rust) dapat ditambah sebagai *pack* terpisah.

### Non-Tujuan (Non-Goals di v1)
- Fokus utama **Desktop Windows** dulu (arsitektur Rust + Tauri v2 tetap siap dibawa ke macOS/Linux kapan pun).
- Tidak membuat *Site Grabber* (website crawler penuh) di v1.
- Tidak mewajibkan FFmpeg terpasang manual untuk fungsi dasar HTTP (FFmpeg hanya dipakai saat muxing HLS/DASH/yt-dlp di Fase 3–4 dan bisa diunduh otomatis secara opsional).

### Anti-Goals
- **Tahap "Merging files..."** yang lambat dan boros 2× kapasitas disk setelah mencapai 100%.
- **UI Lag / Re-render Berat** saat puluhan segmen melaju di kecepatan tinggi (event progres di-throttle teratur tiap 150–250 ms dari Rust ke UI).
- **Progres Hilang** ketika aplikasi tertutup mendadak, koneksi putus, atau tautan bertoken kedaluwarsa.

---

## 3. Arsitektur Sistem

Mengadopsi disiplin **Ghost-Downloader-3** (*Engine & Services* memiliki seluruh state, berkomunikasi satu arah via *Events/Signals*, dan tidak pernah tahu-menahu soal UI) yang dipadukan dengan isolasi **Rust Workspace**:

```mermaid
flowchart TB
    subgraph Ext["Browser Extension (TypeScript MV3)"]
        INT["Download Interceptor & Cookie Reader"]
        SNF["Media Sniffer (MP4 / M3U8 / DASH)"]
        OVL["Floating Video Button Overlay"]
    end

    subgraph UI["Tauri v2 Multi-Window UI (React 19 + TS + Tailwind)"]
        MW["Main Window (Toolbar, Sidebar, Virtual Table)"]
        FI["File Info Confirmation Window"]
        PRG["IDM Progress Window (Live Segment Canvas)"]
        BSK["Floating Drop Basket (Always-on-Top)"]
    end

    subgraph Host["Tauri v2 Host (src-tauri)"]
        CMD["IPC Commands & Event Forwarder"]
        WIN["Window Manager, Tray & Taskbar Progress"]
    end

    subgraph Core["Pure Rust Engine (crates/core - Zero UI Dependency)"]
        ENG["Engine Facade & Broadcast Event Bus"]
        TS["TaskService (Lifecycle, Conflict, Relink, Hash)"]
        QS["QueueSchedulerService (Queues, Cron, OS Actions)"]
        CS["CategoryService (Auto Extension Routing)"]
        SL["SpeedLimiter (Token Bucket) & EMA SpeedMeter"]
        BR["BrowserBridgeService (Local WS + Pairing Auth)"]
        PR["PackRegistry (Modular Protocol Packs)"]
        DB["StateStore (SQLite WAL via rusqlite)"]
    end

    subgraph Packs["Protocol Packs & Transport"]
        TR["HttpTransport Trait (reqwest/rustls | opt: wreq)"]
        HP["HttpPack (1-32 Segments + Work-Stealing + SeekWrite)"]
        HLS["HlsDashPack (Phase 3 + Optional FFmpeg)"]
        YTD["YtDlpPack & TorrentPack librqbit (Phase 4)"]
    end

    INT & SNF & OVL -->|"ws://127.0.0.1 + Pairing Token"| BR
    MW & FI & PRG & BSK <-->|"Tauri IPC Invoke & Throttled Events"| CMD
    CMD & WIN <--> ENG
    ENG --> TS & QS & CS & SL & BR & PR
    TS <--> DB
    QS --> TS
    TS --> PR
    PR --> HP & HLS & YTD
    HP --> TR
    SL -.->|"Async Rate Limiting"| HP
```

### Keunggulan Pemisahan `crates/core` vs `src-tauri`
- **`crates/core` 100% independen dari UI/Tauri:** Seluruh mesin unduhan, SQLite, queue, scheduler, dan WebSocket bridge dapat diuji langsung lewat `cargo test -p velocity-core` dalam hitungan detik memakai mock HTTP server lokal (`axum`).
- **`HttpTransport` Trait (Pluggable Anti-Bot):**
  - **Default:** `ReqwestTransport` (`reqwest` + `rustls` + HTTP/2 + HTTP/3 + proxy HTTP/SOCKS5 + injeksi penuh Cookie/Referer/User-Agent dari browser). Pure Rust — compile cepat tanpa CMake/Perl/NASM.
  - **Opsi Pro (`--features tls-impersonate`):** `WreqTransport` (BoringSSL JA3/JA4 real-browser TLS spoofing seperti GD3) tinggal dipasang di balik trait yang sama tanpa mengubah satu baris pun logika segmentasi!

---

## 4. Mekanisme Download Engine HTTP (Zero-Merge + Work-Stealing)

```mermaid
sequenceDiagram
    participant U as User / Browser Extension
    participant TS as TaskService
    participant HP as HttpPack (Tokio)
    participant S as Remote Server
    participant D as Disk (NTFS Sparse File + .vdmmeta)

    U->>TS: Add URL (+ Cookies, Headers, Referer)
    TS->>HP: probe(url, headers)
    HP->>S: HEAD / Range 0-0 via HttpTransport
    S-->>HP: Status, Content-Length, Accept-Ranges, Content-Disposition, ETag
    HP-->>TS: RemoteFile Metadata
    TS->>D: Create Placeholder (NTFS Sparse) & Resolve Name Conflict
    TS->>HP: start(connections = 8)
    par Subworker 0..7 (Tokio Tasks, Disjoint Byte Ranges)
        HP->>S: GET Range: bytes=start-end
        S-->>HP: 206 Partial Content (Strict RFC 9110 Validation)
        HP->>D: FileExt::seek_write(buf, offset) (Direct In-Place, No Merge!)
    end
    Note over HP,D: Dynamic Work-Stealing: Finished worker bisects largest remaining active range (> 512 KB)
    Note over HP,D: Atomic .vdmmeta flush every 1.5s & on Pause/Stop/Shutdown
    HP->>D: All segments complete -> Remove .vdmmeta -> Emit TaskCompleted
```

### Detail Rekayasa Penting
1. **In-Place Positional Write (Zero-Merge & Sparse Allocation):**
   - Di Windows NTFS, file target langsung dibuat sebagai *placeholder* dengan *sparse flag* (`FSCTL_SET_SPARSE` + `set_len`) agar alokasi file 10 GB berlangsung instan tanpa membekukan disk.
   - Setiap *tokio subworker* menulis langsung ke offset byte miliknya menggunakan `std::os::windows::fs::FileExt::seek_write(&file, chunk, offset)` (memetakan langsung ke Win32 `WriteFile` dengan `OVERLAPPED` offset — aman paralel tanpa race condition pointer seek dan **0 tahap file merging** saat 100%).
2. **Dynamic Segment Splitting (*Work-Stealing*):**
   - Setiap subworker menyimpan state rentangnya (`start`, `current`, `end`) yang dilindungi koordinasi atomik ringan.
   - Begitu satu subworker mencapai `current > end`, ia memeriksa subworker aktif dengan sisa `end - current` terbesar. Jika sisa > `512 KB`, rentang dibelah dua di tengah: worker lama berhenti di `mid`, dan worker nganggur langsung membuka koneksi baru untuk `mid + 1 .. old_end`.
3. **Sidecar Resume (`.vdmmeta`) Tahan Mati Lampu:**
   - Menyimpan versi format, `total_size`, `etag`, `last_modified`, dan daftar segmen `(start, current, end)` dalam file ringkas `{target}.vdmmeta`.
   - Ditulis atomik (`write .tmp -> sync_all -> rename`) tiap 1.5 detik serta saat `pause`/`stop`/`app exit`.
4. **Penanganan Edge-Case Server Nyata:**
   - **Validasi RFC 9110 `Content-Range`:** jika server mengabaikan header `Range` dan membalas `200 OK`, engine segera membatalkan worker lain dan turun aman ke mode 1 koneksi tanpa merusak byte.
   - **Ukuran Tidak Diketahui (`chunked`):** otomatis jalan 1 koneksi, menampilkan *downloaded bytes* + kecepatan, dan mendukung tombol *"Stop & Finish"* untuk stream.
   - **Refresh Download Address (Relink ala IDM):** jika terjadi `401`/`403`/`410` (link bertoken kedaluwarsa), pengguna klik **Refresh Download Address** -> membuka halaman sumber (`referer_url`) di browser -> ekstensi menangkap tautan baru -> `probe` memverifikasi kecocokan `file_size` -> URL & headers diperbarui tanpa membuang `.vdmmeta` -> unduhan langsung berlanjut dari byte terakhir.

---

## 5. Rancangan Antarmuka (UI/UX IDM Modern)

Estetika **Modern Windows 11 Workstation** (Light & Dark mengikuti tema OS): mempertahankan kepadatan informasi dan kecepatan klik khas IDM, namun dengan tipografi bersih, ikon tajam, dan visualisasi segmen 60 FPS.

### A. Main Window
```text
+---------------------------------------------------------------------------------------------------+
| [+] Add URL | > Resume | || Stop | [x] Stop All | [Del] Delete | [Clk] Scheduler | [Cfg] Options  |
+----------------------+----------------------------------------------------------------------------+
| CATEGORIES           | [ Search files/URLs... ]  [ Status: All v ]  [ Speed Limit: Off ]          |
|  > All Downloads (12)|----------------------------------------------------------------------------+
|    - Unfinished (2)  | File Name               | Size     | Status     | Time Left | Speed  | Cat |
|    - Finished (10)   |-------------------------|----------|------------|-----------|--------|-----|
|    - Compressed      | ubuntu-24.04.iso        | 5.70 GB  | 64.2% [==] | 02m 14s   | 42.8MB | Prg |
|    - Documents       | lecture-1080p.mp4       | 420 MB   | Paused 31% | --        | 0 B/s  | Vid |
|    - Music           | dataset-archive.tar.zst | 1.20 GB  | Completed  | --        | --     | Cmp |
|    - Programs        | ...                                                                        |
|    - Video           |----------------------------------------------------------------------------+
|  > Batch Download    | Selected: ubuntu-24.04.iso   Save to: D:\Downloads\Programs\               |
|                      | Segments (8): [█████░░][██████░][████░░░][███████][█████░░][███░░][██][██] |
| QUEUES               +----------------------------------------------------------------------------+
|  > Main Queue (2)    | Active: 1 | Total: 42.8 MB/s | Limiter: Off | Extension: Connected         |
|  > Night Queue (0)   +----------------------------------------------------------------------------+
```

### B. Popup "Download File Info" (Tauri Secondary Window)
```text
+---------------------------------------------------------------+
| Download File Info                                        [X] |
+---------------------------------------------------------------+
| URL      : [ https://cdn.example.com/archive.zip            ] |
| Category : [ Compressed v ]   [+]                             |
| Save As  : [ D:\Downloads\Compressed\archive.zip ] [Browse..] |
| Desc     : [                                                ] |
|                                                               |
| [Icon]  File Size: 1.24 GB    Resume capability: Yes (Range)  |
|         Connections: [ 8 v ]  Queue: [ Main Queue v ]         |
+---------------------------------------------------------------+
| [ Download Later ]          [ Start Download ]     [ Cancel ] |
+---------------------------------------------------------------+
```

### C. IDM-Style Download Progress Window (Tauri Multi-Window per Task)
```text
+-------------------------------------------------------------------+
| 64.2% - ubuntu-24.04.iso                                   [_][X] |
+-------------------------------------------------------------------+
| [ Download status ] [ Speed Limiter ] [ Options on completion ]   |
+-------------------------------------------------------------------+
| URL               : https://releases.ubuntu.com/...               |
| Status            : Receiving data...                             |
| File size         : 5.70 GB                                       |
| Downloaded        : 3.66 GB (64.20%)                              |
| Transfer rate     : 42.80 MB/sec                                  |
| Time left         : 0 min 48 sec                                  |
| Resume capability : Yes                                           |
|                                                                   |
| [========================================>                      ] |
|                                                                   |
| Start positions & download progress by connection:                |
| [██████░░|███████░|█████░░░|████████|██████░░|████░░░░|███░░|███] |
|                                                                   |
| No. | Downloaded | Info                                           |
|  1  | 482.1 MB   | Receiving data... (5.4 MB/s)                   |
|  2  | 510.4 MB   | Receiving data... (5.8 MB/s)                   |
| ...                                                               |
+-------------------------------------------------------------------+
| [ << Hide details ]                [ Pause ]           [ Cancel ] |
+-------------------------------------------------------------------+
```

### D. Native Windows Extras
- **Windows Taskbar Progress Bar:** Ikon aplikasi di taskbar Windows menampilkan bar progres hijau real-time untuk total unduhan aktif (kuning saat paused, merah saat error) — persis rasa IDM!
- **System Tray + Floating Drop Basket:** Jendela mini transparan *always-on-top* di pojok layar untuk *drag-and-drop* link & melihat grafik kecepatan mini.

---

## 6. Desain Browser Extension (TypeScript Manifest V3)

1. **Auto Download Interception:** Menangkap unduhan melalui `chrome.downloads.onDeterminingFilename`, disaring oleh daftar ekstensi, ukuran minimal, *domain blacklist*, atau *bypass* cepat dengan menahan tombol `Alt`.
2. **Session Context Forwarding:** Mengambil `chrome.cookies.getAll`, `Referer`, dan `User-Agent` lalu mengirimkannya ke Desktop App agar tautan berlogin langsung sukses.
3. **Media Sniffer & Floating "Download this video" Button:**
   - Memantau respons jaringan (`webRequest`) untuk `.mp4`, `.webm`, `.m3u8`, `.mpd`, dan pasangan video/audio DASH.
   - Menyuntikkan tombol mengambang khas IDM di sudut pemutar `<video>` dengan dropdown pilihan kualitas/ukuran.
4. **Bridge WebSocket Lokal Aman (`ws://127.0.0.1:<port>`):**
   - Port kandidat (`17320..17324`), validasi `Origin` ekstensi, serta **pairing token** 1-klik sehingga website berbahaya tidak dapat menyuntikkan unduhan ke port lokal.

---

## 7. Struktur Direktori Monorepo

```text
e:\Projects\IDMClone\
├── Cargo.toml                        # Rust Workspace root
├── package.json                      # Frontend (React/Vite) & Extension scripts
├── docs\specs\
│   └── 2026-12-06-idm-clone-design.md
├── crates\
│   └── core\                         # Pure Rust Engine (zero UI dependency)
│       ├── Cargo.toml
│       ├── src\
│       │   ├── lib.rs
│       │   ├── engine.rs             # Engine facade + broadcast EventBus
│       │   ├── models.rs             # Task, Segment, Queue, Category, RemoteFile
│       │   ├── events.rs             # EngineEvent enum
│       │   ├── storage.rs            # SQLite WAL (rusqlite)
│       │   ├── file_writer.rs        # Win32 seek_write + NTFS sparse + .vdmmeta
│       │   ├── speed_limiter.rs      # Async TokenBucket + EMA SpeedMeter
│       │   ├── transport.rs          # HttpTransport trait (reqwest/rustls | opt: wreq)
│       │   ├── services\
│       │   │   ├── task_service.rs   # Lifecycle, conflict, relink, SHA256/MD5
│       │   │   ├── category_service.rs
│       │   │   ├── queue_service.rs  # Queues, scheduler, concurrency, post-actions
│       │   │   ├── bridge_service.rs # Local WS server (tokio-tungstenite) + pairing
│       │   │   └── pack_registry.rs
│       │   ├── packs\
│       │   │   ├── mod.rs            # DownloadPack trait
│       │   │   ├── http_pack.rs      # Multi-segment HTTP + work-stealing
│       │   │   ├── hls_dash_pack.rs  # Fase 3: M3U8/DASH + optional FFmpeg
│       │   │   └── ytdlp_pack.rs     # Fase 4: yt-dlp sidecar
│       │   └── platform\
│       │       └── windows.rs        # Recycle Bin, Sleep/Shutdown, Autostart, Mutex
│       └── tests\
│           ├── mock_server.rs        # Local axum test server (range, slow, 403, no-range)
│           ├── http_engine_test.rs   # SHA-256 integrity, work-stealing, crash resume
│           ├── queue_storage_test.rs # SQLite WAL, scheduler, category auto-routing
│           └── bridge_test.rs        # WS protocol & pairing security
├── src-tauri\                        # Tauri v2 Desktop Host
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── src\
│       ├── main.rs
│       ├── commands.rs               # IPC commands -> velocity_core::Engine
│       ├── windows.rs                # Multi-window manager (Main, FileInfo, Progress, Basket)
│       └── tray.rs                   # System Tray & Taskbar Progress Bar
├── src\                              # Desktop Frontend (React 19 + TS + Tailwind CSS)
│   ├── windows\                      # MainWindow, FileInfoWindow, ProgressWindow, DropBasket
│   ├── components\                   # TaskTable (virtual), SegmentBar, Modals
│   └── stores\                       # Zustand store synced via Tauri events
├── packages\
│   └── protocol\                     # Shared TS types (Desktop UI <-> Browser Extension)
└── extension\                        # Fase 3: Chrome/Edge MV3 Extension (TS + Vite)
    ├── package.json
    ├── manifest.json
    └── src\
        ├── background\               # Interceptor, cookies, media sniffer, WS client
        ├── content\                  # Floating "Download this video" overlay
        └── popup\                    # Status & active tasks popup
```

---

## 8. Strategi Pengujian & Verifikasi

- **Rust Core Integration Tests (`cargo test -p velocity-core`):**
  - Mock server lokal berbasis `axum` mensimulasikan: unduhan multi-segmen `206`, server tanpa `Range` (`200`), *chunked transfer* tanpa `Content-Length`, 1 segmen dibuat sangat lambat untuk membuktikan *dynamic work-stealing*, pemutusan koneksi mendadak untuk uji *crash recovery* via `.vdmmeta`, verifikasi **SHA-256 byte-for-byte**, akurasi *token-bucket speed limiter*, transisi *Queue/Scheduler*, *Relink* pasca-`403`, dan keamanan *pairing token* WebSocket.
- **Frontend & Protocol Tests (`vitest`):**
  - Uji serialisasi tipe protokol, logika format ukuran/ETA, state store, dan komponen `SegmentBar`.
- **End-to-End Smoke Verification:**
  - Uji aplikasi desktop Tauri v2 berjalan nyata mengunduh file uji, pause/resume lintas restart, dan verifikasi hasil file di disk.

---

## 9. Roadmap Implementasi Bertahap

| Fase | Fokus Utama | Hasil Nyata yang Langsung Bisa Dipakai |
|---|---|---|
| **Fase 1: Toolchain + Rust Core Engine + MVP IDM UI** | Install Rust + MSVC Build Tools; bangun `crates/core` (`HttpPack` 1–32 segmen *zero-merge* + *work-stealing* + `.vdmmeta` resume + SQLite WAL + `CategoryService` + SHA-256) + `src-tauri` + React/TS Main Window (Toolbar, Sidebar Kategori, Tabel Virtual, Detail Pane) + Popup *Download File Info* + *IDM Progress Window* (live segment bar) + Taskbar Progress + Integration Tests | Aplikasi desktop native `.exe` ringan & kencang sudah berjalan di Windows, mendukung multi-segmen *zero-merge*, pause/resume tahan crash, dan visual segmen ala IDM |
| **Fase 2: IDM Power Features** | *Queue & Scheduler* (Main/Custom Queue, jadwal waktu, batas paralel, aksi Sleep/Shutdown) + *Speed Limiter* (global & per-task live) + *Batch Download* (`[001-050]` & impor `.txt`) + *Clipboard Monitor* + *Refresh Download Address (Relink)* + *System Tray* + *Floating Drop Basket* + Light/Dark Theme & Settings lengkap | Pengalaman harian penuh setara fitur inti IDM |
| **Fase 3: Browser Extension & Stream Sniffer** | `BrowserBridgeService` (WebSocket lokal + pairing 1-klik) + Ekstensi Chrome/Edge TypeScript MV3 (auto-intercept + cookies/headers/UA, media sniffer, tombol *"Download this video"*) + `HlsDashPack` (unduh M3U8/DASH + FFmpeg opsional) | Klik link atau putar video di browser langsung ditangkap beserta sesi login & pilihan kualitas |
| **Fase 4: Advanced Packs & Production Release** | `YtDlpPack` (YouTube/Bilibili/playlist/subtitle), opsional `TorrentPack` (`librqbit` pure Rust) / `FtpPack` / `WreqTransport` (BoringSSL TLS spoofing) / `Aria2Rpc`, serta build installer Windows NSIS/MSI final | Produk siap rilis distribusi standalone (~15 MB) dengan ekosistem protokol lengkap |

---

## 10. Konfirmasi Sebelum Mulai Eksekusi

Semua keputusan teknis sudah dikunci ke arsitektur terbaik (**Rust Core + Tauri v2 + React/TypeScript + Extension MV3**). Hanya 1 hal sebelum saya menyusun *implementation plan* detail dan mulai memasang Rust/MSVC + membangun Fase 1:

- **Persetujuan Rancangan & Install Toolchain:** Setuju kita kunci arsitektur **Rust + Tauri v2** ini (termasuk mengizinkan instalasi **Rust `rustup`** dan **Visual Studio C++ Build Tools** lewat `winget`), serta mulai langsung dari **Fase 1**? (Kalau ada nama aplikasi khusus selain `VelocityDM`, sekalian sebutkan saja!)
