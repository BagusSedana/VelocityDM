import { useEffect, useRef, useState } from "react";
import { open as openFolderDialog } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  FolderOpen,
  Loader2,
  Download,
  Clock,
  CheckCircle2,
  AlertCircle,
  RefreshCw,
} from "lucide-react";
import type { MediaFormat, RemoteFileDto } from "@protocol/index";
import { useEngineStore } from "@/stores/useEngineStore";
import { detectUrlSource } from "@/utils/url-detect";
import { formatBytes } from "@/utils/format";

function applyMediaFormatExtension(name: string, fmt: MediaFormat): string {
  if (!name.trim()) return name;
  const targetExt =
    fmt === "audioMp3"
      ? "mp3"
      : fmt === "audioM4a"
        ? "m4a"
        : fmt === "videoBest" || fmt === "video1080p" || fmt === "video720p"
          ? "mp4"
          : null;
  if (!targetExt) return name;
  const dot = name.lastIndexOf(".");
  const stem = dot > 0 ? name.slice(0, dot) : name;
  return `${stem}.${targetExt}`;
}

export function FileInfoWindow({
  initialUrl,
  initialFormat,
}: {
  initialUrl?: string;
  initialFormat?: MediaFormat;
}) {
  const {
    categories,
    queues,
    settings,
    init,
    probeUrl,
    addTask,
    resolveCategoryFolder,
    listRecentFolders,
  } = useEngineStore();

  const [url, setUrl] = useState(initialUrl ?? "");
  const [filename, setFilename] = useState("");
  const [categoryId, setCategoryId] = useState("");
  const [queueId, setQueueId] = useState("");
  const [mediaFormat, setMediaFormat] = useState<MediaFormat>(
    initialFormat ?? "auto",
  );
  const mediaFormatRef = useRef<MediaFormat>(initialFormat ?? "auto");
  mediaFormatRef.current = mediaFormat;
  const [outputFolder, setOutputFolder] = useState("");
  const [recentFolders, setRecentFolders] = useState<string[]>([]);
  const [connections, setConnections] = useState(8);
  const [description, setDescription] = useState("");
  const defaultsAppliedRef = useRef(false);

  const [probing, setProbing] = useState(false);
  const [probed, setProbed] = useState<RemoteFileDto | null>(null);
  const [probeError, setProbeError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    void (async () => {
      await init();
      const recent = await listRecentFolders().catch(() => []);
      setRecentFolders(recent);
    })();
  }, [init, listRecentFolders]);

  useEffect(() => {
    if (settings && !defaultsAppliedRef.current) {
      defaultsAppliedRef.current = true;
      setConnections(settings.defaultConnections || 8);
      setOutputFolder(settings.defaultFolder);
    }
  }, [settings]);

  const runProbe = async (targetUrl: string) => {
    const clean = targetUrl.trim();
    if (!clean.startsWith("http://") && !clean.startsWith("https://")) return;
    setProbing(true);
    setProbeError(null);
    try {
      const info = await probeUrl(clean);
      setProbed(info);
      const isMedia = detectUrlSource(clean)?.kind === "media";
      const displayName = isMedia
        ? applyMediaFormatExtension(info.filename, mediaFormatRef.current)
        : info.filename;
      setFilename(displayName);

      // Auto-select matching category by extension (custom categories first, matching Rust core)
      const ext = displayName.includes(".")
        ? displayName.split(".").pop()?.toLowerCase() ?? ""
        : "";
      const matched =
        categories.find(
          (c) => !c.isBuiltin && c.extensions.some((x) => x.toLowerCase() === ext),
        ) ??
        categories.find(
          (c) => c.isBuiltin && c.extensions.some((x) => x.toLowerCase() === ext),
        ) ??
        categories.find((c) => c.id === "general");

      if (matched) {
        setCategoryId(matched.id);
        const resolved = await resolveCategoryFolder(matched.id).catch(() => "");
        if (resolved) setOutputFolder(resolved);
      }
    } catch (err) {
      setProbed(null);
      setProbeError(String(err));
    } finally {
      setProbing(false);
    }
  };

  useEffect(() => {
    if (initialUrl && categories.length > 0) {
      void runProbe(initialUrl);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [initialUrl, categories.length]);

  useEffect(() => {
    let unlistenUrl: (() => void) | null = null;
    let unlistenFmt: (() => void) | null = null;
    void listen<string>("file-info-format", (event) => {
      const nextFmt = event.payload as MediaFormat;
      if (nextFmt) {
        setMediaFormat(nextFmt);
      }
    }).then((fn) => {
      unlistenFmt = fn;
    });
    void listen<string>("file-info-url", (event) => {
      const next = event.payload?.trim();
      if (next) {
        setUrl(next);
        void runProbe(next);
      }
    }).then((fn) => {
      unlistenUrl = fn;
    });
    return () => {
      unlistenUrl?.();
      unlistenFmt?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [categories]);

  const detectedSource = detectUrlSource(url);
  const isNonMediaLink =
    detectedSource !== null && detectedSource.kind !== "media";

  const handleMediaFormatChange = async (nextFmt: MediaFormat) => {
    setMediaFormat(nextFmt);
    if (filename.trim() && !isNonMediaLink) {
      const nextName = applyMediaFormatExtension(filename, nextFmt);
      setFilename(nextName);
      const ext = nextName.includes(".")
        ? nextName.split(".").pop()?.toLowerCase() ?? ""
        : "";
      const matched =
        categories.find(
          (c) => !c.isBuiltin && c.extensions.some((x) => x.toLowerCase() === ext),
        ) ??
        categories.find(
          (c) => c.isBuiltin && c.extensions.some((x) => x.toLowerCase() === ext),
        );
      if (matched) {
        setCategoryId(matched.id);
        const resolved = await resolveCategoryFolder(matched.id).catch(() => "");
        if (resolved) setOutputFolder(resolved);
      }
    }
  };

  const handleCategoryChange = async (newCatId: string) => {
    setCategoryId(newCatId);
    if (!newCatId) {
      if (settings) setOutputFolder(settings.defaultFolder);
      return;
    }
    const resolved = await resolveCategoryFolder(newCatId).catch(() => "");
    if (resolved) setOutputFolder(resolved);
  };

  const handleBrowse = async () => {
    const picked = await openFolderDialog({
      directory: true,
      multiple: false,
      defaultPath: outputFolder || undefined,
    });
    if (typeof picked === "string" && picked.length > 0) {
      setOutputFolder(picked);
    }
  };

  const handleSubmit = async (startImmediately: boolean) => {
    const clean = url.trim();
    if (!clean) {
      setProbeError("Enter a valid http:// or https:// download URL.");
      return;
    }
    setSubmitting(true);
    setProbeError(null);
    try {
      await addTask({
        url: clean,
        filename: filename.trim() || null,
        outputFolder: outputFolder.trim() || null,
        categoryId: categoryId || null,
        queueId: queueId || null,
        mediaFormat: isNonMediaLink ? "auto" : mediaFormat,
        connections,
        description: description.trim(),
        startImmediately,
        probed,
      });
      await getCurrentWindow().close();
    } catch (err) {
      setProbeError(String(err));
      setSubmitting(false);
    }
  };

  return (
    <div
      className="flex h-screen flex-col justify-between p-4"
      style={{ backgroundColor: "var(--bg-canvas)" }}
    >
      <div className="space-y-3">
        {/* URL Row */}
        <div>
          <label className="mb-1 block text-[12px] font-medium text-[var(--text-secondary)]">
            Download URL
          </label>
          <div className="flex gap-2">
            <input
              type="url"
              autoFocus
              value={url}
              onChange={(e) => {
                setUrl(e.target.value);
                setProbed(null);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") void runProbe(url);
              }}
              onPaste={(e) => {
                const pasted = e.clipboardData.getData("text");
                if (pasted.startsWith("http")) {
                  setTimeout(() => void runProbe(pasted), 30);
                }
              }}
              placeholder="https://example.com/archive.zip"
              className="flex-1 rounded-md border px-2.5 py-1.5 text-[12.5px] outline-none focus:border-[var(--accent)]"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            />
            <button
              type="button"
              disabled={probing || !url.trim()}
              onClick={() => void runProbe(url)}
              className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-[12px] font-medium hover:bg-[var(--bg-hover)] disabled:opacity-50"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            >
              {probing ? (
                <Loader2 size={13} className="animate-spin" />
              ) : (
                <RefreshCw size={13} />
              )}
              Check
            </button>
          </div>
        </div>

        {/* Category, Format, Queue & Connections Row */}
        <div className="grid grid-cols-2 gap-3">
          <div>
            <label className="mb-1 block text-[12px] font-medium text-[var(--text-secondary)]">
              Category
            </label>
            <select
              value={categoryId}
              onChange={(e) => void handleCategoryChange(e.target.value)}
              className="w-full rounded-md border px-2.5 py-1.5 text-[12.5px] outline-none"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            >
              <option value="">Auto (by file type)</option>
              {categories.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label className="mb-1 block text-[12px] font-medium text-[var(--text-secondary)]">
              Media format (YouTube / Audio)
            </label>
            <select
              value={isNonMediaLink ? "auto" : mediaFormat}
              disabled={isNonMediaLink}
              onChange={(e) =>
                void handleMediaFormatChange(e.target.value as MediaFormat)
              }
              className="w-full rounded-md border px-2.5 py-1.5 text-[12.5px] outline-none disabled:opacity-50"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            >
              <option value="auto">
                {isNonMediaLink ? "Original file" : "Auto (original)"}
              </option>
              <option value="videoBest">Best Video (MP4)</option>
              <option value="video1080p">Video 1080p (MP4)</option>
              <option value="video720p">Video 720p (MP4)</option>
              <option value="audioMp3">Audio MP3 (320k)</option>
              <option value="audioM4a">Audio M4A</option>
            </select>
          </div>
          <div>
            <label className="mb-1 block text-[12px] font-medium text-[var(--text-secondary)]">
              Queue
            </label>
            <select
              value={queueId}
              onChange={(e) => setQueueId(e.target.value)}
              className="w-full rounded-md border px-2.5 py-1.5 text-[12.5px] outline-none"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            >
              <option value="">None (Direct)</option>
              {queues.map((q) => (
                <option key={q.id} value={q.id}>
                  {q.name}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label className="mb-1 block text-[12px] font-medium text-[var(--text-secondary)]">
              Connections
            </label>
            <select
              value={connections}
              onChange={(e) => setConnections(Number(e.target.value))}
              className="w-full rounded-md border px-2.5 py-1.5 text-[12.5px] outline-none tabular-nums"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            >
              {[1, 2, 4, 8, 16, 32].map((n) => (
                <option key={n} value={n}>
                  {n} {n === 1 ? "stream" : "segments"}
                </option>
              ))}
            </select>
          </div>
        </div>

        {/* File name & Save folder */}
        <div>
          <label className="mb-1 block text-[12px] font-medium text-[var(--text-secondary)]">
            File name
          </label>
          <input
            type="text"
            value={filename}
            onChange={(e) => setFilename(e.target.value)}
            placeholder="Auto-detected from server"
            className="w-full rounded-md border px-2.5 py-1.5 text-[12.5px] outline-none"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-strong)",
            }}
          />
        </div>

        <div>
          <label className="mb-1 block text-[12px] font-medium text-[var(--text-secondary)]">
            Save in folder
          </label>
          <div className="flex gap-2">
            <input
              type="text"
              list="recent-folders-list"
              value={outputFolder}
              onChange={(e) => setOutputFolder(e.target.value)}
              className="flex-1 rounded-md border px-2.5 py-1.5 text-[12.5px] outline-none"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            />
            <datalist id="recent-folders-list">
              {recentFolders.map((f) => (
                <option key={f} value={f} />
              ))}
            </datalist>
            <button
              type="button"
              onClick={() => void handleBrowse()}
              className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-[12px] font-medium hover:bg-[var(--bg-hover)]"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            >
              <FolderOpen size={14} />
              Browse
            </button>
          </div>
        </div>

        <div>
          <label className="mb-1 block text-[12px] font-medium text-[var(--text-secondary)]">
            Description (optional)
          </label>
          <input
            type="text"
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            placeholder="Notes about this download..."
            className="w-full rounded-md border px-2.5 py-1.5 text-[12.5px] outline-none"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-strong)",
            }}
          />
        </div>

        {/* Probe summary box */}
        <div
          className="flex items-center justify-between rounded-md border px-3 py-2 text-[12px]"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-subtle)",
          }}
        >
          {probing ? (
            <span className="flex items-center gap-2 text-[var(--text-secondary)]">
              <Loader2 size={14} className="animate-spin" />
              Inspecting remote file headers...
            </span>
          ) : probeError ? (
            <span
              className="flex items-center gap-2 truncate"
              style={{ color: "var(--crimson)" }}
            >
              <AlertCircle size={14} className="shrink-0" />
              <span className="truncate">{probeError}</span>
            </span>
          ) : probed ? (
            <>
              <span className="tabular-nums font-medium">
                File size: {formatBytes(probed.fileSize)}
              </span>
              <span
                className="inline-flex items-center gap-1 font-medium"
                style={{
                  color: probed.supportsRange ? "var(--emerald)" : "var(--amber)",
                }}
              >
                <CheckCircle2 size={14} />
                {probed.supportsRange
                  ? "Resume capability: Yes (Range)"
                  : "Resume capability: No (Single stream)"}
              </span>
            </>
          ) : (
            <span className="text-[var(--text-muted)]">
              Paste a link and press Check to inspect file size and multi-segment support.
            </span>
          )}
        </div>
      </div>

      {/* Action Buttons */}
      <div
        className="flex items-center justify-between border-t pt-3"
        style={{ borderColor: "var(--border-subtle)" }}
      >
        <button
          type="button"
          disabled={submitting || !url.trim()}
          onClick={() => void handleSubmit(false)}
          className="inline-flex items-center gap-1.5 rounded-md border px-3.5 py-1.5 text-[12.5px] font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-strong)",
          }}
        >
          <Clock size={14} />
          Download later
        </button>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => void getCurrentWindow().close()}
            className="rounded-md border px-3.5 py-1.5 text-[12.5px] hover:bg-[var(--bg-hover)]"
            style={{ borderColor: "var(--border-strong)" }}
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={submitting || !url.trim()}
            onClick={() => void handleSubmit(true)}
            className="inline-flex items-center gap-1.5 rounded-md px-4 py-1.5 text-[12.5px] font-semibold text-white disabled:opacity-45"
            style={{ backgroundColor: "var(--accent)" }}
          >
            <Download size={14} />
            {submitting ? "Starting..." : "Start download"}
          </button>
        </div>
      </div>
    </div>
  );
}
