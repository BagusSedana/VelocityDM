import { useEffect, useMemo, useRef, useState } from "react";
import {
  Play,
  Pause,
  OctagonX,
  Trash2,
  CheckCheck,
  Search,
  Sun,
  Moon,
  FolderDown,
  Clock,
  CheckCircle2,
  FileArchive,
  FileText,
  FileAudio,
  FileCode2,
  FileVideo,
  Layers,
  Activity,
  Link2,
  X,
  ListPlus,
  LayoutGrid,
  CalendarClock,
  Settings,
  Gauge,
  PictureInPicture2,
  Square,
  Download,
  SlidersHorizontal,
  ShieldCheck,
  ShieldAlert,
  RefreshCw,
  ExternalLink,
  Loader2,
} from "lucide-react";
import type { MediaFormat } from "@protocol/index";
import { useEngineStore } from "@/stores/useEngineStore";
import { TaskTable } from "@/components/TaskTable";
import { SegmentBar } from "@/components/SegmentBar";
import { SecurityBadge } from "@/components/SecurityBadge";
import { BatchModal } from "@/components/BatchModal";
import { InstagramGridModal } from "@/components/InstagramGridModal";
import { SchedulerModal } from "@/components/SchedulerModal";
import { SettingsModal } from "@/components/SettingsModal";
import { detectUrlSource } from "@/utils/url-detect";
import { formatBytes, formatPercent, formatSpeed } from "@/utils/format";

function sidebarCategoryIcon(id: string) {
  const p = { size: 15, className: "shrink-0 opacity-75" };
  switch (id) {
    case "compressed":
      return <FileArchive {...p} />;
    case "documents":
      return <FileText {...p} />;
    case "music":
      return <FileAudio {...p} />;
    case "programs":
      return <FileCode2 {...p} />;
    case "video":
      return <FileVideo {...p} />;
    default:
      return <Layers {...p} />;
  }
}

const CLIPBOARD_EXTS = new Set([
  "zip", "rar", "7z", "tar", "gz", "zst", "exe", "msi", "iso", "apk", "dmg",
  "mp4", "mkv", "webm", "mov", "m3u8", "mp3", "flac", "pdf",
]);

export function MainWindow() {
  const {
    tasks,
    categories,
    queues,
    settings,
    bridgeStatus,
    selectedTaskIds,
    activeFilter,
    searchQuery,
    theme,
    errorBanner,
    init,
    setActiveFilter,
    setSearchQuery,
    setSelectedTaskIds,
    toggleTheme,
    clearError,
    suppressClipboardUrl,
    setRelinkCaptureTask,
    addTask,
    startTask,
    pauseTask,
    pauseAll,
    removeTask,
    setTaskQueue,
    startQueue,
    stopQueue,
    setGlobalSpeedLimit,
    verifyChecksum,
    rescanTaskSecurity,
    relinkTask,
    openFile,
    revealInExplorer,
    openFileInfoWindow,
    openProgressWindow,
    toggleDropBasketWindow,
    searchSpotifyInBrowser,
  } = useEngineStore();

  const [quickUrl, setQuickUrl] = useState("");
  const [quickFormat, setQuickFormat] = useState<MediaFormat>("auto");
  const [quickBusy, setQuickBusy] = useState(false);
  const [spotifySearchBusy, setSpotifySearchBusy] = useState(false);

  const [relinkUrl, setRelinkUrl] = useState("");
  const [relinkOpen, setRelinkOpen] = useState(false);
  const [relinkBusy, setRelinkBusy] = useState(false);
  const [showBatch, setShowBatch] = useState(false);
  const [showInstagramGrid, setShowInstagramGrid] = useState(false);
  const [igGridInitialUrl, setIgGridInitialUrl] = useState<string | undefined>(
    undefined,
  );
  const [showScheduler, setShowScheduler] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const lastClipboardRef = useRef<string>("");
  const quickInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    void init();
  }, [init]);

  // Keyboard shortcuts (Ctrl+N / Cmd+N focuses quick bar, Ctrl+Shift+N opens File Info dialog)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "n") {
        e.preventDefault();
        if (e.shiftKey) {
          void openFileInfoWindow();
        } else {
          quickInputRef.current?.focus();
          quickInputRef.current?.select();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [openFileInfoWindow]);

  // Optional Clipboard URL monitor when enabled in settings
  useEffect(() => {
    if (!settings?.clipboardMonitorEnabled) return;

    void navigator.clipboard
      .readText()
      .then((raw) => {
        lastClipboardRef.current = raw.trim();
      })
      .catch(() => {});

    const inspectClipboard = () => {
      if (!document.hasFocus()) return;
      void navigator.clipboard
        .readText()
        .then((raw) => {
          const text = raw.trim();
          const suppressed = useEngineStore.getState().suppressedClipboardUrl;
          if (
            !text ||
            text === lastClipboardRef.current ||
            text === suppressed ||
            (!text.startsWith("http://") && !text.startsWith("https://"))
          ) {
            return;
          }
          let pathname = "";
          try {
            pathname = new URL(text).pathname;
          } catch {
            return;
          }
          const lastSeg = pathname.split("/").filter(Boolean).pop() ?? "";
          const ext = lastSeg.includes(".")
            ? lastSeg.split(".").pop()!.toLowerCase()
            : "";
          if (CLIPBOARD_EXTS.has(ext)) {
            lastClipboardRef.current = text;
            void openFileInfoWindow(text);
          }
        })
        .catch(() => {});
    };

    const onFocus = () => inspectClipboard();
    window.addEventListener("focus", onFocus);
    const timer = setInterval(inspectClipboard, 2000);
    return () => {
      window.removeEventListener("focus", onFocus);
      clearInterval(timer);
    };
  }, [settings?.clipboardMonitorEnabled, openFileInfoWindow]);

  const detectedSource = useMemo(() => detectUrlSource(quickUrl), [quickUrl]);
  const isNonMediaLink =
    detectedSource !== null && detectedSource.kind !== "media";
  const effectiveQuickFormat: MediaFormat = isNonMediaLink
    ? "auto"
    : quickFormat;

  const handleQuickDownload = async () => {
    const clean = quickUrl.trim();
    if (!clean || quickBusy) return;
    if (detectedSource?.label === "Instagram Profile") {
      setIgGridInitialUrl(clean);
      setShowInstagramGrid(true);
      return;
    }
    setQuickBusy(true);
    clearError();
    try {
      const created = await addTask({
        url: clean,
        mediaFormat: effectiveQuickFormat,
        startImmediately: true,
      });
      setQuickUrl("");
      setSelectedTaskIds([created.id]);
    } catch (err) {
      useEngineStore.setState({ errorBanner: String(err) });
    } finally {
      setQuickBusy(false);
    }
  };

  const counts = useMemo(() => {
    const byCat: Record<string, number> = {};
    const byQueue: Record<string, number> = {};
    let unfinished = 0;
    let finished = 0;
    for (const t of tasks) {
      byCat[t.categoryId] = (byCat[t.categoryId] ?? 0) + 1;
      if (t.queueId) byQueue[t.queueId] = (byQueue[t.queueId] ?? 0) + 1;
      if (t.status === "completed") finished++;
      else unfinished++;
    }
    return { all: tasks.length, unfinished, finished, byCat, byQueue };
  }, [tasks]);

  const filteredTasks = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return tasks.filter((t) => {
      if (activeFilter === "unfinished" && t.status === "completed") return false;
      if (activeFilter === "finished" && t.status !== "completed") return false;
      if (activeFilter.startsWith("queue:")) {
        const qid = activeFilter.slice("queue:".length);
        if (t.queueId !== qid) return false;
      } else if (
        activeFilter !== "all" &&
        activeFilter !== "unfinished" &&
        activeFilter !== "finished" &&
        t.categoryId !== activeFilter
      ) {
        return false;
      }
      if (q) {
        return (
          t.filename.toLowerCase().includes(q) ||
          t.url.toLowerCase().includes(q) ||
          t.description.toLowerCase().includes(q)
        );
      }
      return true;
    });
  }, [tasks, activeFilter, searchQuery]);

  const selectedTasks = useMemo(
    () => tasks.filter((t) => selectedTaskIds.includes(t.id)),
    [tasks, selectedTaskIds],
  );
  const primaryTask = selectedTasks[0] ?? null;

  useEffect(() => {
    setRelinkOpen(false);
    setRelinkUrl("");
  }, [primaryTask?.id]);

  const activeRunning = useMemo(
    () => tasks.filter((t) => t.status === "running"),
    [tasks],
  );
  const hasStoppable = useMemo(
    () =>
      tasks.some(
        (t) =>
          t.status === "running" || t.status === "waiting" || t.status === "queued",
      ),
    [tasks],
  );
  const aggregateSpeed = useMemo(
    () => activeRunning.reduce((acc, t) => acc + t.speedBps, 0),
    [activeRunning],
  );

  const handleResumeSelected = () => {
    for (const t of selectedTasks) {
      if (t.status !== "completed" && t.status !== "running") {
        void startTask(t.id);
      }
    }
  };

  const handlePauseSelected = () => {
    for (const t of selectedTasks) {
      if (
        t.status === "running" ||
        t.status === "waiting" ||
        t.status === "queued"
      ) {
        void pauseTask(t.id);
      }
    }
  };

  const handleDeleteSelected = () => {
    for (const t of selectedTasks) {
      void removeTask(t.id, false);
    }
  };

  const handleClearCompleted = () => {
    for (const t of tasks) {
      if (t.status === "completed") {
        void removeTask(t.id, false);
      }
    }
  };

  const handleRelinkSubmit = async () => {
    if (!primaryTask || !relinkUrl.trim()) return;
    setRelinkBusy(true);
    try {
      await relinkTask(primaryTask.id, relinkUrl.trim());
      await setRelinkCaptureTask(null);
      await startTask(primaryTask.id);
      setRelinkUrl("");
      setRelinkOpen(false);
    } catch {
      // store surfaces errorBanner
    } finally {
      setRelinkBusy(false);
    }
  };

  const cycleQuickSpeedLimit = () => {
    const cur = settings?.speedLimitBps ?? 0;
    const steps = [0, 512 * 1024, 2 * 1024 * 1024, 10 * 1024 * 1024];
    const nextIdx = (steps.findIndex((s) => s >= cur) + 1) % steps.length;
    void setGlobalSpeedLimit(steps[nextIdx]);
  };

  const limitBps = settings?.speedLimitBps ?? 0;
  const toolchainState = useEngineStore((s) => s.toolchain);
  const isEmptyWorkspace = tasks.length === 0;

  const quickDownloadComposer = (
    <>
      <div className={isEmptyWorkspace ? "flex flex-col gap-2.5" : "flex flex-wrap items-center gap-2"}>
        <div
          className={
            isEmptyWorkspace
              ? "flex h-11 w-full min-w-0 items-center gap-2.5 rounded-xl border px-3.5 transition-colors focus-within:border-[var(--accent)]"
              : "flex h-[36px] min-w-[260px] flex-1 items-center gap-2 rounded-xl border px-3 transition-colors focus-within:border-[var(--accent)]"
          }
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-strong)",
          }}
        >
          <Download size={15} className="shrink-0" style={{ color: "var(--accent)" }} />
          <input
            ref={quickInputRef}
            type="url"
            value={quickUrl}
            onChange={(e) => setQuickUrl(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void handleQuickDownload();
            }}
            placeholder="Paste any download link (YouTube, Instagram, Pinterest, Google Drive, SoundCloud, HLS .m3u8)..."
            className="min-w-0 flex-1 bg-transparent text-[13px] outline-none placeholder:text-[var(--text-muted)]"
          />
          {detectedSource && (
            <span
              className="shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium"
              style={{
                backgroundColor:
                  detectedSource.kind === "drm_unsupported"
                    ? "var(--crimson-soft)"
                    : "var(--accent-soft)",
                color:
                  detectedSource.kind === "drm_unsupported"
                    ? "var(--crimson)"
                    : "var(--accent)",
              }}
            >
              {detectedSource.label}
            </span>
          )}
          {quickUrl && (
            <button
              type="button"
              onClick={() => setQuickUrl("")}
              className="rounded p-0.5 opacity-60 hover:opacity-100"
              title="Clear link"
            >
              <X size={13} />
            </button>
          )}
        </div>

        <div
          className={
            isEmptyWorkspace
              ? "flex flex-wrap items-center justify-between gap-2"
              : "flex shrink-0 items-center gap-2"
          }
        >
          {isEmptyWorkspace && (
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() => {
                  setIgGridInitialUrl(
                    detectedSource?.label === "Instagram" ||
                      detectedSource?.label === "Instagram Profile"
                      ? quickUrl.trim() || undefined
                      : undefined,
                  );
                  setShowInstagramGrid(true);
                }}
                className="inline-flex h-[34px] items-center gap-1.5 rounded-lg border px-3 text-[12px] font-medium hover:bg-[var(--bg-hover)]"
                style={{ borderColor: "var(--border-strong)" }}
              >
                <LayoutGrid size={14} style={{ color: "var(--accent)" }} />
                Instagram Grid &amp; Carousels
              </button>
              <button
                type="button"
                onClick={() => setShowBatch(true)}
                className="inline-flex h-[34px] items-center gap-1.5 rounded-lg border px-3 text-[12px] font-medium hover:bg-[var(--bg-hover)]"
                style={{ borderColor: "var(--border-strong)" }}
              >
                <ListPlus size={14} />
                Batch links
              </button>
            </div>
          )}

          <div className="flex flex-wrap items-center gap-2">
            {/* Inline Video / Audio Format Selector (always selectable for empty or media links) */}
            <select
              aria-label="Output format"
              value={effectiveQuickFormat}
              disabled={isNonMediaLink}
              onChange={(e) => setQuickFormat(e.target.value as MediaFormat)}
              title={
                isNonMediaLink
                  ? "Direct & Google Drive links always preserve their original file format"
                  : "Choose MP4 video or MP3/M4A audio format for YouTube, SoundCloud, TikTok & media links"
              }
              className="h-[34px] rounded-lg border px-2.5 text-[12.5px] outline-none disabled:opacity-50"
              style={{
                backgroundColor: "var(--bg-canvas)",
                borderColor:
                  !isNonMediaLink && quickFormat !== "auto"
                    ? "var(--accent)"
                    : "var(--border-strong)",
                color: "var(--text-primary)",
              }}
            >
              <option value="auto">
                {isNonMediaLink ? "Original file" : "Auto format"}
              </option>
              <option value="videoBest">Video Best (MP4)</option>
              <option value="video1080p">Video 1080p (MP4)</option>
              <option value="video720p">Video 720p (MP4)</option>
              <option value="audioMp3">Audio MP3 (320k)</option>
              <option value="audioM4a">Audio M4A</option>
            </select>

            <button
              type="button"
              disabled={
                quickBusy ||
                !quickUrl.trim() ||
                detectedSource?.kind === "drm_unsupported"
              }
              onClick={() => void handleQuickDownload()}
              className="inline-flex h-[34px] items-center gap-1.5 rounded-lg px-4 text-[12.5px] font-semibold text-white transition-opacity hover:opacity-95 disabled:opacity-40"
              style={{ backgroundColor: "var(--accent)" }}
            >
              {quickBusy ? (
                <Loader2 size={14} className="animate-spin" />
              ) : (
                <Download size={14} />
              )}
              {quickBusy ? "Starting..." : "Download"}
            </button>

            <button
              type="button"
              onClick={() =>
                void openFileInfoWindow(
                  quickUrl.trim() || undefined,
                  effectiveQuickFormat,
                )
              }
              title="Open full Download File Info dialog (choose folder, connections & queue)"
              className="inline-flex h-[34px] items-center gap-1.5 rounded-lg border px-2.5 text-[12px] font-medium hover:bg-[var(--bg-hover)]"
              style={{
                backgroundColor: "var(--bg-canvas)",
                borderColor: "var(--border-strong)",
              }}
            >
              <SlidersHorizontal size={13} />
              Details
            </button>
          </div>
        </div>
      </div>

      {/* 1-Click MP4 / MP3 Quick Picker Pill Bar when a Media Link is Pasted */}
      {detectedSource?.kind === "media" && (
        <div className="mt-2 flex flex-wrap items-center gap-1.5 text-[11.5px]">
          <span className="font-medium text-[var(--text-secondary)]">
            {detectedSource.label} format:
          </span>
          {(
            [
              ["videoBest", "Best MP4"],
              ["video1080p", "1080p MP4"],
              ["video720p", "720p MP4"],
              ["audioMp3", "Audio MP3"],
              ["audioM4a", "Audio M4A"],
              ["auto", "Auto"],
            ] as const
          ).map(([fmt, label]) => {
            const active = quickFormat === fmt;
            return (
              <button
                key={fmt}
                type="button"
                onClick={() => setQuickFormat(fmt)}
                className="rounded-full border px-2.5 py-0.5 font-medium transition-colors"
                style={{
                  backgroundColor: active
                    ? "var(--accent)"
                    : "var(--bg-canvas)",
                  borderColor: active
                    ? "var(--accent)"
                    : "var(--border-strong)",
                  color: active ? "#ffffff" : "var(--text-secondary)",
                }}
              >
                {label}
              </button>
            );
          })}
          {(detectedSource.label === "Instagram" ||
            detectedSource.label === "Instagram Profile") && (
            <button
              type="button"
              onClick={() => {
                setIgGridInitialUrl(quickUrl.trim() || undefined);
                setShowInstagramGrid(true);
              }}
              className="ml-1 inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 font-semibold transition-colors hover:bg-[var(--bg-hover)]"
              style={{
                backgroundColor: "var(--accent-soft)",
                borderColor: "var(--accent)",
                color: "var(--accent)",
              }}
            >
              <LayoutGrid size={11} />
              Open IG Grid
            </button>
          )}
        </div>
      )}

      {/* Spotify DRM Helper Strip: opens public title search on YouTube or SoundCloud in browser */}
      {detectedSource?.kind === "drm_unsupported" && (
        <div className="mt-2 flex flex-wrap items-center justify-between gap-2 text-[11.5px]">
          <span className="text-[var(--text-secondary)]">
            Spotify audio is DRM-protected and cannot be downloaded directly. Find the public track in your browser, then paste its YouTube or SoundCloud link here:
          </span>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              disabled={spotifySearchBusy}
              onClick={async () => {
                setSpotifySearchBusy(true);
                clearError();
                try {
                  await searchSpotifyInBrowser(quickUrl.trim(), "youtube");
                } finally {
                  setSpotifySearchBusy(false);
                }
              }}
              className="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 font-medium hover:bg-[var(--bg-hover)] disabled:opacity-50"
              style={{
                backgroundColor: "var(--bg-canvas)",
                borderColor: "var(--accent)",
                color: "var(--accent)",
              }}
            >
              <ExternalLink size={11} />
              {spotifySearchBusy ? "Opening..." : "Search on YouTube"}
            </button>
            <button
              type="button"
              disabled={spotifySearchBusy}
              onClick={async () => {
                setSpotifySearchBusy(true);
                clearError();
                try {
                  await searchSpotifyInBrowser(quickUrl.trim(), "soundcloud");
                } finally {
                  setSpotifySearchBusy(false);
                }
              }}
              className="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 font-medium hover:bg-[var(--bg-hover)] disabled:opacity-50"
              style={{
                backgroundColor: "var(--bg-canvas)",
                borderColor: "var(--border-strong)",
                color: "var(--text-primary)",
              }}
            >
              <ExternalLink size={11} />
              Search on SoundCloud
            </button>
          </div>
        </div>
      )}
    </>
  );

  return (
    <div className="flex h-screen flex-col" style={{ backgroundColor: "var(--bg-canvas)" }}>
      {/* Clean Top Toolbar Header */}
      <header
        className="border-b px-4 py-2"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        {/* Clean Secondary Action Strip */}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1">
            <ToolbarButton
              icon={<Play size={14} />}
              label="Resume"
              disabled={
                !selectedTasks.some(
                  (t) => t.status !== "completed" && t.status !== "running",
                )
              }
              onClick={handleResumeSelected}
            />
            <ToolbarButton
              icon={<Pause size={14} />}
              label="Pause"
              disabled={
                !selectedTasks.some(
                  (t) =>
                    t.status === "running" ||
                    t.status === "waiting" ||
                    t.status === "queued",
                )
              }
              onClick={handlePauseSelected}
            />
            <ToolbarButton
              icon={<OctagonX size={14} />}
              label="Stop all"
              disabled={!hasStoppable}
              onClick={() => void pauseAll()}
            />
            <ToolbarDivider />
            <ToolbarButton
              icon={<Trash2 size={14} />}
              label="Remove"
              disabled={selectedTasks.length === 0}
              onClick={handleDeleteSelected}
            />
            <ToolbarButton
              icon={<CheckCheck size={14} />}
              label="Clear finished"
              disabled={counts.finished === 0}
              onClick={handleClearCompleted}
            />
            <ToolbarDivider />
            <ToolbarButton
              icon={<ListPlus size={14} />}
              label="Batch"
              onClick={() => setShowBatch(true)}
            />
            <ToolbarButton
              icon={<LayoutGrid size={14} />}
              label="IG Grid"
              onClick={() => {
                setIgGridInitialUrl(
                  detectedSource?.label === "Instagram" ||
                    detectedSource?.label === "Instagram Profile"
                    ? quickUrl.trim() || undefined
                    : undefined,
                );
                setShowInstagramGrid(true);
              }}
            />
            <ToolbarButton
              icon={<CalendarClock size={14} />}
              label="Scheduler"
              onClick={() => setShowScheduler(true)}
            />
            <ToolbarButton
              icon={<Settings size={14} />}
              label="Options"
              onClick={() => setShowSettings(true)}
            />
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={cycleQuickSpeedLimit}
              title="Click to cycle global speed cap"
              className="inline-flex h-7 items-center gap-1.5 rounded-md border px-2.5 text-[11.5px] tabular-nums hover:bg-[var(--bg-hover)]"
              style={{
                backgroundColor: limitBps > 0 ? "var(--accent-soft)" : "var(--bg-subtle)",
                borderColor: limitBps > 0 ? "var(--accent)" : "var(--border-subtle)",
                color: limitBps > 0 ? "var(--accent)" : "var(--text-secondary)",
              }}
            >
              <Gauge size={12} />
              {limitBps > 0 ? formatSpeed(limitBps) : "Unlimited"}
            </button>

            <div
              className="flex h-7 items-center gap-1.5 rounded-md border px-2.5"
              style={{
                backgroundColor: "var(--bg-subtle)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <Search size={12} className="opacity-60" />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Filter list..."
                className="w-36 bg-transparent text-[12px] outline-none placeholder:text-[var(--text-muted)]"
              />
              {searchQuery && (
                <button
                  type="button"
                  onClick={() => setSearchQuery("")}
                  className="opacity-60 hover:opacity-100"
                >
                  <X size={11} />
                </button>
              )}
            </div>

            <button
              type="button"
              onClick={() => void toggleDropBasketWindow()}
              title="Toggle floating Drop Basket"
              className="flex h-7 w-7 items-center justify-center rounded-md border hover:bg-[var(--bg-hover)]"
              style={{ borderColor: "var(--border-subtle)" }}
            >
              <PictureInPicture2 size={14} />
            </button>

            <button
              type="button"
              onClick={toggleTheme}
              title={theme === "dark" ? "Switch to light mode" : "Switch to dark mode"}
              className="flex h-7 w-7 items-center justify-center rounded-md border hover:bg-[var(--bg-hover)]"
              style={{ borderColor: "var(--border-subtle)" }}
            >
              {theme === "dark" ? <Sun size={14} /> : <Moon size={14} />}
            </button>
          </div>
        </div>
      </header>

      {errorBanner && (
        <div
          className="flex items-center justify-between border-b px-4 py-1.5 text-[12px]"
          style={{
            backgroundColor: "var(--crimson-soft)",
            borderColor: "var(--crimson)",
            color: "var(--crimson)",
          }}
        >
          <span className="truncate">{errorBanner}</span>
          <button
            type="button"
            onClick={clearError}
            className="ml-3 rounded px-2 py-0.5 font-medium hover:bg-black/10"
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Main Split Workspace */}
      <div className="flex min-h-0 flex-1">
        {/* Left Navigation Sidebar */}
        <aside
          className="flex w-52 shrink-0 flex-col border-r py-2.5"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-subtle)",
          }}
        >
          <div className="px-2">
            <SidebarItem
              icon={<FolderDown size={15} />}
              label="All downloads"
              count={counts.all}
              active={activeFilter === "all"}
              onClick={() => setActiveFilter("all")}
            />
            <SidebarItem
              icon={<Clock size={15} />}
              label="Active & queued"
              count={counts.unfinished}
              active={activeFilter === "unfinished"}
              onClick={() => setActiveFilter("unfinished")}
            />
            <SidebarItem
              icon={<CheckCircle2 size={15} />}
              label="Completed"
              count={counts.finished}
              active={activeFilter === "finished"}
              onClick={() => setActiveFilter("finished")}
            />
          </div>

          <div
            className="mx-3 my-2.5 border-t"
            style={{ borderColor: "var(--border-subtle)" }}
          />

          <div className="px-3.5 pb-1 text-[11.5px] font-medium text-[var(--text-muted)]">
            Categories
          </div>
          <div className="overflow-y-auto px-2">
            {categories.map((cat) => (
              <SidebarItem
                key={cat.id}
                icon={sidebarCategoryIcon(cat.id)}
                label={cat.name}
                count={counts.byCat[cat.id] ?? 0}
                active={activeFilter === cat.id}
                onClick={() => setActiveFilter(cat.id)}
              />
            ))}
          </div>

          <div
            className="mx-3 my-2.5 border-t"
            style={{ borderColor: "var(--border-subtle)" }}
          />

          <div className="flex items-center justify-between px-3.5 pb-1">
            <span className="text-[11.5px] font-medium text-[var(--text-muted)]">
              Queues
            </span>
            <button
              type="button"
              onClick={() => setShowScheduler(true)}
              className="text-[11px] hover:underline"
              style={{ color: "var(--accent)" }}
            >
              Manage
            </button>
          </div>
          <div className="flex-1 overflow-y-auto px-2">
            {queues.map((q) => {
              const filterKey = `queue:${q.id}`;
              return (
                <div
                  key={q.id}
                  className="mb-0.5 flex items-center justify-between rounded-md px-2.5 py-1.5 text-[12.5px]"
                  style={{
                    backgroundColor:
                      activeFilter === filterKey ? "var(--bg-selected)" : "transparent",
                  }}
                >
                  <button
                    type="button"
                    onClick={() => setActiveFilter(filterKey)}
                    className="flex min-w-0 flex-1 items-center gap-2 text-left"
                    style={{
                      color:
                        activeFilter === filterKey
                          ? "var(--text-primary)"
                          : "var(--text-secondary)",
                      fontWeight: activeFilter === filterKey ? 600 : 400,
                    }}
                  >
                    <span
                      className="h-2 w-2 shrink-0 rounded-full"
                      style={{
                        backgroundColor: q.isRunning
                          ? "var(--emerald)"
                          : "var(--text-muted)",
                      }}
                    />
                    <span className="truncate">{q.name}</span>
                  </button>
                  <div className="ml-1 flex shrink-0 items-center gap-1.5">
                    <span className="tabular-nums text-[11px] text-[var(--text-muted)]">
                      {counts.byQueue[q.id] ?? 0}
                    </span>
                    <button
                      type="button"
                      title={q.isRunning ? "Stop queue" : "Start queue"}
                      onClick={() =>
                        void (q.isRunning ? stopQueue(q.id) : startQueue(q.id))
                      }
                      className="rounded p-0.5 opacity-70 hover:bg-[var(--bg-hover)] hover:opacity-100"
                    >
                      {q.isRunning ? <Square size={11} /> : <Play size={11} />}
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        </aside>

        {/* Right Pane: Task Table + Live Segment & Security Shield Inspector */}
        <main className="flex min-w-0 flex-1 flex-col overflow-hidden">
          {isEmptyWorkspace ? (
            <div className="flex flex-1 flex-col items-center justify-center p-6">
              <div
                className="w-full max-w-3xl rounded-2xl border p-6 shadow-xl transition-all duration-300"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-strong)",
                }}
              >
                <div className="mb-4 flex flex-col items-center text-center">
                  <div
                    className="mb-2.5 flex h-12 w-12 items-center justify-center rounded-xl border"
                    style={{
                      backgroundColor: "var(--accent-soft)",
                      borderColor: "var(--border-subtle)",
                    }}
                  >
                    <FolderDown size={22} style={{ color: "var(--accent)" }} />
                  </div>
                  <p className="text-[16px] font-semibold">
                    Ready for high-speed downloads
                  </p>
                  <p className="mt-1 max-w-lg text-[12.5px] text-[var(--text-secondary)]">
                    Paste any link right here — YouTube, Instagram, Pinterest, Google Drive, TikTok, SoundCloud, HLS .m3u8, or direct files.
                  </p>
                </div>

                {quickDownloadComposer}

                <div
                  className="mt-3.5 border-t pt-2.5 text-center text-[11.5px] text-[var(--text-muted)]"
                  style={{ borderColor: "var(--border-subtle)" }}
                >
                  Tip: Press Cmd/Ctrl + N anytime to focus the link box
                </div>
              </div>
            </div>
          ) : (
            <div className="flex min-h-0 flex-1 flex-col">
              {/* Seamless Centered Quick-Paste Card (stays inside main canvas) */}
              <div className="shrink-0 px-4 pt-3.5 pb-2.5">
                <div
                  className="mx-auto w-full max-w-5xl rounded-2xl border px-4 py-3 shadow-md transition-all duration-300"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-strong)",
                  }}
                >
                  {quickDownloadComposer}
                </div>
              </div>

              {filteredTasks.length === 0 ? (
                <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center">
                  <div
                    className="flex h-12 w-12 items-center justify-center rounded-xl border"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-subtle)",
                    }}
                  >
                    <FolderDown size={22} style={{ color: "var(--accent)" }} />
                  </div>
                  <div className="max-w-md">
                    <p className="text-[14.5px] font-semibold">
                      No downloads match this filter
                    </p>
                    <p className="mt-1 text-[12.5px] text-[var(--text-secondary)]">
                      Clear the search filter or switch to another category or queue.
                    </p>
                  </div>
                </div>
              ) : (
                <div className="flex min-h-0 flex-1 flex-col px-4 pb-3">
                  <div
                    className="mx-auto flex min-h-0 w-full max-w-5xl flex-1 flex-col overflow-hidden rounded-xl border"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-subtle)",
                    }}
                  >
                    <TaskTable
                      tasks={filteredTasks}
                      categories={categories}
                      queues={queues}
                      selectedTaskIds={selectedTaskIds}
                      onSelectChange={setSelectedTaskIds}
                      onStart={(id) => void startTask(id)}
                      onPause={(id) => void pauseTask(id)}
                      onRemove={(id, del) => void removeTask(id, del)}
                      onAssignQueue={(id, qid) => void setTaskQueue(id, qid)}
                      onOpenFile={(id) => void openFile(id)}
                      onRevealFolder={(id) => void revealInExplorer(id)}
                      onOpenProgress={(id) => void openProgressWindow(id)}
                      onVerifySha256={(id) => void verifyChecksum(id, "sha256")}
                      onRescanSecurity={(id) => void rescanTaskSecurity(id)}
                      onCopyUrl={(u) => {
                        suppressClipboardUrl(u);
                        lastClipboardRef.current = u;
                        void navigator.clipboard.writeText(u);
                      }}
                    />
                  </div>
                </div>
              )}
            </div>
          )}

          {/* Selected-Task Live Segment & Security Shield Inspector */}
          {primaryTask && (
            <section
              className="border-t px-4 py-3"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <div className="mb-2 flex items-center justify-between gap-4">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="truncate font-semibold">
                      {primaryTask.filename}
                    </span>
                    {primaryTask.status === "running" &&
                      primaryTask.downloadedBytes === 0 && (
                        <span
                          className="inline-flex shrink-0 items-center gap-1.5 rounded-full px-2.5 py-0.5 text-[11.5px] font-medium"
                          style={{
                            backgroundColor: "var(--accent-soft)",
                            color: "var(--accent)",
                          }}
                        >
                          <Loader2 size={12} className="animate-spin" />
                          {primaryTask.packId === "ytdlp"
                            ? !toolchainState.ytdlpPath || !toolchainState.ffmpegPath
                              ? "First-time setup: installing yt-dlp / ffmpeg & preparing media..."
                              : "Extracting media stream & formats..."
                            : "Connecting to server..."}
                        </span>
                      )}
                    <span className="tabular-nums text-[12px] text-[var(--text-secondary)]">
                      {formatBytes(primaryTask.downloadedBytes)} /{" "}
                      {formatBytes(primaryTask.totalSize)} (
                      {formatPercent(
                        primaryTask.downloadedBytes,
                        primaryTask.totalSize,
                      )}
                      )
                    </span>
                  </div>
                  <div className="truncate text-[11.5px] text-[var(--text-muted)]">
                    {primaryTask.url}
                  </div>
                </div>

                <div className="flex shrink-0 items-center gap-2 text-[12px]">
                  <span className="tabular-nums text-[var(--text-secondary)]">
                    {primaryTask.segments.length > 0
                      ? `${primaryTask.segments.length} segments`
                      : `${primaryTask.connections} connections`}
                  </span>
                  {primaryTask.status === "failed" && (
                    <>
                      <button
                        type="button"
                        onClick={() => void startTask(primaryTask.id)}
                        className="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-[12px] font-semibold text-white hover:opacity-90"
                        style={{ backgroundColor: "var(--accent)" }}
                      >
                        <RefreshCw size={12} />
                        Retry
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          const nextOpen = !relinkOpen;
                          setRelinkUrl(primaryTask.url);
                          setRelinkOpen(nextOpen);
                          void setRelinkCaptureTask(nextOpen ? primaryTask.id : null);
                        }}
                        className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[12px] font-medium hover:bg-[var(--bg-hover)]"
                        style={{ borderColor: "var(--amber)", color: "var(--amber)" }}
                      >
                        <Link2 size={13} />
                        Refresh address
                      </button>
                    </>
                  )}
                  <button
                    type="button"
                    onClick={() => void openProgressWindow(primaryTask.id)}
                    className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[12px] hover:bg-[var(--bg-hover)]"
                    style={{ borderColor: "var(--border-strong)" }}
                  >
                    <Activity size={13} />
                    Progress window
                  </button>
                </div>
              </div>

              {primaryTask.status === "running" &&
              (primaryTask.downloadedBytes === 0 ||
                ((!primaryTask.totalSize || primaryTask.totalSize <= 0) &&
                  primaryTask.segments.length === 0)) ? (
                <div
                  className="relative h-[14px] w-full overflow-hidden rounded-full"
                  style={{ backgroundColor: "var(--track-bg)" }}
                >
                  <div className="vdm-indeterminate-bar h-full rounded-full" />
                </div>
              ) : (
                <SegmentBar
                  segments={primaryTask.segments}
                  totalSize={primaryTask.totalSize}
                  downloadedBytes={primaryTask.downloadedBytes}
                  height={14}
                />
              )}

              {/* Fast 3-Layer Security Shield Verdict Row */}
              {primaryTask.status === "completed" && (
                <div
                  className="mt-2 flex flex-wrap items-center justify-between gap-2 rounded-md border px-3 py-1.5 text-[12px]"
                  style={{
                    backgroundColor:
                      primaryTask.securityReport?.status === "malicious"
                        ? "var(--crimson-soft)"
                        : "var(--bg-canvas)",
                    borderColor:
                      primaryTask.securityReport?.status === "malicious"
                        ? "var(--crimson)"
                        : "var(--border-subtle)",
                  }}
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <SecurityBadge report={primaryTask.securityReport} compact={false} />
                    {primaryTask.checksums.sha256 && (
                      <span
                        className="hidden truncate font-mono text-[11px] text-[var(--text-muted)] xl:inline"
                        title={`SHA-256: ${primaryTask.checksums.sha256}`}
                      >
                        SHA-256 {primaryTask.checksums.sha256.slice(0, 16)}…
                      </span>
                    )}
                  </div>
                  <div className="flex shrink-0 items-center gap-2">
                    <button
                      type="button"
                      onClick={() => void rescanTaskSecurity(primaryTask.id)}
                      className="inline-flex items-center gap-1 rounded border px-2 py-0.5 text-[11.5px] hover:bg-[var(--bg-hover)]"
                      style={{ borderColor: "var(--border-strong)" }}
                    >
                      <RefreshCw size={11} />
                      Rescan
                    </button>
                    {primaryTask.securityReport?.status === "malicious" && (
                      <button
                        type="button"
                        onClick={() => void removeTask(primaryTask.id, true)}
                        className="inline-flex items-center gap-1 rounded px-2.5 py-0.5 text-[11.5px] font-semibold text-white"
                        style={{ backgroundColor: "var(--crimson)" }}
                      >
                        <ShieldAlert size={12} />
                        Delete threat
                      </button>
                    )}
                  </div>
                </div>
              )}

              {primaryTask.errorMessage && (
                <div
                  className="mt-1.5 text-[12px]"
                  style={{ color: "var(--crimson)" }}
                >
                  Transfer error: {primaryTask.errorMessage}
                </div>
              )}

              {relinkOpen && primaryTask.status === "failed" && (
                <div className="mt-2 flex items-center gap-2">
                  <input
                    type="url"
                    value={relinkUrl}
                    onChange={(e) => setRelinkUrl(e.target.value)}
                    placeholder="Paste fresh download URL for the same file..."
                    className="flex-1 rounded-md border px-2.5 py-1 text-[12px] outline-none"
                    style={{
                      backgroundColor: "var(--bg-subtle)",
                      borderColor: "var(--border-strong)",
                    }}
                  />
                  <button
                    type="button"
                    disabled={relinkBusy}
                    onClick={() => void handleRelinkSubmit()}
                    className="rounded-md px-3 py-1 text-[12px] font-medium text-white"
                    style={{ backgroundColor: "var(--accent)" }}
                  >
                    {relinkBusy ? "Checking..." : "Update & resume"}
                  </button>
                </div>
              )}
            </section>
          )}
        </main>
      </div>

      {/* Footer Telemetry Bar */}
      <footer
        className="flex items-center justify-between border-t px-4 py-1 text-[11.5px] text-[var(--text-secondary)]"
        style={{
          backgroundColor: "var(--bg-subtle)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div className="flex items-center gap-4 tabular-nums">
          <span>Active: {activeRunning.length}</span>
          <span>Speed: {formatSpeed(aggregateSpeed)}</span>
          <button
            type="button"
            onClick={() => setShowSettings(true)}
            className="inline-flex items-center gap-1 hover:underline"
            style={{
              color: settings?.securityScanEnabled
                ? "var(--emerald)"
                : "var(--text-muted)",
            }}
          >
            <ShieldCheck size={12} />
            {settings?.securityScanEnabled ? "Shield: Fast 3-Layer" : "Shield: Off"}
          </button>
          <button
            type="button"
            onClick={() => setShowSettings(true)}
            className="hover:underline"
          >
            {bridgeStatus.connectedClients > 0
              ? `Extension: Connected (${bridgeStatus.connectedClients})`
              : bridgeStatus.listeningPort
                ? `Bridge :${bridgeStatus.listeningPort}`
                : "Bridge: Off"}
          </button>
        </div>
        <div className="max-w-[38%] truncate" title={settings?.defaultFolder}>
          {settings?.defaultFolder ?? "..."}
        </div>
      </footer>

      {showBatch && <BatchModal onClose={() => setShowBatch(false)} />}
      {showInstagramGrid && (
        <InstagramGridModal
          initialUrl={igGridInitialUrl}
          onClose={() => {
            setShowInstagramGrid(false);
            setIgGridInitialUrl(undefined);
          }}
        />
      )}
      {showScheduler && <SchedulerModal onClose={() => setShowScheduler(false)} />}
      {showSettings && <SettingsModal onClose={() => setShowSettings(false)} />}
    </div>
  );
}

function ToolbarButton({
  icon,
  label,
  onClick,
  disabled = false,
  title,
}: {
  icon: React.ReactNode;
  label: string;
  onClick: () => void;
  disabled?: boolean;
  title?: string;
}) {
  return (
    <button
      type="button"
      title={title ?? label}
      disabled={disabled}
      onClick={onClick}
      className="inline-flex h-7 items-center gap-1.5 rounded-md px-2 text-[12px] font-medium transition-colors hover:bg-[var(--bg-hover)] disabled:pointer-events-none disabled:opacity-35"
      style={{ color: "var(--text-primary)" }}
    >
      {icon}
      <span>{label}</span>
    </button>
  );
}

function ToolbarDivider() {
  return (
    <div
      className="mx-1 h-4 w-px"
      style={{ backgroundColor: "var(--border-subtle)" }}
    />
  );
}

function SidebarItem({
  icon,
  label,
  count,
  active,
  onClick,
}: {
  icon: React.ReactNode;
  label: string;
  count: number;
  active: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="mb-0.5 flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-[12.5px] transition-colors hover:bg-[var(--bg-hover)]"
      style={{
        backgroundColor: active ? "var(--bg-selected)" : undefined,
        color: active ? "var(--text-primary)" : "var(--text-secondary)",
        fontWeight: active ? 600 : 400,
      }}
    >
      <span className="flex items-center gap-2 truncate">
        {icon}
        <span className="truncate">{label}</span>
      </span>
      <span className="tabular-nums text-[11px] text-[var(--text-muted)]">
        {count}
      </span>
    </button>
  );
}
