import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Play,
  Pause,
  FolderOpen,
  ExternalLink,
  ChevronDown,
  ChevronUp,
  ShieldCheck,
  Copy,
  Check,
} from "lucide-react";
import { useEngineStore } from "@/stores/useEngineStore";
import { SegmentBar } from "@/components/SegmentBar";
import { SecurityBadge } from "@/components/SecurityBadge";
import {
  formatBytes,
  formatEta,
  formatPercent,
  formatSpeed,
} from "@/utils/format";

export function ProgressWindow({ taskId }: { taskId: string }) {
  const {
    tasks,
    initialized,
    init,
    startTask,
    pauseTask,
    openFile,
    revealInExplorer,
    verifyChecksum,
    rescanTaskSecurity,
    setTaskSpeedLimit,
  } = useEngineStore();

  const [tab, setTab] = useState<"status" | "limiter" | "checksum">("status");
  const [showDetails, setShowDetails] = useState(true);
  const [hashing, setHashing] = useState<"sha256" | "md5" | null>(null);
  const [copiedAlgo, setCopiedAlgo] = useState<string | null>(null);
  const [limitKbInput, setLimitKbInput] = useState("");

  useEffect(() => {
    void init();
  }, [init]);

  const task = tasks.find((t) => t.id === taskId) ?? null;

  const taskSpeedLimitBps = task?.speedLimitBps;
  useEffect(() => {
    if (taskSpeedLimitBps !== undefined) {
      setLimitKbInput(
        taskSpeedLimitBps > 0 ? String(Math.round(taskSpeedLimitBps / 1024)) : "",
      );
    }
  }, [task?.id, taskSpeedLimitBps]);

  useEffect(() => {
    if (!task) return;
    const pct = formatPercent(task.downloadedBytes, task.totalSize);
    const title =
      task.status === "completed"
        ? `Complete — ${task.filename}`
        : `${pct} — ${task.filename}`;
    void getCurrentWindow().setTitle(title);
  }, [task?.filename, task?.status, task?.downloadedBytes, task?.totalSize, task]);

  if (!task) {
    return (
      <div className="flex h-screen flex-col items-center justify-center gap-3 text-[var(--text-secondary)]">
        <span>
          {initialized ? "This download was removed." : "Loading download status..."}
        </span>
        {initialized && (
          <button
            type="button"
            onClick={() => void getCurrentWindow().close()}
            className="rounded-md border px-3 py-1 text-[12px]"
            style={{ borderColor: "var(--border-strong)" }}
          >
            Close window
          </button>
        )}
      </div>
    );
  }

  const pctNum =
    task.totalSize && task.totalSize > 0
      ? Math.min(100, (task.downloadedBytes / task.totalSize) * 100)
      : task.status === "completed"
        ? 100
        : 0;

  const handleComputeHash = async (algo: "sha256" | "md5") => {
    setHashing(algo);
    try {
      await verifyChecksum(task.id, algo);
    } finally {
      setHashing(null);
    }
  };

  const handleCopyHash = (algo: string, value: string) => {
    void navigator.clipboard.writeText(value);
    setCopiedAlgo(algo);
    setTimeout(() => setCopiedAlgo(null), 1500);
  };

  return (
    <div
      className="flex h-screen flex-col"
      style={{ backgroundColor: "var(--bg-canvas)" }}
    >
      {/* Tabs */}
      <div
        className="flex items-center gap-1 border-b px-4 pt-2"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <TabButton
          active={tab === "status"}
          label="Download status"
          onClick={() => setTab("status")}
        />
        <TabButton
          active={tab === "limiter"}
          label="Speed limiter"
          onClick={() => setTab("limiter")}
        />
        <TabButton
          active={tab === "checksum"}
          label="File & checksum"
          onClick={() => setTab("checksum")}
        />
      </div>

      {/* Tab Body */}
      <div className="flex min-h-0 flex-1 flex-col overflow-auto p-4">
        {tab === "status" ? (
          <div className="flex min-h-0 flex-1 flex-col gap-3">
            {/* IDM-style telemetry grid */}
            <div
              className="grid grid-cols-[135px_1fr] gap-y-1.5 rounded-md border p-3 text-[12.5px]"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <span className="text-[var(--text-secondary)]">Address</span>
              <span className="truncate font-mono text-[12px] select-text" title={task.url}>
                {task.url}
              </span>

              <span className="text-[var(--text-secondary)]">Status</span>
              <span className="font-medium capitalize">
                {task.status === "running"
                  ? "Receiving data..."
                  : task.errorMessage
                    ? `Failed: ${task.errorMessage}`
                    : task.status}
              </span>

              <span className="text-[var(--text-secondary)]">File size</span>
              <span className="tabular-nums">{formatBytes(task.totalSize)}</span>

              <span className="text-[var(--text-secondary)]">Downloaded</span>
              <span className="tabular-nums font-medium">
                {formatBytes(task.downloadedBytes)} ({pctNum.toFixed(2)}%)
              </span>

              <span className="text-[var(--text-secondary)]">Transfer rate</span>
              <span className="tabular-nums font-semibold" style={{ color: "var(--accent)" }}>
                {task.status === "running" ? formatSpeed(task.speedBps) : "--"}
              </span>

              <span className="text-[var(--text-secondary)]">Time left</span>
              <span className="tabular-nums">
                {task.status === "running" ? formatEta(task.etaSeconds) : "--"}
              </span>

              <span className="text-[var(--text-secondary)]">Resume capability</span>
              <span
                style={{
                  color: task.supportsRange ? "var(--emerald)" : "var(--amber)",
                }}
              >
                {task.supportsRange ? "Yes" : "No"}
              </span>
            </div>

            {/* Overall progress bar */}
            <div
              className="h-3 w-full overflow-hidden rounded-full border"
              style={{
                backgroundColor: "var(--track-bg)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <div
                className="h-full transition-[width] duration-150"
                style={{
                  width: `${pctNum}%`,
                  backgroundColor:
                    task.status === "completed"
                      ? "var(--emerald)"
                      : task.status === "failed"
                        ? "var(--crimson)"
                        : "var(--accent)",
                }}
              />
            </div>

            {/* Live Multi-Segment Telemetry */}
            <div>
              <div className="mb-1 flex items-center justify-between text-[12px] text-[var(--text-secondary)]">
                <span>Start positions and download progress by connection</span>
                <span className="tabular-nums">
                  {task.segments.length} segment{task.segments.length === 1 ? "" : "s"}
                </span>
              </div>
              <SegmentBar
                segments={task.segments}
                totalSize={task.totalSize}
                downloadedBytes={task.downloadedBytes}
                height={22}
              />
            </div>

            {/* Collapsible per-connection table */}
            {showDetails && (
              <div
                className="min-h-0 flex-1 overflow-auto rounded-md border"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                }}
              >
                <table className="w-full border-collapse text-left text-[12px]">
                  <thead
                    className="sticky top-0 border-b"
                    style={{
                      backgroundColor: "var(--bg-subtle)",
                      borderColor: "var(--border-subtle)",
                      color: "var(--text-secondary)",
                    }}
                  >
                    <tr>
                      <th className="px-2.5 py-1.5">No.</th>
                      <th className="px-2.5 py-1.5">Downloaded</th>
                      <th className="px-2.5 py-1.5">Range</th>
                      <th className="px-2.5 py-1.5">Info</th>
                    </tr>
                  </thead>
                  <tbody>
                    {task.segments.length === 0 ? (
                      <tr>
                        <td
                          colSpan={4}
                          className="px-3 py-4 text-center text-[var(--text-muted)]"
                        >
                          {task.status === "completed"
                            ? "All segments written directly in place (zero merge)."
                            : "Waiting for connection segments..."}
                        </td>
                      </tr>
                    ) : (
                      task.segments.map((seg) => {
                        const segTotal =
                          seg.end >= seg.start ? seg.end - seg.start + 1 : 0;
                        const segDone = Math.min(
                          segTotal,
                          Math.max(0, seg.current - seg.start),
                        );
                        return (
                          <tr
                            key={seg.index}
                            className="border-b tabular-nums"
                            style={{ borderColor: "var(--border-subtle)" }}
                          >
                            <td className="px-2.5 py-1 font-medium">
                              {seg.index + 1}
                            </td>
                            <td className="px-2.5 py-1">
                              {formatBytes(segDone)} / {formatBytes(segTotal)}
                            </td>
                            <td className="px-2.5 py-1 text-[var(--text-muted)]">
                              {formatBytes(seg.start)} – {formatBytes(seg.end)}
                            </td>
                            <td className="px-2.5 py-1 capitalize">
                              {seg.status === "receiving"
                                ? `Receiving (${formatSpeed(seg.speedBps)})`
                                : seg.status}
                            </td>
                          </tr>
                        );
                      })
                    )}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        ) : tab === "limiter" ? (
          <div className="space-y-4">
            <div
              className="rounded-md border p-4 space-y-3"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <div className="font-semibold">Live per-download speed limiter</div>
              <p className="text-[12px] text-[var(--text-secondary)]">
                Adjust maximum transfer speed for this download in real time without pausing active connections.
              </p>
              <div className="flex items-center gap-2">
                <input
                  type="number"
                  min={0}
                  value={limitKbInput}
                  onChange={(e) => setLimitKbInput(e.target.value)}
                  placeholder="0 = Unlimited"
                  className="w-40 rounded-md border px-2.5 py-1.5 text-[12.5px] tabular-nums"
                  style={{
                    backgroundColor: "var(--bg-canvas)",
                    borderColor: "var(--border-strong)",
                  }}
                />
                <span className="text-[12px] text-[var(--text-secondary)]">KB/sec</span>
                <button
                  type="button"
                  onClick={() =>
                    void setTaskSpeedLimit(
                      task.id,
                      Math.max(0, Number(limitKbInput) || 0) * 1024,
                    )
                  }
                  className="rounded-md px-3.5 py-1.5 text-[12px] font-semibold text-white"
                  style={{ backgroundColor: "var(--accent)" }}
                >
                  Apply limit
                </button>
              </div>
              <div className="flex flex-wrap gap-2 pt-1">
                {[
                  { label: "Unlimited", bps: 0 },
                  { label: "256 KB/s", bps: 256 * 1024 },
                  { label: "1 MB/s", bps: 1024 * 1024 },
                  { label: "5 MB/s", bps: 5 * 1024 * 1024 },
                  { label: "10 MB/s", bps: 10 * 1024 * 1024 },
                ].map((preset) => (
                  <button
                    key={preset.label}
                    type="button"
                    onClick={() => void setTaskSpeedLimit(task.id, preset.bps)}
                    className="rounded border px-2.5 py-1 text-[12px] hover:bg-[var(--bg-hover)]"
                    style={{
                      borderColor:
                        task.speedLimitBps === preset.bps
                          ? "var(--accent)"
                          : "var(--border-strong)",
                      color:
                        task.speedLimitBps === preset.bps
                          ? "var(--accent)"
                          : "var(--text-primary)",
                    }}
                  >
                    {preset.label}
                  </button>
                ))}
              </div>
            </div>
          </div>
        ) : (
          <div className="space-y-3">
            <div
              className="rounded-md border p-3 text-[12.5px] space-y-1.5"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <div className="text-[var(--text-secondary)]">Output path</div>
              <div className="font-mono text-[12px] break-all select-text">
                {task.outputFolder.replace(/[\\/]$/, "")}
                {task.outputFolder.includes("/") ? "/" : "\\"}
                {task.filename}
              </div>
              {task.etag && (
                <div className="pt-1 text-[12px] text-[var(--text-secondary)]">
                  ETag: <span className="font-mono">{task.etag}</span>
                </div>
              )}
            </div>

            <div
              className="rounded-md border p-3 space-y-2"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <div className="flex items-center justify-between">
                <span className="font-medium">Fast 3-Layer Security Shield</span>
                <button
                  type="button"
                  disabled={
                    task.status !== "completed" ||
                    task.securityReport?.status === "scanning"
                  }
                  onClick={() => void rescanTaskSecurity(task.id)}
                  className="rounded border px-2.5 py-1 text-[12px] font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
                  style={{ borderColor: "var(--border-strong)" }}
                >
                  {task.securityReport?.status === "scanning"
                    ? "Scanning..."
                    : "Rescan file"}
                </button>
              </div>
              <div>
                <SecurityBadge report={task.securityReport} compact={false} />
              </div>
            </div>

            <div
              className="rounded-md border p-3 space-y-3"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-subtle)",
              }}
            >
              <div className="flex items-center justify-between">
                <span className="flex items-center gap-1.5 font-medium">
                  <ShieldCheck size={15} style={{ color: "var(--emerald)" }} />
                  Integrity verification
                </span>
                <div className="flex gap-2">
                  <button
                    type="button"
                    disabled={hashing !== null || task.status !== "completed"}
                    onClick={() => void handleComputeHash("sha256")}
                    className="rounded border px-2.5 py-1 text-[12px] font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
                    style={{ borderColor: "var(--border-strong)" }}
                  >
                    {hashing === "sha256" ? "Computing..." : "Compute SHA-256"}
                  </button>
                  <button
                    type="button"
                    disabled={hashing !== null || task.status !== "completed"}
                    onClick={() => void handleComputeHash("md5")}
                    className="rounded border px-2.5 py-1 text-[12px] font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
                    style={{ borderColor: "var(--border-strong)" }}
                  >
                    {hashing === "md5" ? "Computing..." : "Compute MD5"}
                  </button>
                </div>
              </div>

              {(["sha256", "md5"] as const).map((algo) => {
                const value = task.checksums[algo];
                return (
                  <div key={algo} className="space-y-1">
                    <div className="text-[11.5px] uppercase text-[var(--text-muted)]">
                      {algo}
                    </div>
                    <div
                      className="flex items-center justify-between rounded border px-2.5 py-1.5 font-mono text-[11.5px]"
                      style={{
                        backgroundColor: "var(--bg-subtle)",
                        borderColor: "var(--border-subtle)",
                      }}
                    >
                      <span className="truncate select-text">
                        {value ?? "Not calculated yet"}
                      </span>
                      {value && (
                        <button
                          type="button"
                          onClick={() => handleCopyHash(algo, value)}
                          className="ml-2 shrink-0 opacity-75 hover:opacity-100"
                        >
                          {copiedAlgo === algo ? (
                            <Check size={13} style={{ color: "var(--emerald)" }} />
                          ) : (
                            <Copy size={13} />
                          )}
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>

      {/* Footer Actions */}
      <footer
        className="flex items-center justify-between border-t px-4 py-2.5"
        style={{
          backgroundColor: "var(--bg-surface)",
          borderColor: "var(--border-subtle)",
        }}
      >
        <div>
          {tab === "status" && (
            <button
              type="button"
              onClick={() => setShowDetails((v) => !v)}
              className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[12px] hover:bg-[var(--bg-hover)]"
              style={{ borderColor: "var(--border-strong)" }}
            >
              {showDetails ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
              {showDetails ? "Hide details" : "Show details"}
            </button>
          )}
        </div>

        <div className="flex items-center gap-2">
          {task.status === "completed" ? (
            <>
              <button
                type="button"
                onClick={() => void revealInExplorer(task.id)}
                className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-[12.5px] font-medium hover:bg-[var(--bg-hover)]"
                style={{ borderColor: "var(--border-strong)" }}
              >
                <FolderOpen size={14} />
                Open folder
              </button>
              <button
                type="button"
                disabled={task.securityReport?.status === "malicious"}
                title={
                  task.securityReport?.status === "malicious"
                    ? "Blocked: Security Shield flagged this file as a threat"
                    : "Open file"
                }
                onClick={() => void openFile(task.id)}
                className="inline-flex items-center gap-1.5 rounded-md px-3.5 py-1.5 text-[12.5px] font-semibold text-white disabled:opacity-40"
                style={{ backgroundColor: "var(--emerald)" }}
              >
                <ExternalLink size={14} />
                {task.securityReport?.status === "malicious"
                  ? "Blocked (Threat)"
                  : "Open file"}
              </button>
            </>
          ) : task.status === "running" ? (
            <button
              type="button"
              onClick={() => void pauseTask(task.id)}
              className="inline-flex items-center gap-1.5 rounded-md border px-3.5 py-1.5 text-[12.5px] font-medium hover:bg-[var(--bg-hover)]"
              style={{ borderColor: "var(--border-strong)" }}
            >
              <Pause size={14} />
              Pause
            </button>
          ) : (
            <button
              type="button"
              onClick={() => void startTask(task.id)}
              className="inline-flex items-center gap-1.5 rounded-md px-3.5 py-1.5 text-[12.5px] font-semibold text-white"
              style={{ backgroundColor: "var(--accent)" }}
            >
              <Play size={14} />
              Resume
            </button>
          )}
          <button
            type="button"
            onClick={() => void getCurrentWindow().close()}
            className="rounded-md border px-3 py-1.5 text-[12.5px] hover:bg-[var(--bg-hover)]"
            style={{ borderColor: "var(--border-strong)" }}
          >
            Close
          </button>
        </div>
      </footer>
    </div>
  );
}

function TabButton({
  active,
  label,
  onClick,
}: {
  active: boolean;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="border-b-2 px-3 py-1.5 text-[12.5px] font-medium transition-colors"
      style={{
        borderColor: active ? "var(--accent)" : "transparent",
        color: active ? "var(--text-primary)" : "var(--text-secondary)",
      }}
    >
      {label}
    </button>
  );
}
