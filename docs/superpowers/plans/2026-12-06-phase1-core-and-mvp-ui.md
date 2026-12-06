# VelocityDM Phase 1 (Rust Core Engine & MVP IDM UI) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:subagent-driven-development` (recommended) or `superpowers:executing-plans` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build and verify a working, native Windows desktop download manager (Phase 1 MVP) combining IDM's high-density workflow (toolbar, categories, virtual table, Download File Info popup, per-segment Progress Dialog, Windows Taskbar progress) with Ghost-Downloader-3's signal-driven service architecture and zero-merge in-place multi-segment HTTP engine.

**Architecture:** A Cargo + npm monorepo separating `crates/core` (pure Rust async download engine on `tokio`, SQLite WAL via `rusqlite`, `HttpTransport` trait defaulting to `reqwest`/`rustls`, NTFS sparse in-place `seek_write` without file merging, dynamic segment work-stealing, atomic `.vdmmeta` resume) from `src-tauri` (Tauri v2 multi-window desktop host, IPC, taskbar progress) and `src/` (React 19 + TypeScript + Tailwind CSS desktop UI sharing DTO types in `packages/protocol`). Services own all state and emit one-way `EngineEvent` broadcasts; core never depends on UI.

**Tech Stack:** Rust (stable via `rustup`, MSVC toolchain), Tokio, `reqwest` (`rustls-tls`), `rusqlite` (`bundled`), `axum` (dev mock server), `sha2`, `md-5`, `trash`, `windows-sys`, Tauri v2, React 19, TypeScript, Vite, Tailwind CSS v4, `@tanstack/react-table`, Zustand, Vitest.

**Spec:** [2026-12-06-idm-clone-design.md](file:///e:/Projects/IDMClone/docs/specs/2026-12-06-idm-clone-design.md)

## Global Constraints

- Workspace root is `e:\Projects\IDMClone`; clean-room implementation (no code copied from GPLv3 `Ghost-Downloader-3`).
- `crates/core` MUST have zero dependency on Tauri or any UI crate so all core tests run via `cargo test -p velocity-core`.
- Zero post-download file merging: every HTTP subworker writes directly at its byte offset (`FileExt::seek_write` on Windows).
- Dynamic segment splitting threshold: `MIN_SPLIT_BYTES = 512 * 1024` (512 KiB); configurable connections per task `1..=32` (default `8`).
- Sidecar resume file naming: `{target_path}.vdmmeta`, flushed atomically (`write .tmp -> sync_all -> rename`) every `1500 ms` and on pause/stop/shutdown, deleted on completion or task removal.
- Progress events pushed from Rust to UI MUST be throttled (`200 ms` interval) to avoid UI re-render lag at high speeds.
- All HTTP downloads send `Accept-Encoding: identity` to guarantee uncompressed byte offsets match `Content-Length` and `Content-Range`.
- Target platform for Phase 1 verification: Windows (`x86_64-pc-windows-msvc`), WebView2 runtime already present.

## Review Focus

1. **Tiny (< 512 KiB) and 0-byte files:** Must complete cleanly using 1 segment (or 0 writes for empty file) without range math panics or overlapping segments — pinned in Task 4 (`test_tiny_and_empty_files_complete_cleanly`).
2. **Stale `.vdmmeta` when remote file changed (`ETag` or `file_size` changed on server):** Resuming must detect mismatch and restart cleanly from byte 0 rather than producing a silently corrupted file — pinned in Task 4 (`test_resume_detects_remote_etag_or_size_change`).
3. **Corrupt or truncated `.vdmmeta` after crash/power loss:** Loading must return a typed error (never panic) so callers can recover cleanly — pinned in Task 3 (`test_corrupt_meta_file_returns_error_not_panic`).
4. **Hostile `Content-Disposition` filenames (path traversal `../../evil.exe`, Windows reserved `CON.txt`, illegal chars `a:b?c*.mp4`):** Must sanitize to a safe basename strictly inside `output_folder` — pinned in Task 3 (`test_sanitize_blocks_path_traversal_and_reserved_names`).
5. **Pausing while active transfer/connect is in flight:** Must cancel all subworkers promptly and guarantee zero further writes to target file after `Paused` state is observed — pinned in Task 5 (`test_pause_during_active_transfer_stops_all_writes_cleanly`).

---

## File Structure Map

```text
e:\Projects\IDMClone\
├── .gitignore
├── Cargo.toml
├── package.json
├── tsconfig.json
├── vite.config.ts
├── vitest.config.ts
├── index.html
├── packages/protocol/src/index.ts
├── crates/core/
│   ├── Cargo.toml
│   ├── src/
│   │   ├── lib.rs
│   │   ├── error.rs
│   │   ├── models.rs
│   │   ├── events.rs
│   │   ├── storage.rs
│   │   ├── file_writer.rs
│   │   ├── speed_limiter.rs
│   │   ├── transport.rs
│   │   ├── engine.rs
│   │   ├── packs/
│   │   │   ├── mod.rs
│   │   │   └── http_pack.rs
│   │   └── services/
│   │       ├── mod.rs
│   │       ├── category_service.rs
│   │       ├── pack_registry.rs
│   │       └── task_service.rs
│   └── tests/
│       ├── mock_server.rs
│       ├── storage_category_test.rs
│       ├── file_writer_test.rs
│       ├── http_engine_test.rs
│       └── engine_lifecycle_test.rs
├── src-tauri/
│   ├── Cargo.toml
│   ├── build.rs
│   ├── tauri.conf.json
│   ├── capabilities/default.json
│   ├── icons/ (generated app icon set)
│   └── src/
│       ├── main.rs
│       ├── lib.rs
│       ├── commands.rs
│       ├── windows.rs
│       └── tray.rs
└── src/
    ├── main.tsx
    ├── App.tsx
    ├── index.css
    ├── stores/useEngineStore.ts
    ├── utils/format.ts
    ├── utils/format.test.ts
    ├── components/
    │   ├── SegmentBar.tsx
    │   ├── SegmentBar.test.tsx
    │   └── TaskTable.tsx
    └── windows/
        ├── MainWindow.tsx
        ├── FileInfoWindow.tsx
        └── ProgressWindow.tsx
```

---

### Task 1: Toolchain Installation, Git Init & Monorepo Scaffolding

**Files:**
- Create: `.gitignore`
- Create: `Cargo.toml`
- Create: `crates/core/Cargo.toml`, `crates/core/src/lib.rs`
- Create: `src-tauri/Cargo.toml`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src-tauri/src/main.rs`, `src-tauri/src/lib.rs`
- Create: `package.json`, `tsconfig.json`, `vite.config.ts`, `vitest.config.ts`, `index.html`
- Create: `packages/protocol/src/index.ts`
- Create: `src/main.tsx`, `src/App.tsx`, `src/index.css`

**Interfaces:**
- Consumes: none (bootstrap task)
- Produces: Buildable Cargo workspace (`velocity-core`, `velocity-dm`) and Vite/React/TS/Vitest frontend workspace with shared `packages/protocol/src/index.ts`.

- [ ] **Step 1: Install Rust (`rustup`) and Visual Studio C++ Build Tools (MSVC) if missing**

Run in PowerShell:
```powershell
winget install --id Rustlang.Rustup -e --accept-source-agreements --accept-package-agreements
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-source-agreements --accept-package-agreements --override "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```
Verify with a fresh PATH check: `rustc --version` and `cargo --version` print stable Rust (`1.80+`) and `x86_64-pc-windows-msvc` target is active.

- [ ] **Step 2: Initialize Git repository and `.gitignore`**

Run `git init` in `e:\Projects\IDMClone`. Create `.gitignore` ignoring `/target`, `node_modules/`, `dist/`, `*.vdmmeta`, `*.vdmmeta.tmp`, `*.db`, `*.db-wal`, `*.db-shm`, `.DS_Store`.

- [ ] **Step 3: Create Cargo workspace (`Cargo.toml`), `crates/core/Cargo.toml`, and minimal `crates/core/src/lib.rs`**

Configure workspace members `["crates/core", "src-tauri"]` with edition `"2021"`.
In `crates/core/Cargo.toml` (package `velocity-core`), declare dependencies: `tokio` (`full`), `reqwest` (`rustls-tls`, `stream`, `cookies`, `socks`), `rusqlite` (`bundled`), `serde` (`derive`), `serde_json`, `thiserror`, `uuid` (`v4`, `serde`), `chrono` (`serde`), `futures-util`, `bytes`, `sha2`, `md-5`, `hex`, `trash`, `tracing`, `percent-encoding`, `windows-sys` (`Win32_Storage_FileSystem`, `Win32_System_IO`, `Win32_Foundation`), and dev-dependencies: `axum`, `tempfile`, `tokio-test`.

- [ ] **Step 4: Create npm/Vite/Tailwind/Tauri v2 skeleton and placeholder app icon**

Create `package.json` with `react`, `react-dom`, `zustand`, `@tanstack/react-table`, `lucide-react`, `@tauri-apps/api`, `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-opener`, and devDependencies `typescript`, `vite`, `@vitejs/plugin-react`, `tailwindcss`, `@tailwindcss/vite`, `@tauri-apps/cli`, `vitest`, `@testing-library/react`, `jsdom`.
Generate a crisp PNG/ICO app icon set in `src-tauri/icons/` via a tiny Node script (or `@tauri-apps/cli icon`).
Create minimal `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src-tauri/src/main.rs`, `src-tauri/src/lib.rs`, `index.html`, `src/main.tsx`, `src/App.tsx`, `packages/protocol/src/index.ts`.

- [ ] **Step 5: Verify workspace builds cleanly**

Run:
```powershell
npm install; npm run build; cargo check --workspace
```
Expected: `vite build` produces `dist/` with exit code 0, and `cargo check --workspace` finishes with exit code 0.

- [ ] **Step 6: Commit**

```powershell
git add -A; git commit -m "chore: scaffold Rust + Tauri v2 + React monorepo workspace"
```

---

### Task 2: Domain Models, Events, CategoryService & SQLite WAL StateStore (`crates/core`)

**Files:**
- Create: `crates/core/src/error.rs`
- Create: `crates/core/src/models.rs`
- Create: `crates/core/src/events.rs`
- Create: `crates/core/src/services/mod.rs`
- Create: `crates/core/src/services/category_service.rs`
- Create: `crates/core/src/storage.rs`
- Modify: `crates/core/src/lib.rs`
- Test: `crates/core/tests/storage_category_test.rs`

**Interfaces:**
- Consumes: `velocity-core` crate skeleton from Task 1.
- Produces:
  - `CoreError` (`thiserror` enum: `Io`, `Http`, `Database`, `NameConflict`, `InvalidMeta`, `RelinkMismatch`, `NotFound`, `Cancelled`, `PermanentHttp(u16)`, `Other(String)`).
  - `TaskId = String`, `TaskStatus` (`Waiting`, `Queued`, `Running`, `Paused`, `Completed`, `Failed`), `SegmentStatus` (`Idle`, `Connecting`, `Receiving`, `Finished`, `Failed`), `SegmentState { index: usize, start: u64, current: u64, end: u64, status: SegmentStatus, speed_bps: u64 }`, `RemoteFile { url: String, final_url: String, filename: String, file_size: Option<u64>, supports_range: bool, etag: Option<String>, last_modified: Option<String>, content_type: Option<String> }`, `ConflictPolicy` (`Ask`, `AutoRename`, `OverwriteToTrash`), `ChecksumAlgorithm` (`Sha256`, `Md5`), `Task`, `AddTaskOptions`, `Category`, `AppSettings`.
  - `EngineEvent` enum (serde tagged `type`).
  - `StateStore::open(db_path: &Path) -> Result<Self, CoreError>` with methods `insert_task`, `update_task`, `get_task`, `list_tasks`, `delete_task`, `list_categories`, `upsert_category`, `delete_category`, `add_recent_folder`, `list_recent_folders`, `get_settings`, `save_settings`.
  - `CategoryService::new(store: Arc<StateStore>) -> Result<Self, CoreError>` with `seed_defaults()`, `match_category_for_filename(&self, filename: &str) -> Category`, `resolve_output_folder(&self, category: &Category, default_folder: &Path) -> PathBuf`, `list_categories()`, `upsert_category(...)`.

- [ ] **Step 1: Write failing tests in `crates/core/tests/storage_category_test.rs`**

Write tests asserting:
1. `test_sqlite_wal_mode_and_task_roundtrip`: opens DB in `tempdir`, asserts `PRAGMA journal_mode` returns `"wal"`, inserts a `Task`, closes & reopens `StateStore`, verifies every field (`id`, `url`, `filename`, `status`, `connections`, `headers`, `checksums`) roundtrips identically.
2. `test_builtin_categories_match_extensions_case_insensitively`: seeds defaults (`Compressed`, `Documents`, `Music`, `Programs`, `Video`, `General`), asserts `"ARCHIVE.TAR.GZ"` -> `Compressed`, `"Movie.MKV"` -> `Video`, `"Setup.MSI"` -> `Programs`, `"Song.FLAC"` -> `Music`, `"Report.PDF"` -> `Documents`, `"README"` -> `General`.
3. `test_category_folder_template_resolution`: verifies `{default}\Video` expands using configured default folder, while absolute custom folder `D:\Custom` stays unchanged.
4. `test_recent_folders_dedup_and_order`: adding `A`, `B`, `A` returns `[A, B]` most-recent-first.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p velocity-core --test storage_category_test`
Expected: FAIL (missing modules `models`, `storage`, `services::category_service`).

- [ ] **Step 3: Implement `error.rs`, `models.rs`, `events.rs`, `storage.rs`, and `services/category_service.rs`**

- Use `Mutex<rusqlite::Connection>` inside `StateStore` with `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;`.
- Serialize `headers` (`BTreeMap<String, String>`) and `checksums` (`BTreeMap<String, String>`) as JSON columns inside `tasks`.
- Seed the 6 IDM categories on first open if `categories` table is empty:
  - `compressed`: `.zip .rar .7z .tar .gz .bz2 .xz .zst .iso` (note: keep `.iso` in `programs` or `compressed` consistently — pin `.zip .rar .7z .tar .gz .bz2 .xz .zst` to `compressed`, `.exe .msi .iso .dmg .apk .deb .rpm` to `programs`, `.pdf .doc .docx .xls .xlsx .ppt .pptx .txt .md .csv` to `documents`, `.mp3 .flac .wav .aac .ogg .m4a .opus` to `music`, `.mp4 .mkv .avi .webm .mov .wmv .flv .ts` to `video`, fallback `general`).
- Re-export modules in `crates/core/src/lib.rs`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p velocity-core --test storage_category_test`
Expected: PASS (4 passed, 0 failed).

- [ ] **Step 5: Commit**

```powershell
git add crates/core; git commit -m "feat(core): add domain models, events, category routing, and SQLite WAL store"
```

---

### Task 3: In-Place Positional `FileWriter`, NTFS Sparse Pre-Allocation, `.vdmmeta` Sidecar & Safe Filenames (`crates/core`)

**Files:**
- Create: `crates/core/src/file_writer.rs`
- Modify: `crates/core/src/lib.rs`
- Test: `crates/core/tests/file_writer_test.rs`

**Interfaces:**
- Consumes: `CoreError`, `SegmentState` from Task 2.
- Produces:
  - `sanitize_filename(raw: &str) -> String`
  - `resolve_and_reserve_path(folder: &Path, filename: &str, policy: ConflictPolicy) -> Result<PathBuf, CoreError>` (creates 0-byte placeholder atomically)
  - `meta_path_for(target: &Path) -> PathBuf` (`{target}.vdmmeta`)
  - `ResumeMeta { version: u32, total_size: u64, etag: Option<String>, last_modified: Option<String>, segments: Vec<SegmentState> }` with `save_atomic(&self, path: &Path) -> Result<(), CoreError>`, `load(path: &Path) -> Result<Self, CoreError>`, `remove_if_exists(path: &Path)`
  - `PositionalFileWriter::open_existing(path: &Path, total_size: Option<u64>) -> Result<Self, CoreError>` with `write_at(&self, offset: u64, data: &[u8]) -> Result<(), CoreError>`, `append(&self, data: &[u8]) -> Result<(), CoreError>`, `sync_all(&self) -> Result<(), CoreError>`.

- [ ] **Step 1: Write failing tests in `crates/core/tests/file_writer_test.rs`**

Write tests asserting:
1. `test_sanitize_blocks_path_traversal_and_reserved_names` *(Review Focus #4)*:
   - `"../../Windows/System32/evil.exe"` -> `"evil.exe"` (no path separators)
   - `"CON.txt"` -> `"_CON.txt"`, `"nul"` -> `"_nul"`
   - `"bad:name?*<>|file.mp4   ..."` -> `"bad_name_____file.mp4"`
   - `""` or `"..."` -> `"download"`
2. `test_resolve_conflict_auto_rename_and_ask`:
   - Reserving `"archive.zip"` twice with `AutoRename` creates `"archive.zip"` then `"archive (1).zip"` then `"archive (2).zip"`.
   - Reserving existing file with `Ask` returns `Err(CoreError::NameConflict(_))`.
3. `test_concurrent_positional_writes_zero_merge_sha256`:
   - Generates 2 MiB deterministic buffer, creates placeholder + `PositionalFileWriter::open_existing(path, Some(2_097_152))`, spawns 8 concurrent tokio tasks writing disjoint 256 KiB slices via `write_at` in random order, syncs, and asserts final file's SHA-256 matches original buffer byte-for-byte.
4. `test_resume_meta_atomic_roundtrip`: saves `ResumeMeta`, reloads, asserts exact segment list & ETag match, asserts no leftover `.vdmmeta.tmp` file.
5. `test_corrupt_meta_file_returns_error_not_panic` *(Review Focus #3)*: writes truncated garbage `"{broken json"` to `.vdmmeta`, asserts `ResumeMeta::load` returns `Err(CoreError::InvalidMeta(_))` without panicking.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p velocity-core --test file_writer_test`
Expected: FAIL (`file_writer` module not found).

- [ ] **Step 3: Implement `crates/core/src/file_writer.rs`**

- On Windows, call `DeviceIoControl(handle, FSCTL_SET_SPARSE, ...)` when `total_size.is_some()` (best-effort; ignore if filesystem doesn't support sparse such as FAT32), then `file.set_len(total_size)`.
- Implement `write_at` using `std::os::windows::fs::FileExt::seek_write` in a loop until all bytes in `data` are written (handling short writes). Keep `Arc<std::fs::File>` so multiple tokio workers share the handle cleanly across `spawn_blocking` or direct fast OS calls.
- Implement `save_atomic` by writing JSON to `{meta_path}.tmp`, calling `sync_all()`, and renaming over `{meta_path}` (on Windows `std::fs::rename` replaces existing target atomically on NTFS; fallback to remove+rename if needed).

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p velocity-core --test file_writer_test`
Expected: PASS (5 passed, 0 failed).

- [ ] **Step 5: Commit**

```powershell
git add crates/core; git commit -m "feat(core): implement sparse in-place FileWriter, atomic .vdmmeta, and safe filename resolver"
```

---

### Task 4: `HttpTransport`, `SpeedMeter`, `HttpPack` (Multi-Segment + Dynamic Work-Stealing) & Mock Server Tests (`crates/core`)

**Files:**
- Create: `crates/core/src/transport.rs`
- Create: `crates/core/src/speed_limiter.rs`
- Create: `crates/core/src/packs/mod.rs`
- Create: `crates/core/src/packs/http_pack.rs`
- Modify: `crates/core/src/lib.rs`
- Test: `crates/core/tests/mock_server.rs`
- Test: `crates/core/tests/http_engine_test.rs`

**Interfaces:**
- Consumes: `CoreError`, `RemoteFile`, `SegmentState`, `SegmentStatus`, `PositionalFileWriter`, `ResumeMeta`, `meta_path_for` from Tasks 2–3.
- Produces:
  - `HttpTransport` async trait: `probe(&self, url: &str, headers: &BTreeMap<String, String>) -> Result<RemoteFile, CoreError>` and `open_stream(&self, url: &str, headers: &BTreeMap<String, String>, range: Option<(u64, u64)>) -> Result<HttpStreamResponse, CoreError>`.
  - `ReqwestTransport::new() -> Result<Self, CoreError>` (sets `Accept-Encoding: identity`, desktop Chrome User-Agent default if none provided, RFC 5987 `Content-Disposition` filename extraction, RFC 9110 `Content-Range` parser).
  - `EmaSpeedMeter` (`record_bytes(n)`, `sample() -> (u64, Option<u64>)`) and `TokenBucketLimiter` (`set_limit(bytes_per_sec: u64)`, `acquire(n: usize).await`).
  - `DownloadPack` async trait (`id(&self) -> &'static str`, `priority(&self) -> u32`, `matches(&self, url: &str) -> bool`, `probe(...)`, `run_download(...)`).
  - `HttpPack::new(transport: Arc<dyn HttpTransport>)` implementing `DownloadPack`, with `MIN_SPLIT_BYTES = 512 * 1024`, dynamic work-stealing, periodic `1500 ms` `.vdmmeta` flush, `CancellationToken` / `watch::Receiver<bool>` cooperative pause/cancel, and progress callback emitting live `Vec<SegmentState>` + total downloaded bytes + speed.

- [ ] **Step 1: Build local mock HTTP test server in `crates/core/tests/mock_server.rs`**

Expose `MockServer::start().await` returning base URL and helpers for:
- `GET/HEAD /file/{size}`: deterministic content (`sha256_of_pattern(size)`), full RFC 9110 `Range` + `206 Partial Content` + `Accept-Ranges: bytes` + `ETag: "v1-{size}"`.
- `GET/HEAD /mutable/{size}`: serves `"v1"` then after `server.bump_etag()` serves different bytes with `"v2"` ETag (for stale resume verification).
- `GET/HEAD /slow-first/{size}`: honors `Range`, adds 40ms delay per 32 KiB chunk ONLY when `start == 0`, full speed on all other ranges (deterministic work-stealing test).
- `GET/HEAD /no-range/{size}`: ignores `Range`, always returns `200 OK` without `Accept-Ranges`.
- `GET/HEAD /chunked/{size}`: streams response with no `Content-Length`.
- `GET /status/{code}`: returns specified HTTP status (`403`, `404`, `500`).
- `GET/HEAD /disposition`: returns `Content-Disposition: attachment; filename*=UTF-8''laporan%20akhir%202026.pdf`.

- [ ] **Step 2: Write failing tests in `crates/core/tests/http_engine_test.rs`**

Write 8 deterministic tests against `MockServer`:
1. `test_probe_extracts_rfc5987_utf8_filename_and_range_support`
2. `test_multi_segment_zero_merge_sha256` (4 MiB, 8 connections, SHA-256 matches, `.vdmmeta` removed after completion)
3. `test_dynamic_work_stealing_beats_slow_worker` (4 MiB, 4 connections on `/slow-first`, asserts work-stealing occurred — final segment count > 4 — and SHA-256 matches)
4. `test_pause_and_resume_preserves_progress_and_sha256` (cancels after >= 25% received, verifies `.vdmmeta` exists with non-zero progress, resumes, verifies remaining bytes downloaded cleanly and SHA-256 matches)
5. `test_fallback_when_server_ignores_range_header` (2 MiB on `/no-range`, verifies clean 200 fallback and SHA-256 matches)
6. `test_unknown_content_length_stream` (512 KiB on `/chunked`, verifies completion & SHA-256 matches)
7. `test_tiny_and_empty_files_complete_cleanly` *(Review Focus #1)* (0 bytes and 1024 bytes with `connections = 8`, both succeed cleanly and match SHA-256)
8. `test_resume_detects_remote_etag_or_size_change` *(Review Focus #2)* (pauses on `/mutable/2097152`, calls `server.bump_etag()`, resumes -> detects ETag mismatch, resets segments to fresh full download, final SHA-256 matches new v2 bytes cleanly!)
9. `test_permanent_403_fails_fast_and_preserves_meta` (verifies `CoreError::PermanentHttp(403)` without retry loop and keeps `.vdmmeta` on disk)

- [ ] **Step 3: Run tests to verify they fail**

Run: `cargo test -p velocity-core --test http_engine_test`
Expected: FAIL (missing `transport`, `speed_limiter`, `packs`).

- [ ] **Step 4: Implement `transport.rs`, `speed_limiter.rs`, `packs/mod.rs`, and `packs/http_pack.rs`**

Key algorithm details for `http_pack.rs`:
- **Work-stealing coordinator:** Hold `segments: Vec<SegmentState>` behind `Arc<tokio::sync::Mutex<CoordinatorState>>` plus a per-segment `Arc<AtomicU64>` storing its live `end` bound (so active receive loops check `current >= atomic_end.load(Ordering::Acquire)` on every chunk without locking the mutex!).
- When a worker finishes (`current > end`), acquire mutex -> scan active segments for max `(seg.end - seg.current)` -> if `remaining >= MIN_SPLIT_BYTES`, compute `mid = seg.current + remaining / 2`, store `mid` into target's `AtomicU64` and `seg.end`, append new segment `(index = next_idx, start = mid + 1, current = mid + 1, end = old_end)`, and immediately loop the finished worker onto the new segment!
- **Resume validation:** If `.vdmmeta` exists on start, compare `meta.total_size == remote.file_size` and (when both present) `meta.etag == remote.etag`. On mismatch, discard stale `.vdmmeta`, truncate/reset file, and start fresh segments.
- **200 OK fallback guard:** If a worker requested `Range` and receives HTTP `200` (not `206`), or `Content-Range` fails RFC 9110 validation (`start` mismatch), cancel sibling workers via child cancel token and fall back cleanly to single-stream download on worker 0.

- [ ] **Step 5: Run tests to verify all 9 pass**

Run: `cargo test -p velocity-core --test http_engine_test`
Expected: PASS (9 passed, 0 failed).

- [ ] **Step 6: Commit**

```powershell
git add crates/core; git commit -m "feat(core): implement HttpTransport, SpeedMeter, and zero-merge work-stealing HttpPack"
```

---

### Task 5: `PackRegistry`, `TaskService`, Checksum, Relink & `Engine` Facade (`crates/core`)

**Files:**
- Create: `crates/core/src/services/pack_registry.rs`
- Create: `crates/core/src/services/task_service.rs`
- Create: `crates/core/src/engine.rs`
- Modify: `crates/core/src/services/mod.rs`, `crates/core/src/lib.rs`
- Test: `crates/core/tests/engine_lifecycle_test.rs`

**Interfaces:**
- Consumes: `StateStore`, `CategoryService`, `DownloadPack`, `HttpPack`, `resolve_and_reserve_path`, `meta_path_for`, `EngineEvent` from Tasks 2–4.
- Produces:
  - `Engine::open(data_dir: PathBuf) -> Result<Arc<Self>, CoreError>`
  - `Engine::subscribe(&self) -> broadcast::Receiver<EngineEvent>`
  - `Engine::probe_url(&self, url: &str, headers: BTreeMap<String, String>) -> Result<RemoteFile, CoreError>`
  - `Engine::add_task(&self, opts: AddTaskOptions) -> Result<Task, CoreError>` (auto-categorizes if not given, resolves filename & conflict placeholder, inserts to SQLite, optionally starts immediately if `opts.start_immediately`)
  - `Engine::start_task(&self, id: &str) -> Result<(), CoreError>`
  - `Engine::pause_task(&self, id: &str) -> Result<(), CoreError>`
  - `Engine::pause_all(&self) -> Result<(), CoreError>`
  - `Engine::remove_task(&self, id: &str, delete_files: bool) -> Result<(), CoreError>` (always deletes `.vdmmeta`; deletes target file only when `delete_files == true` or file is 0-byte placeholder)
  - `Engine::verify_checksum(&self, id: &str, algo: ChecksumAlgorithm) -> Result<String, CoreError>`
  - `Engine::relink_task(&self, id: &str, new_url: &str, new_headers: BTreeMap<String, String>) -> Result<Task, CoreError>`
  - `Engine::list_tasks(&self) -> Result<Vec<Task>, CoreError>`
  - `Engine::list_categories(&self) -> Result<Vec<Category>, CoreError>`
  - `Engine::get_settings(&self) -> Result<AppSettings, CoreError>`
  - `Engine::save_settings(&self, settings: AppSettings) -> Result<(), CoreError>`
  - `Engine::shutdown(&self)` (pauses all active tasks cleanly, waits up to 3s for `.vdmmeta` flush).

- [ ] **Step 1: Write failing tests in `crates/core/tests/engine_lifecycle_test.rs`**

Write 5 end-to-end integration tests:
1. `test_engine_full_lifecycle_and_checksum`: `probe_url` -> `add_task(start_immediately: true)` -> wait for `EngineEvent::TaskCompleted` -> `verify_checksum(Sha256)` matches mock server SHA-256 -> `remove_task(delete_files: false)` keeps target file on disk.
2. `test_pause_during_active_transfer_stops_all_writes_cleanly` *(Review Focus #5)*: starts download on `/slow-first/4194304`, pauses after 150ms, records file size & `.vdmmeta` contents immediately after `pause_task` returns, waits 300ms, asserts `.vdmmeta` & file mtime/bytes did not change and status is `Paused`.
3. `test_engine_restart_restores_tasks_and_resumes_cleanly`: pauses task, calls `engine.shutdown()`, drops engine, opens new `Engine::open(same_dir)`, verifies task is loaded as `Paused`, calls `start_task`, waits for completion, verifies exact SHA-256.
4. `test_relink_updates_expired_url_and_resumes_without_losing_progress`: pauses task, calls `relink_task` with a new mock URL serving identical size, verifies URL updated & `.vdmmeta` preserved, resumes to completion with matching SHA-256; also verifies `relink_task` with different-size URL returns `Err(CoreError::RelinkMismatch)`.
5. `test_remove_task_with_delete_files_removes_target_and_meta`: verifies both target file and `.vdmmeta` are removed.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p velocity-core --test engine_lifecycle_test`
Expected: FAIL (`Engine`, `TaskService`, `PackRegistry` missing).

- [ ] **Step 3: Implement `pack_registry.rs`, `task_service.rs`, and `engine.rs`**

- Throttle `EngineEvent::TaskProgress` emissions to at most once every `200 ms` per active task; always emit state transitions (`Running`, `Paused`, `Completed`, `Failed`) immediately.
- Track active running tasks in `Mutex<HashMap<TaskId, RunningHandle>>` holding both `cancel_tx` and `JoinHandle` so `pause_task` awaits clean worker teardown (ensuring zero post-pause writes!).
- Enforce max concurrent downloads (`settings.max_concurrent_downloads`, default `3`), automatically promoting `Waiting` tasks when a slot frees.

- [ ] **Step 4: Run entire `velocity-core` test suite**

Run: `cargo test -p velocity-core`
Expected: ALL tests across `storage_category_test`, `file_writer_test`, `http_engine_test`, and `engine_lifecycle_test` PASS.

- [ ] **Step 5: Commit**

```powershell
git add crates/core; git commit -m "feat(core): implement TaskService, PackRegistry, checksum, relink, and Engine facade"
```

---

### Task 6: Tauri v2 Multi-Window Host, IPC Commands, Taskbar Progress & Protocol Types (`src-tauri` & `packages/protocol`)

**Files:**
- Create/Update: `packages/protocol/src/index.ts`
- Create: `src-tauri/src/commands.rs`
- Create: `src-tauri/src/windows.rs`
- Create: `src-tauri/src/tray.rs`
- Modify: `src-tauri/src/lib.rs`, `src-tauri/src/main.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`

**Interfaces:**
- Consumes: `velocity_core::Engine`, `EngineEvent`, `Task`, `RemoteFile`, `AddTaskOptions`, `Category`, `AppSettings`, `ChecksumAlgorithm` from Task 5.
- Produces:
  - Tauri IPC commands: `probe_url`, `add_task`, `list_tasks`, `list_categories`, `start_task`, `pause_task`, `pause_all`, `remove_task`, `verify_checksum`, `relink_task`, `get_settings`, `save_settings`, `open_file`, `reveal_in_explorer`, `open_file_info_window`, `open_progress_window`.
  - Frontend Tauri event channel: `"engine-event"` carrying serialized `EngineEventDto`.
  - Shared TS types in `packages/protocol/src/index.ts` matching Rust serde JSON output 1:1.

- [ ] **Step 1: Define exact TypeScript DTO contracts in `packages/protocol/src/index.ts`**

Export `TaskStatus`, `SegmentStatus`, `SegmentDto`, `TaskDto`, `RemoteFileDto`, `AddTaskOptionsDto`, `ConflictPolicy`, `CategoryDto`, `AppSettingsDto`, `ChecksumAlgorithm`, and discriminated union `EngineEventDto`.

- [ ] **Step 2: Implement `src-tauri/src/commands.rs`, `windows.rs`, `tray.rs`, and wire `lib.rs`**

- Initialize `Engine::open(app_data_dir)` in Tauri `.setup(...)` and store `Arc<Engine>` via `app.manage(...)`.
- Spawn background task forwarding `Engine::subscribe()` -> `app_handle.emit("engine-event", &event)` AND updating Windows taskbar progress bar on `main` window (`ProgressBarState { status: Normal/Paused/Error/None, progress }`).
- In `windows.rs`:
  - `open_file_info_window(app, url)`: spawns or focuses secondary `WebviewWindow` (`label = "file-info"`, `560x380`, `resizable = false`, centered, title `"Download File Info"`, URL `index.html?window=file-info&url=...`).
  - `open_progress_window(app, task_id)`: spawns or focuses `WebviewWindow` (`label = format!("progress-{}", task_id)`, `580x480`, title `"Download Progress"`, URL `index.html?window=progress&taskId=...`).
- In `tray.rs`: System tray icon with menu (`Show VelocityDM`, `Add URL`, `Pause All`, `Quit`).
- In `capabilities/default.json`: grant permissions to `["main", "file-info", "progress-*"]` for core window controls, dialog folder picker, and opener.
- Handle clean `Engine::shutdown()` on app exit (`RunEvent::ExitRequested` / `Exit`).

- [ ] **Step 3: Verify Rust workspace and TypeScript compilation**

Run:
```powershell
cargo check --workspace; npx tsc --noEmit
```
Expected: Both exit with code 0 and zero errors.

- [ ] **Step 4: Commit**

```powershell
git add src-tauri packages/protocol; git commit -m "feat(desktop): add Tauri v2 multi-window host, IPC commands, tray, and taskbar progress"
```

---

### Task 7: Modern IDM Desktop UI — Main Window, `Download File Info` Popup, `Progress Window` & Live `SegmentBar` (`src/`)

**Files:**
- Create: `src/utils/format.ts`
- Test: `src/utils/format.test.ts`
- Create: `src/stores/useEngineStore.ts`
- Create: `src/components/SegmentBar.tsx`
- Test: `src/components/SegmentBar.test.tsx`
- Create: `src/components/TaskTable.tsx`
- Create: `src/windows/MainWindow.tsx`
- Create: `src/windows/FileInfoWindow.tsx`
- Create: `src/windows/ProgressWindow.tsx`
- Modify: `src/App.tsx`, `src/index.css`

**Interfaces:**
- Consumes: Tauri IPC commands & `"engine-event"` stream + `packages/protocol/src/index.ts` from Task 6.
- Produces: Complete Phase 1 desktop UI supporting Light/Dark mode, Add URL -> Download File Info confirmation -> live segmented downloading -> IDM Progress Window -> Pause/Resume/Delete/Open/Checksum.

> **Design Direction:** Invoke `frontend-design` guidance before styling: crisp Windows 11 Fluent-inspired precision workstation (cool slate/zinc surface hierarchy, electric sapphire/emerald progress accents, tabular monospace numbers `tabular-nums` for speeds/sizes/ETA so numbers never jitter, tight IDM information density without cluttered legacy chrome, responsive Light & Dark theme support).

- [ ] **Step 1: Write failing frontend unit tests (`src/utils/format.test.ts` & `src/components/SegmentBar.test.tsx`)**

Assert:
- `formatBytes(0)` -> `"0 B"`, `formatBytes(1536)` -> `"1.50 KB"`, `formatBytes(5_700_000_000)` -> `"5.31 GB"`.
- `formatSpeed(15_728_640)` -> `"15.00 MB/s"`.
- `formatEta(134)` -> `"2m 14s"`, `formatEta(null)` -> `"--"`.
- `SegmentBar` renders proportional filled bars for 4 segments covering `[0..1000]` with exact `data-segment-index` attributes and handles `totalSize === 0` safely.

- [ ] **Step 2: Run Vitest to verify they fail**

Run: `npx vitest run`
Expected: FAIL (`format.ts` and `SegmentBar.tsx` not yet created).

- [ ] **Step 3: Implement `format.ts`, `useEngineStore.ts`, `SegmentBar.tsx`, and `TaskTable.tsx`**

- `useEngineStore.ts`: hydrates `tasks`, `categories`, `settings` via Tauri `invoke`, subscribes once to `"engine-event"`, updates task rows & segment snapshots cleanly in place.
- `SegmentBar.tsx`: renders exact horizontal proportional regions for every `SegmentDto` (`left = start / totalSize`, `width = (current - start) / totalSize`), color-coded by status (`Receiving` glowing accent, `Finished` solid emerald, `Failed` rose), with clean segment boundary ticks.
- `TaskTable.tsx`: `@tanstack/react-table` with sortable columns (`File Name`, `Size`, `Status`, `Time Left`, `Transfer Rate`, `Category`, `Added`), inline progress bar inside `Status`, double-click opens `ProgressWindow` (or opens file if `Completed`), right-click context menu (`Resume`, `Pause`, `Open File`, `Show in Folder`, `Progress Details`, `Verify SHA-256`, `Copy URL`, `Remove`, `Delete with File`).

- [ ] **Step 4: Implement `MainWindow.tsx`, `FileInfoWindow.tsx`, `ProgressWindow.tsx`, and `App.tsx` router**

- `MainWindow.tsx`:
  - Top Action Toolbar (`Add URL`, `Resume`, `Pause`, `Stop All`, `Delete`, `Delete Completed`, `Theme Toggle`).
  - Left Sidebar: `All Downloads`, `Unfinished`, `Finished` + dynamic Categories list with live counts.
  - Search input + status filter.
  - Central `TaskTable`.
  - Bottom Selected-Task Inspector showing URL, save path, checksum (if computed), and live `SegmentBar`.
  - Footer Status Bar: Active count, aggregate speed (`tabular-nums`), default save folder.
- `FileInfoWindow.tsx`:
  - URL input with auto-probe (debounced or Enter / Probe button) displaying spinner -> File Size & `"Resume capability: Yes (Range)"` / `"No"` badge.
  - Category selector (automatically updates Save As directory using category template), editable Save As path + Folder Browse button (`@tauri-apps/plugin-dialog`), Connections dropdown (`1, 2, 4, 8, 16, 32`).
  - Buttons: `Download Later` (`startImmediately: false`), `Start Download` (`startImmediately: true`), `Cancel`.
- `ProgressWindow.tsx`:
  - Displays live task metrics (URL, Status, File size, Downloaded + %, Transfer rate, Time left, Resume capability).
  - Overall progress bar + full `SegmentBar` + per-connection status table (`No.`, `Range`, `Downloaded`, `Speed`, `Info`) with `Hide/Show Details` toggle.
  - Tabs: `Download status` | `File & Checksum` (button to compute SHA-256 / MD5 live).
  - Action buttons: `Pause`/`Resume`, `Open File` & `Open Folder` (when completed), `Close`.

- [ ] **Step 5: Run full verification suite (Rust tests + Vitest + Production Build)**

Run:
```powershell
npx vitest run; npm run build; cargo test --workspace; cargo build --manifest-path src-tauri/Cargo.toml
```
Expected:
- Vitest: ALL tests PASS.
- `vite build`: exit code 0.
- `cargo test --workspace`: ALL core integration tests PASS.
- `cargo build`: builds native Windows desktop binary `target\debug\velocity-dm.exe` cleanly with exit code 0!

- [ ] **Step 6: Live Desktop Smoke Test**

Launch the built desktop app briefly against a local test download (or verify startup without runtime errors) and confirm UI renders & downloads cleanly.

- [ ] **Step 7: Commit**

```powershell
git add -A; git commit -m "feat(ui): implement Phase 1 IDM MainWindow, FileInfoWindow, ProgressWindow, and live SegmentBar"
```

---

## Self-Review Check (Completed)

1. **Spec coverage:** Covers every Phase 1 item in [2026-12-06-idm-clone-design.md](file:///e:/Projects/IDMClone/docs/specs/2026-12-06-idm-clone-design.md) §9 (Toolchain setup, `crates/core` multi-segment zero-merge + work-stealing + `.vdmmeta` + SQLite WAL + `CategoryService` + SHA-256/MD5 + Relink foundation, `src-tauri` multi-window + taskbar progress + tray, React/TS MainWindow + FileInfoWindow + ProgressWindow + live `SegmentBar`, and full mock-server integration tests). Phase 2–4 features remain cleanly deferred to subsequent plans.
2. **Type consistency:** `Task`, `TaskStatus`, `SegmentState`, `RemoteFile`, `AddTaskOptions`, `ConflictPolicy`, `Category`, `AppSettings`, `ChecksumAlgorithm`, and `EngineEvent` align across `crates/core`, `src-tauri/src/commands.rs`, and `packages/protocol/src/index.ts`.
3. **Review Focus coverage:** All 5 failure modes are explicitly mapped to named failing-first tests across Tasks 3, 4, and 5.
