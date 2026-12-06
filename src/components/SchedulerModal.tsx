import { useEffect, useState } from "react";
import { X, Plus, Play, Square, Trash2, CalendarClock } from "lucide-react";
import type { DownloadQueueDto, PostQueueAction } from "@protocol/index";
import { useEngineStore } from "@/stores/useEngineStore";

export function SchedulerModal({ onClose }: { onClose: () => void }) {
  const {
    queues,
    tasks,
    upsertQueue,
    deleteQueue,
    startQueue,
    stopQueue,
  } = useEngineStore();

  const [selectedId, setSelectedId] = useState<string>(queues[0]?.id ?? "main");
  const activeQueue = queues.find((q) => q.id === selectedId) ?? queues[0] ?? null;

  const [draft, setDraft] = useState<DownloadQueueDto | null>(activeQueue);
  const [newName, setNewName] = useState("");

  useEffect(() => {
    if (!activeQueue) {
      setDraft(null);
      return;
    }
    setDraft((prev) =>
      prev && prev.id === activeQueue.id
        ? { ...prev, isRunning: activeQueue.isRunning }
        : { ...activeQueue },
    );
  }, [activeQueue]);

  const handleCreateQueue = async () => {
    const clean = newName.trim();
    if (!clean) return;
    const id = `q_${Date.now().toString(36)}`;
    const q: DownloadQueueDto = {
      id,
      name: clean,
      maxConcurrent: 2,
      scheduleEnabled: false,
      startTimeHhmm: "02:00",
      stopTimeHhmm: "06:00",
      postAction: "none",
      isRunning: false,
      isBuiltin: false,
    };
    await upsertQueue(q);
    setSelectedId(id);
    setNewName("");
  };

  const handleSave = async () => {
    if (!draft) return;
    await upsertQueue(draft);
  };

  const queueTasks = tasks.filter((t) => t.queueId === draft?.id);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4">
      <div
        className="flex h-[520px] w-full max-w-3xl flex-col rounded-lg border shadow-2xl"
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
            <CalendarClock size={16} style={{ color: "var(--accent)" }} />
            Scheduler & queues
          </span>
          <button
            type="button"
            onClick={onClose}
            className="rounded p-1 hover:bg-[var(--bg-hover)]"
          >
            <X size={15} />
          </button>
        </div>

        <div className="flex min-h-0 flex-1">
          {/* Left Queue List */}
          <div
            className="flex w-56 shrink-0 flex-col border-r p-3"
            style={{
              backgroundColor: "var(--bg-surface)",
              borderColor: "var(--border-subtle)",
            }}
          >
            <div className="flex-1 space-y-1 overflow-y-auto">
              {queues.map((q) => (
                <button
                  key={q.id}
                  type="button"
                  onClick={() => setSelectedId(q.id)}
                  className="flex w-full items-center justify-between rounded-md px-2.5 py-2 text-left text-[12.5px]"
                  style={{
                    backgroundColor:
                      q.id === draft?.id ? "var(--bg-selected)" : "transparent",
                  }}
                >
                  <span className="flex items-center gap-2 truncate">
                    <span
                      className="h-2 w-2 rounded-full"
                      style={{
                        backgroundColor: q.isRunning
                          ? "var(--emerald)"
                          : "var(--text-muted)",
                      }}
                    />
                    <span className="truncate font-medium">{q.name}</span>
                  </span>
                  <span className="tabular-nums text-[11px] text-[var(--text-muted)]">
                    {tasks.filter((t) => t.queueId === q.id).length}
                  </span>
                </button>
              ))}
            </div>

            <div className="mt-3 flex gap-1.5 border-t pt-3" style={{ borderColor: "var(--border-subtle)" }}>
              <input
                type="text"
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                placeholder="New queue..."
                className="min-w-0 flex-1 rounded border px-2 py-1 text-[12px]"
                style={{
                  backgroundColor: "var(--bg-canvas)",
                  borderColor: "var(--border-strong)",
                }}
              />
              <button
                type="button"
                onClick={() => void handleCreateQueue()}
                className="rounded px-2 py-1 text-white"
                style={{ backgroundColor: "var(--accent)" }}
                title="Create queue"
              >
                <Plus size={14} />
              </button>
            </div>
          </div>

          {/* Right Queue Config */}
          {draft && (
            <div className="flex flex-1 flex-col justify-between overflow-y-auto p-4">
              <div className="space-y-4">
                <div className="flex items-center justify-between">
                  <div>
                    <h3 className="text-[14px] font-semibold">{draft.name}</h3>
                    <p className="text-[12px] text-[var(--text-secondary)]">
                      {draft.isRunning ? "Queue is running" : "Queue is idle"} ·{" "}
                      {queueTasks.length} assigned task(s)
                    </p>
                  </div>
                  <div className="flex gap-2">
                    {draft.isRunning ? (
                      <button
                        type="button"
                        onClick={() => void stopQueue(draft.id)}
                        className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-[12px] font-medium"
                        style={{ borderColor: "var(--amber)", color: "var(--amber)" }}
                      >
                        <Square size={13} />
                        Stop queue
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() =>
                          void (async () => {
                            await upsertQueue(draft);
                            await startQueue(draft.id);
                          })()
                        }
                        className="inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-[12px] font-semibold text-white"
                        style={{ backgroundColor: "var(--emerald)" }}
                      >
                        <Play size={13} />
                        Start now
                      </button>
                    )}
                    {!draft.isBuiltin && (
                      <button
                        type="button"
                        onClick={() => void deleteQueue(draft.id)}
                        className="rounded-md border px-2 py-1.5 hover:bg-[var(--bg-hover)]"
                        style={{ borderColor: "var(--crimson)", color: "var(--crimson)" }}
                        title="Delete queue"
                      >
                        <Trash2 size={14} />
                      </button>
                    )}
                  </div>
                </div>

                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label className="mb-1 block text-[12px] text-[var(--text-secondary)]">
                      Max concurrent downloads
                    </label>
                    <input
                      type="number"
                      min={1}
                      max={10}
                      value={draft.maxConcurrent}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          maxConcurrent: Math.max(1, Math.min(10, Number(e.target.value) || 1)),
                        })
                      }
                      className="w-full rounded-md border px-2.5 py-1.5 text-[12.5px] tabular-nums"
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderColor: "var(--border-strong)",
                      }}
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-[12px] text-[var(--text-secondary)]">
                      Action when queue finishes
                    </label>
                    <select
                      value={draft.postAction}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          postAction: e.target.value as PostQueueAction,
                        })
                      }
                      className="w-full rounded-md border px-2.5 py-1.5 text-[12.5px]"
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderColor: "var(--border-strong)",
                      }}
                    >
                      <option value="none">Do nothing</option>
                      <option value="exitApp">Exit VelocityDM</option>
                      <option value="sleep">Sleep PC</option>
                      <option value="hibernate">Hibernate PC</option>
                      <option value="shutdown">Shut down PC (30s grace)</option>
                    </select>
                  </div>
                </div>

                <div
                  className="rounded-md border p-3 space-y-3"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-subtle)",
                  }}
                >
                  <label className="flex items-center gap-2 text-[12.5px] font-medium">
                    <input
                      type="checkbox"
                      checked={draft.scheduleEnabled}
                      onChange={(e) => {
                        const enabled = e.target.checked;
                        setDraft({
                          ...draft,
                          scheduleEnabled: enabled,
                          startTimeHhmm: enabled
                            ? (draft.startTimeHhmm ?? "02:00")
                            : draft.startTimeHhmm,
                          stopTimeHhmm: enabled
                            ? (draft.stopTimeHhmm ?? "06:00")
                            : draft.stopTimeHhmm,
                        });
                      }}
                    />
                    Enable daily schedule (local clock HH:MM)
                  </label>
                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <label className="mb-1 block text-[12px] text-[var(--text-secondary)]">
                        Start time
                      </label>
                      <input
                        type="time"
                        disabled={!draft.scheduleEnabled}
                        value={draft.startTimeHhmm ?? "02:00"}
                        onChange={(e) =>
                          setDraft({ ...draft, startTimeHhmm: e.target.value || null })
                        }
                        className="w-full rounded border px-2.5 py-1.5 text-[12.5px] disabled:opacity-45"
                        style={{
                          backgroundColor: "var(--bg-canvas)",
                          borderColor: "var(--border-strong)",
                        }}
                      />
                    </div>
                    <div>
                      <label className="mb-1 block text-[12px] text-[var(--text-secondary)]">
                        Stop time
                      </label>
                      <input
                        type="time"
                        disabled={!draft.scheduleEnabled}
                        value={draft.stopTimeHhmm ?? "06:00"}
                        onChange={(e) =>
                          setDraft({ ...draft, stopTimeHhmm: e.target.value || null })
                        }
                        className="w-full rounded border px-2.5 py-1.5 text-[12.5px] disabled:opacity-45"
                        style={{
                          backgroundColor: "var(--bg-canvas)",
                          borderColor: "var(--border-strong)",
                        }}
                      />
                    </div>
                  </div>
                </div>

                <div
                  className="rounded-md border p-2.5"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-subtle)",
                  }}
                >
                  <div className="mb-1.5 text-[12px] font-medium text-[var(--text-secondary)]">
                    Files in this queue
                  </div>
                  <div className="max-h-28 space-y-1 overflow-y-auto text-[12px]">
                    {queueTasks.length === 0 ? (
                      <div className="text-[var(--text-muted)]">
                        Assign downloads to "{draft.name}" from Download File Info, Batch, or right-click menu.
                      </div>
                    ) : (
                      queueTasks.map((t) => (
                        <div key={t.id} className="flex justify-between gap-2">
                          <span className="truncate">{t.filename}</span>
                          <span className="capitalize text-[var(--text-muted)]">{t.status}</span>
                        </div>
                      ))
                    )}
                  </div>
                </div>
              </div>

              <div className="flex justify-end gap-2 border-t pt-3" style={{ borderColor: "var(--border-subtle)" }}>
                <button
                  type="button"
                  onClick={onClose}
                  className="rounded-md border px-3 py-1.5 text-[12.5px] hover:bg-[var(--bg-hover)]"
                  style={{ borderColor: "var(--border-strong)" }}
                >
                  Close
                </button>
                <button
                  type="button"
                  onClick={() => void handleSave()}
                  className="rounded-md px-4 py-1.5 text-[12.5px] font-semibold text-white"
                  style={{ backgroundColor: "var(--accent)" }}
                >
                  Save schedule
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
