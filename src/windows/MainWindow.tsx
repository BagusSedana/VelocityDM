import { useEffect, useMemo, useState } from "react";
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
} from "lucide-react";
import { useEngineStore } from "@/stores/useEngineStore";
import { TaskTable } from "@/components/TaskTable";
import { SegmentBar } from "@/components/SegmentBar";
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

export function MainWindow() {
  const {
    tasks,
    categories,
    settings,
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
    startTask,
    pauseTask,
    pauseAll,
    removeTask,
    verifyChecksum,
    relinkTask,
    openFile,
    revealInExplorer,
    openFileInfoWindow,
    openProgressWindow,
  } = useEngineStore();

  const [relinkUrl, setRelinkUrl] = useState("");
  const [relinkOpen, setRelinkOpen] = useState(false);
  const [relinkBusy, setRelinkBusy] = useState(false);

  useEffect(() => {
    void init();
  }, [init]);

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

  const counts = useMemo(() => {
    const byCat: Record<string, number> = {};
    let unfinished = 0;
    let finished = 0;
    for (const t of tasks) {
      byCat[t.categoryId] = (byCat[t.categoryId] ?? 0) + 1;
      if (t.status === "completed") finished++;
      else unfinished++;
    }
    return { all: tasks.length, unfinished, finished, byCat };
  }, [tasks]);

  const filteredTasks = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return tasks.filter((t) => {
      if (activeFilter === "unfinished" && t.status === "completed") return false;
      if (activeFilter === "finished" && t.status !== "completed") return false;
      if (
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
      if (t.status === "running" || t.status === "waiting" || t.status === "queued") {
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
      await startTask(primaryTask.id);
      setRelinkUrl("");
      setRelinkOpen(false);
    } catch {
      // store surfaces errorBanner
    } finally {
      setRelinkBusy(false);
    }
  };

  return (
    <div className="flex h-screen flex-col">
      {/* Top IDM Action Toolbar */}
      <header
        className="flex items-center justify-between border-b px-3 py-2"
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
            disabled={activeRunning.length === 0}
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
          <ToolbarButton
            icon={<Activity size={15} />}
            label="Details"
            disabled={!primaryTask}
            onClick={() => primaryTask && void openProgressWindow(primaryTask.id)}
          />
        </div>

        <div className="flex items-center gap-2">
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
              className="w-48 bg-transparent text-[12.5px] outline-none placeholder:text-[var(--text-muted)]"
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
        {/* Left Sidebar: Views & IDM Categories */}
        <aside
          className="flex w-52 shrink-0 flex-col border-r py-2"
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
            className="mx-3 my-2.5 border-t"
            style={{ borderColor: "var(--border-subtle)" }}
          />

          <div className="px-3 pb-1 text-[11.5px] font-medium text-[var(--text-muted)]">
            Categories
          </div>
          <div className="flex-1 overflow-y-auto px-2">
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
                    ? "Add a direct HTTP or HTTPS link to start a multi-segment download."
                    : "Try clearing the search box or switching categories."}
                </p>
              </div>
              {tasks.length === 0 && (
                <button
                  type="button"
                  onClick={() => void openFileInfoWindow()}
                  className="mt-1 inline-flex items-center gap-1.5 rounded-md px-3.5 py-1.5 text-[12.5px] font-medium text-white"
                  style={{ backgroundColor: "var(--accent)" }}
                >
                  <Plus size={14} />
                  Add URL
                </button>
              )}
            </div>
          ) : (
            <TaskTable
              tasks={filteredTasks}
              categories={categories}
              selectedTaskIds={selectedTaskIds}
              onSelectChange={setSelectedTaskIds}
              onStart={(id) => void startTask(id)}
              onPause={(id) => void pauseTask(id)}
              onRemove={(id, del) => void removeTask(id, del)}
              onOpenFile={(id) => void openFile(id)}
              onRevealFolder={(id) => void revealInExplorer(id)}
              onOpenProgress={(id) => void openProgressWindow(id)}
              onVerifySha256={(id) => void verifyChecksum(id, "sha256")}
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
                        setRelinkUrl(primaryTask.url);
                        setRelinkOpen((v) => !v);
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
                    className="rounded border px-2.5 py-1 text-[12px] hover:bg-[var(--bg-hover)]"
                    style={{ borderColor: "var(--border-strong)" }}
                  >
                    Open progress window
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
          <span>Total items: {tasks.length}</span>
        </div>
        <div className="truncate max-w-[45%]" title={settings?.defaultFolder}>
          Save folder: {settings?.defaultFolder ?? "..."}
        </div>
      </footer>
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
      className="inline-flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-[12.5px] font-medium transition-colors disabled:opacity-40"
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
