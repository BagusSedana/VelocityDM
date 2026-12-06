import { useEffect, useMemo, useRef, useState } from "react";
import {
  Plus,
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
  CalendarClock,
  Settings,
  Gauge,
  PictureInPicture2,
  Square,
} from "lucide-react";
import { useEngineStore } from "@/stores/useEngineStore";
import { TaskTable } from "@/components/TaskTable";
import { SegmentBar } from "@/components/SegmentBar";
import { BatchModal } from "@/components/BatchModal";
import { SchedulerModal } from "@/components/SchedulerModal";
import { SettingsModal } from "@/components/SettingsModal";
import { formatBytes, formatPercent, formatSpeed } from "@/utils/format";

function sidebarCategoryIcon(id: string) {
  const p = { size: 15, className: "shrink-0 opacity-80" };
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
  "zip", "rar", "7z", "tar", "gz", "zst", "exe", "msi", "iso", "apk",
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
    startTask,
    pauseTask,
    pauseAll,
    removeTask,
    setTaskQueue,
    startQueue,
    stopQueue,
    setGlobalSpeedLimit,
    verifyChecksum,
    relinkTask,
    openFile,
    revealInExplorer,
    openFileInfoWindow,
    openProgressWindow,
    toggleDropBasketWindow,
  } = useEngineStore();

  const [relinkUrl, setRelinkUrl] = useState("");
  const [relinkOpen, setRelinkOpen] = useState(false);
  const [relinkBusy, setRelinkBusy] = useState(false);
  const [showBatch, setShowBatch] = useState(false);
  const [showScheduler, setShowScheduler] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const lastClipboardRef = useRef<string>("");

  useEffect(() => {
    void init();
  }, [init]);

  // Keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "n") {
        e.preventDefault();
        void openFileInfoWindow();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [openFileInfoWindow]);

  // Optional Clipboard URL monitor when enabled in settings (checks on focus + 2s interval; never self-triggers)
  useEffect(() => {
    if (!settings?.clipboardMonitorEnabled) return;

    // Snapshot current clipboard once on enable so pre-existing clipboard text doesn't unexpectedly pop up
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

  return (
    <div className="flex h-screen flex-col">
      {/* Top IDM Action Toolbar */}
      <header
        className="flex flex-wrap items-center justify-between gap-2 border-b px-3 py-2"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div className="flex items-center gap-1">
          <ToolbarButton
            primary
            icon={<Plus size={15} />}
            label="Add URL"
            title="Add new download (Ctrl+N)"
            onClick={() => void openFileInfoWindow()}
          />
          <ToolbarButton
            icon={<ListPlus size={15} />}
            label="Batch"
            title="Batch download with ranges [001-050] or URL list"
            onClick={() => setShowBatch(true)}
          />
          <ToolbarDivider />
          <ToolbarButton
            icon={<Play size={15} />}
            label="Resume"
            disabled={
              !selectedTasks.some(
                (t) => t.status !== "completed" && t.status !== "running",
              )
            }
            onClick={handleResumeSelected}
          />
          <ToolbarButton
            icon={<Pause size={15} />}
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
            icon={<OctagonX size={15} />}
            label="Stop all"
            disabled={!hasStoppable}
            onClick={() => void pauseAll()}
          />
          <ToolbarDivider />
          <ToolbarButton
            icon={<Trash2 size={15} />}
            label="Remove"
            disabled={selectedTasks.length === 0}
            onClick={handleDeleteSelected}
          />
          <ToolbarButton
            icon={<CheckCheck size={15} />}
            label="Clear finished"
            disabled={counts.finished === 0}
            onClick={handleClearCompleted}
          />
          <ToolbarDivider />
          <ToolbarButton
            icon={<CalendarClock size={15} />}
            label="Scheduler"
            onClick={() => setShowScheduler(true)}
          />
          <ToolbarButton
            icon={<Settings size={15} />}
            label="Options"
            onClick={() => setShowSettings(true)}
          />
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={cycleQuickSpeedLimit}
            title="Click to cycle global speed limit"
            className="inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-[12px] tabular-nums hover:bg-[var(--bg-hover)]"
            style={{
              backgroundColor: limitBps > 0 ? "var(--accent-soft)" : "var(--bg-subtle)",
              borderColor: limitBps > 0 ? "var(--accent)" : "var(--border-subtle)",
              color: limitBps > 0 ? "var(--accent)" : "var(--text-secondary)",
            }}
          >
            <Gauge size={13} />
            {limitBps > 0 ? `Limit: ${formatSpeed(limitBps)}` : "Limit: Off"}
          </button>

          <div
            className="flex items-center gap-1.5 rounded-md border px-2.5 py-1"
            style={{
              backgroundColor: "var(--bg-subtle)",
              borderColor: "var(--border-subtle)",
            }}
          >
            <Search size={13} className="opacity-60" />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Search downloads..."
              className="w-40 bg-transparent text-[12.5px] outline-none placeholder:text-[var(--text-muted)]"
            />
            {searchQuery && (
              <button
                type="button"
                onClick={() => setSearchQuery("")}
                className="opacity-60 hover:opacity-100"
              >
                <X size={12} />
              </button>
            )}
          </div>

          <button
            type="button"
            onClick={() => void toggleDropBasketWindow()}
            title="Toggle floating Drop Basket"
            className="flex h-8 w-8 items-center justify-center rounded-md border hover:bg-[var(--bg-hover)]"
            style={{ borderColor: "var(--border-subtle)" }}
          >
            <PictureInPicture2 size={15} />
          </button>

          <button
            type="button"
            onClick={toggleTheme}
            title={theme === "dark" ? "Switch to light mode" : "Switch to dark mode"}
            className="flex h-8 w-8 items-center justify-center rounded-md border hover:bg-[var(--bg-hover)]"
            style={{ borderColor: "var(--border-subtle)" }}
          >
            {theme === "dark" ? <Sun size={15} /> : <Moon size={15} />}
          </button>
        </div>
      </header>

      {errorBanner && (
        <div
          className="flex items-center justify-between border-b px-3 py-1.5 text-[12px]"
          style={{
            backgroundColor: "rgba(220, 38, 38, 0.14)",
            borderColor: "var(--crimson)",
            color: "var(--crimson)",
          }}
        >
          <span className="truncate">{errorBanner}</span>
          <button
            type="button"
            onClick={clearError}
            className="ml-3 rounded px-1.5 py-0.5 hover:bg-black/10"
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Main Split Body */}
      <div className="flex min-h-0 flex-1">
        {/* Left Sidebar: Views, Categories & Queues */}
        <aside
          className="flex w-54 shrink-0 flex-col border-r py-2"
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
              label="Unfinished"
              count={counts.unfinished}
              active={activeFilter === "unfinished"}
              onClick={() => setActiveFilter("unfinished")}
            />
            <SidebarItem
              icon={<CheckCircle2 size={15} />}
              label="Finished"
              count={counts.finished}
              active={activeFilter === "finished"}
              onClick={() => setActiveFilter("finished")}
            />
          </div>

          <div
            className="mx-3 my-2 border-t"
            style={{ borderColor: "var(--border-subtle)" }}
          />

          <div className="px-3 pb-1 text-[11.5px] font-medium text-[var(--text-muted)]">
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
            className="mx-3 my-2 border-t"
            style={{ borderColor: "var(--border-subtle)" }}
          />

          <div className="flex items-center justify-between px-3 pb-1">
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

        {/* Right Pane: Task Table + Bottom Live Segment Inspector */}
        <main className="flex min-w-0 flex-1 flex-col">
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
              <div>
                <p className="text-[14px] font-medium">
                  {tasks.length === 0
                    ? "No downloads yet"
                    : "No downloads match this filter"}
                </p>
                <p className="mt-1 text-[12.5px] text-[var(--text-secondary)]">
                  {tasks.length === 0
                    ? "Add a direct link, .m3u8 HLS stream, or YouTube URL to begin."
                    : "Try clearing the search box or switching categories/queues."}
                </p>
              </div>
              {tasks.length === 0 && (
                <div className="mt-1 flex gap-2">
                  <button
                    type="button"
                    onClick={() => void openFileInfoWindow()}
                    className="inline-flex items-center gap-1.5 rounded-md px-3.5 py-1.5 text-[12.5px] font-medium text-white"
                    style={{ backgroundColor: "var(--accent)" }}
                  >
                    <Plus size={14} />
                    Add URL
                  </button>
                  <button
                    type="button"
                    onClick={() => setShowBatch(true)}
                    className="inline-flex items-center gap-1.5 rounded-md border px-3.5 py-1.5 text-[12.5px] font-medium hover:bg-[var(--bg-hover)]"
                    style={{ borderColor: "var(--border-strong)" }}
                  >
                    <ListPlus size={14} />
                    Batch download
                  </button>
                </div>
              )}
            </div>
          ) : (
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
              onCopyUrl={(u) => {
                suppressClipboardUrl(u);
                lastClipboardRef.current = u;
                void navigator.clipboard.writeText(u);
              }}
            />
          )}

          {/* Selected-Task Live Segment Inspector */}
          {primaryTask && (
            <section
              className="border-t px-4 py-2.5"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <div className="mb-1.5 flex items-center justify-between gap-4">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="truncate font-semibold">
                      {primaryTask.filename}
                    </span>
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
                      : `${primaryTask.connections} max connections`}
                  </span>
                  {primaryTask.status === "failed" && (
                    <button
                      type="button"
                      onClick={() => {
                        const nextOpen = !relinkOpen;
                        setRelinkUrl(primaryTask.url);
                        setRelinkOpen(nextOpen);
                        void setRelinkCaptureTask(nextOpen ? primaryTask.id : null);
                      }}
                      className="inline-flex items-center gap-1 rounded border px-2 py-1 text-[12px] font-medium hover:bg-[var(--bg-hover)]"
                      style={{ borderColor: "var(--amber)", color: "var(--amber)" }}
                    >
                      <Link2 size={13} />
                      Refresh address
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => void openProgressWindow(primaryTask.id)}
                    className="inline-flex items-center gap-1 rounded border px-2.5 py-1 text-[12px] hover:bg-[var(--bg-hover)]"
                    style={{ borderColor: "var(--border-strong)" }}
                  >
                    <Activity size={13} />
                    Progress window
                  </button>
                </div>
              </div>

              <SegmentBar
                segments={primaryTask.segments}
                totalSize={primaryTask.totalSize}
                downloadedBytes={primaryTask.downloadedBytes}
                height={16}
              />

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
                    className="flex-1 rounded border px-2.5 py-1 text-[12px] outline-none"
                    style={{
                      backgroundColor: "var(--bg-subtle)",
                      borderColor: "var(--border-strong)",
                    }}
                  />
                  <button
                    type="button"
                    disabled={relinkBusy}
                    onClick={() => void handleRelinkSubmit()}
                    className="rounded px-3 py-1 text-[12px] font-medium text-white"
                    style={{ backgroundColor: "var(--accent)" }}
                  >
                    {relinkBusy ? "Checking..." : "Update & resume"}
                  </button>
                </div>
              )}

              {primaryTask.checksums.sha256 && (
                <div className="mt-1.5 truncate text-[11.5px] text-[var(--text-secondary)]">
                  SHA-256:{" "}
                  <span className="font-mono select-text">
                    {primaryTask.checksums.sha256}
                  </span>
                </div>
              )}
            </section>
          )}
        </main>
      </div>

      {/* Footer Status Bar */}
      <footer
        className="flex items-center justify-between border-t px-3 py-1 text-[11.5px] text-[var(--text-secondary)]"
        style={{
          backgroundColor: "var(--bg-subtle)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div className="flex items-center gap-4 tabular-nums">
          <span>Active: {activeRunning.length}</span>
          <span>Total speed: {formatSpeed(aggregateSpeed)}</span>
          <button
            type="button"
            onClick={() => setShowSettings(true)}
            className="hover:underline"
          >
            {bridgeStatus.connectedClients > 0
              ? `Extension: Connected (${bridgeStatus.connectedClients})`
              : bridgeStatus.listeningPort
                ? `Bridge: :${bridgeStatus.listeningPort}`
                : "Bridge: Off"}
          </button>
        </div>
        <div className="truncate max-w-[40%]" title={settings?.defaultFolder}>
          Save folder: {settings?.defaultFolder ?? "..."}
        </div>
      </footer>

      {showBatch && <BatchModal onClose={() => setShowBatch(false)} />}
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
  primary = false,
  title,
}: {
  icon: React.ReactNode;
  label: string;
  onClick: () => void;
  disabled?: boolean;
  primary?: boolean;
  title?: string;
}) {
  return (
    <button
      type="button"
      title={title ?? label}
      disabled={disabled}
      onClick={onClick}
      className="inline-flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-[12.5px] font-medium transition-colors disabled:opacity-40 hover:opacity-90"
      style={
        primary
          ? {
              backgroundColor: "var(--accent)",
              color: "#ffffff",
            }
          : {
              color: "var(--text-primary)",
            }
      }
    >
      {icon}
      <span>{label}</span>
    </button>
  );
}

function ToolbarDivider() {
  return (
    <div
      className="mx-1 h-5 w-px"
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
      className="mb-0.5 flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-[12.5px] transition-colors"
      style={{
        backgroundColor: active ? "var(--bg-selected)" : "transparent",
        color: active ? "var(--text-primary)" : "var(--text-secondary)",
        fontWeight: active ? 600 : 400,
      }}
    >
      <span className="flex items-center gap-2 truncate">
        {icon}
        <span className="truncate">{label}</span>
      </span>
      <span className="tabular-nums text-[11.5px] text-[var(--text-muted)]">
        {count}
      </span>
    </button>
  );
}
