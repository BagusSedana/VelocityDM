import { useMemo, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { X, FolderOpen, ListPlus, Download, Clock } from "lucide-react";
import { expandBatchInput } from "@/utils/batch";
import { useEngineStore } from "@/stores/useEngineStore";

export function BatchModal({ onClose }: { onClose: () => void }) {
  const { categories, queues, settings, addBatchTasks } = useEngineStore();

  const [rawInput, setRawInput] = useState("");
  const [categoryId, setCategoryId] = useState("");
  const [queueId, setQueueId] = useState("main");
  const [outputFolder, setOutputFolder] = useState(settings?.defaultFolder ?? "");
  const [connections, setConnections] = useState(settings?.defaultConnections ?? 8);
  const [submitting, setSubmitting] = useState(false);

  const expandedUrls = useMemo(() => expandBatchInput(rawInput), [rawInput]);

  const handleBrowseFolder = async () => {
    const picked = await openDialog({
      directory: true,
      multiple: false,
      defaultPath: outputFolder || undefined,
    });
    if (typeof picked === "string" && picked.length > 0) {
      setOutputFolder(picked);
    }
  };

  const handleSubmit = async (startImmediately: boolean) => {
    if (expandedUrls.length === 0) return;
    setSubmitting(true);
    try {
      await addBatchTasks({
        urls: expandedUrls,
        outputFolder: outputFolder.trim() || null,
        categoryId: categoryId || null,
        queueId: queueId || null,
        connections,
        startImmediately,
      });
      onClose();
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4">
      <div
        className="flex max-h-[88vh] w-full max-w-2xl flex-col rounded-lg border shadow-2xl"
        style={{
          backgroundColor: "var(--bg-canvas)",
          borderColor: "var(--border-strong)",
        }}
      >
        <div
          className="flex items-center justify-between border-b px-4 py-3"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-subtle)",
          }}
        >
          <span className="flex items-center gap-2 font-semibold">
            <ListPlus size={16} style={{ color: "var(--accent)" }} />
            Batch download
          </span>
          <button
            type="button"
            onClick={onClose}
            className="rounded p-1 hover:bg-[var(--bg-hover)]"
          >
            <X size={15} />
          </button>
        </div>

        <div className="flex-1 space-y-3 overflow-y-auto p-4">
          <div>
            <label className="mb-1 block text-[12px] font-medium text-[var(--text-secondary)]">
              URLs or range patterns (supports [001-050] and [a-z], one per line)
            </label>
            <textarea
              rows={5}
              value={rawInput}
              onChange={(e) => setRawInput(e.target.value)}
              placeholder={"https://cdn.example.com/archive_[001-010].zip\nhttps://cdn.example.com/part_[a-d].rar"}
              className="w-full rounded-md border p-2.5 font-mono text-[12px] outline-none focus:border-[var(--accent)]"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            />
          </div>

          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="mb-1 block text-[12px] text-[var(--text-secondary)]">
                Category
              </label>
              <select
                value={categoryId}
                onChange={(e) => setCategoryId(e.target.value)}
                className="w-full rounded-md border px-2 py-1.5 text-[12.5px]"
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
              <label className="mb-1 block text-[12px] text-[var(--text-secondary)]">
                Assign queue
              </label>
              <select
                value={queueId}
                onChange={(e) => setQueueId(e.target.value)}
                className="w-full rounded-md border px-2 py-1.5 text-[12.5px]"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-strong)",
                }}
              >
                <option value="">No queue</option>
                {queues.map((q) => (
                  <option key={q.id} value={q.id}>
                    {q.name}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="mb-1 block text-[12px] text-[var(--text-secondary)]">
                Connections / file
              </label>
              <select
                value={connections}
                onChange={(e) => setConnections(Number(e.target.value))}
                className="w-full rounded-md border px-2 py-1.5 text-[12.5px] tabular-nums"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-strong)",
                }}
              >
                {[1, 2, 4, 8, 16].map((n) => (
                  <option key={n} value={n}>
                    {n}
                  </option>
                ))}
              </select>
            </div>
          </div>

          <div>
            <label className="mb-1 block text-[12px] text-[var(--text-secondary)]">
              Output folder (leave blank for automatic category folder)
            </label>
            <div className="flex gap-2">
              <input
                type="text"
                value={outputFolder}
                onChange={(e) => setOutputFolder(e.target.value)}
                className="flex-1 rounded-md border px-2.5 py-1.5 text-[12.5px]"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-strong)",
                }}
              />
              <button
                type="button"
                onClick={() => void handleBrowseFolder()}
                className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-[12px] hover:bg-[var(--bg-hover)]"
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

          <div
            className="rounded-md border p-2.5"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-subtle)",
            }}
          >
            <div className="mb-1.5 flex items-center justify-between text-[12px] text-[var(--text-secondary)]">
              <span>Preview expanded links</span>
              <span className="tabular-nums font-semibold">
                {expandedUrls.length} URL{expandedUrls.length === 1 ? "" : "s"}
              </span>
            </div>
            <div className="max-h-36 space-y-1 overflow-y-auto font-mono text-[11.5px] text-[var(--text-muted)]">
              {expandedUrls.length === 0 ? (
                <div>Paste valid http:// or https:// links above.</div>
              ) : (
                expandedUrls.slice(0, 50).map((u, i) => (
                  <div key={u} className="truncate">
                    {i + 1}. {u}
                  </div>
                ))
              )}
              {expandedUrls.length > 50 && (
                <div className="italic">...and {expandedUrls.length - 50} more</div>
              )}
            </div>
          </div>
        </div>

        <div
          className="flex items-center justify-between border-t px-4 py-3"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-subtle)",
          }}
        >
          <button
            type="button"
            disabled={submitting || expandedUrls.length === 0}
            onClick={() => void handleSubmit(false)}
            className="inline-flex items-center gap-1.5 rounded-md border px-3.5 py-1.5 text-[12.5px] font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
            style={{ borderColor: "var(--border-strong)" }}
          >
            <Clock size={14} />
            Add to queue ({expandedUrls.length})
          </button>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={onClose}
              className="rounded-md border px-3 py-1.5 text-[12.5px] hover:bg-[var(--bg-hover)]"
              style={{ borderColor: "var(--border-strong)" }}
            >
              Cancel
            </button>
            <button
              type="button"
              disabled={submitting || expandedUrls.length === 0}
              onClick={() => void handleSubmit(true)}
              className="inline-flex items-center gap-1.5 rounded-md px-4 py-1.5 text-[12.5px] font-semibold text-white disabled:opacity-45"
              style={{ backgroundColor: "var(--accent)" }}
            >
              <Download size={14} />
              Start all now
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
