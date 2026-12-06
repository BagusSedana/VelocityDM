import { useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { X, FolderOpen, Copy, Check, Settings, Puzzle, Zap } from "lucide-react";
import type { AppSettingsDto, ConflictPolicy } from "@protocol/index";
import { useEngineStore } from "@/stores/useEngineStore";

export function SettingsModal({ onClose }: { onClose: () => void }) {
  const { settings, bridgeStatus, saveSettings } = useEngineStore();
  const [tab, setTab] = useState<"general" | "extension" | "packs">("general");
  const [draft, setDraft] = useState<AppSettingsDto | null>(
    settings ? { ...settings } : null,
  );
  const [copiedCode, setCopiedCode] = useState(false);

  if (!draft) return null;

  const handleBrowseDefault = async () => {
    const picked = await openDialog({
      directory: true,
      multiple: false,
      defaultPath: draft.defaultFolder || undefined,
    });
    if (typeof picked === "string" && picked.length > 0) {
      setDraft({ ...draft, defaultFolder: picked });
    }
  };

  const handleCopyCode = () => {
    void navigator.clipboard.writeText(draft.pairingCode);
    setCopiedCode(true);
    setTimeout(() => setCopiedCode(false), 1600);
  };

  const handleSave = async () => {
    await saveSettings(draft);
    onClose();
  };

  const limitKb = Math.round(draft.speedLimitBps / 1024);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4">
      <div
        className="flex h-[510px] w-full max-w-2xl flex-col rounded-lg border shadow-2xl"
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
            <Settings size={16} style={{ color: "var(--accent)" }} />
            Options
          </span>
          <button
            type="button"
            onClick={onClose}
            className="rounded p-1 hover:bg-[var(--bg-hover)]"
          >
            <X size={15} />
          </button>
        </div>

        <div
          className="flex gap-1 border-b px-4 pt-2"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-subtle)",
          }}
        >
          <ModalTab
            active={tab === "general"}
            icon={<Settings size={13} />}
            label="Downloads & general"
            onClick={() => setTab("general")}
          />
          <ModalTab
            active={tab === "extension"}
            icon={<Puzzle size={13} />}
            label="Browser extension"
            onClick={() => setTab("extension")}
          />
          <ModalTab
            active={tab === "packs"}
            icon={<Zap size={13} />}
            label="Mirrors & packs"
            onClick={() => setTab("packs")}
          />
        </div>

        <div className="flex-1 space-y-4 overflow-y-auto p-4 text-[12.5px]">
          {tab === "general" && (
            <>
              <div>
                <label className="mb-1 block text-[var(--text-secondary)]">
                  Default save folder
                </label>
                <div className="flex gap-2">
                  <input
                    type="text"
                    value={draft.defaultFolder}
                    onChange={(e) =>
                      setDraft({ ...draft, defaultFolder: e.target.value })
                    }
                    className="flex-1 rounded-md border px-2.5 py-1.5"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-strong)",
                    }}
                  />
                  <button
                    type="button"
                    onClick={() => void handleBrowseDefault()}
                    className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 hover:bg-[var(--bg-hover)]"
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

              <div className="grid grid-cols-3 gap-3">
                <div>
                  <label className="mb-1 block text-[var(--text-secondary)]">
                    Default connections
                  </label>
                  <select
                    value={draft.defaultConnections}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        defaultConnections: Number(e.target.value),
                      })
                    }
                    className="w-full rounded-md border px-2.5 py-1.5 tabular-nums"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-strong)",
                    }}
                  >
                    {[1, 2, 4, 8, 16, 32].map((n) => (
                      <option key={n} value={n}>
                        {n} segments
                      </option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="mb-1 block text-[var(--text-secondary)]">
                    Max concurrent
                  </label>
                  <input
                    type="number"
                    min={1}
                    max={10}
                    value={draft.maxConcurrentDownloads}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        maxConcurrentDownloads: Math.max(
                          1,
                          Math.min(10, Number(e.target.value) || 1),
                        ),
                      })
                    }
                    className="w-full rounded-md border px-2.5 py-1.5 tabular-nums"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-strong)",
                    }}
                  />
                </div>
                <div>
                  <label className="mb-1 block text-[var(--text-secondary)]">
                    Global speed limit (KB/s)
                  </label>
                  <input
                    type="number"
                    min={0}
                    value={limitKb}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        speedLimitBps: Math.max(0, Number(e.target.value) || 0) * 1024,
                      })
                    }
                    placeholder="0 = Unlimited"
                    className="w-full rounded-md border px-2.5 py-1.5 tabular-nums"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-strong)",
                    }}
                  />
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="mb-1 block text-[var(--text-secondary)]">
                    File name conflict policy
                  </label>
                  <select
                    value={draft.conflictPolicy}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        conflictPolicy: e.target.value as ConflictPolicy,
                      })
                    }
                    className="w-full rounded-md border px-2.5 py-1.5"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-strong)",
                    }}
                  >
                    <option value="autoRename">Keep both (auto-number)</option>
                    <option value="overwriteToTrash">Overwrite (move old to Recycle Bin)</option>
                    <option value="ask">Reject / ask</option>
                  </select>
                </div>
                <div>
                  <label className="mb-1 block text-[var(--text-secondary)]">
                    Theme
                  </label>
                  <select
                    value={draft.theme}
                    onChange={(e) => setDraft({ ...draft, theme: e.target.value })}
                    className="w-full rounded-md border px-2.5 py-1.5"
                    style={{
                      backgroundColor: "var(--bg-surface)",
                      borderColor: "var(--border-strong)",
                    }}
                  >
                    <option value="dark">Dark workstation</option>
                    <option value="light">Light Windows 11</option>
                  </select>
                </div>
              </div>

              <div className="space-y-2 pt-1">
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={draft.minimizeToTrayOnClose}
                    onChange={(e) =>
                      setDraft({ ...draft, minimizeToTrayOnClose: e.target.checked })
                    }
                  />
                  Minimize to system tray when closing main window
                </label>
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={draft.clipboardMonitorEnabled}
                    onChange={(e) =>
                      setDraft({ ...draft, clipboardMonitorEnabled: e.target.checked })
                    }
                  />
                  Watch clipboard for direct download links while app is open
                </label>
              </div>
            </>
          )}

          {tab === "extension" && (
            <div className="space-y-4">
              <div
                className="flex items-center justify-between rounded-md border p-3"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                }}
              >
                <div>
                  <div className="font-semibold">Local WebSocket Bridge</div>
                  <div className="text-[12px] text-[var(--text-secondary)]">
                    {bridgeStatus.listeningPort
                      ? `Listening on 127.0.0.1:${bridgeStatus.listeningPort} · ${bridgeStatus.connectedClients} browser client(s) connected`
                      : "Bridge not listening"}
                  </div>
                </div>
                <label className="flex items-center gap-2 text-[12px]">
                  <input
                    type="checkbox"
                    checked={draft.browserBridgeEnabled}
                    onChange={(e) =>
                      setDraft({ ...draft, browserBridgeEnabled: e.target.checked })
                    }
                  />
                  Enabled
                </label>
              </div>

              <div
                className="rounded-md border p-3 space-y-2"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                }}
              >
                <div className="font-semibold">Browser Pairing Code</div>
                <p className="text-[12px] text-[var(--text-secondary)]">
                  Enter this code once inside the VelocityDM browser extension popup to authorize download interception and video sniffing.
                </p>
                <div className="flex items-center gap-2">
                  <code
                    className="rounded border px-3 py-1.5 font-mono text-[15px] font-bold tracking-wider select-text"
                    style={{
                      backgroundColor: "var(--bg-canvas)",
                      borderColor: "var(--border-strong)",
                      color: "var(--accent)",
                    }}
                  >
                    {draft.pairingCode}
                  </code>
                  <button
                    type="button"
                    onClick={handleCopyCode}
                    className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-[12px] hover:bg-[var(--bg-hover)]"
                    style={{ borderColor: "var(--border-strong)" }}
                  >
                    {copiedCode ? <Check size={14} style={{ color: "var(--emerald)" }} /> : <Copy size={14} />}
                    {copiedCode ? "Copied" : "Copy code"}
                  </button>
                </div>
              </div>

              <div
                className="rounded-md border p-3 text-[12px] text-[var(--text-secondary)] space-y-1"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                }}
              >
                <div className="font-semibold text-[var(--text-primary)]">
                  Install Chrome / Edge / Brave Extension (MV3)
                </div>
                <div>1. Open <code>chrome://extensions</code> or <code>edge://extensions</code>.</div>
                <div>2. Enable <strong>Developer mode</strong> and click <strong>Load unpacked</strong>.</div>
                <div>3. Select the built folder <code>extension\dist</code> inside your VelocityDM project directory.</div>
              </div>
            </div>
          )}

          {tab === "packs" && (
            <div className="space-y-4">
              <div>
                <label className="mb-1 block text-[var(--text-secondary)]">
                  GitHub / HuggingFace mirror prefix (optional)
                </label>
                <input
                  type="url"
                  value={draft.githubMirrorPrefix}
                  onChange={(e) =>
                    setDraft({ ...draft, githubMirrorPrefix: e.target.value })
                  }
                  placeholder="Leave blank to disable (e.g. https://gh-proxy.com/)"
                  className="w-full rounded-md border px-2.5 py-1.5 font-mono text-[12px]"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-strong)",
                  }}
                />
              </div>

              <div
                className="rounded-md border p-3 space-y-2"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                }}
              >
                <div className="font-semibold">Registered Protocol Feature Packs</div>
                <PackRow
                  name="HttpPack (Priority 10)"
                  desc="Direct HTTP/HTTPS multi-segment (1–32 workers), NTFS sparse zero-merge, dynamic work-stealing."
                />
                <PackRow
                  name="HlsPack (Priority 20)"
                  desc="Native .m3u8 HLS master/media playlist parser with parallel segment fetcher & automatic FFmpeg MP4 remux when installed."
                />
                <PackRow
                  name="YtDlpPack (Priority 30)"
                  desc="YouTube, Bilibili, Vimeo, TikTok & Twitch extractor via yt-dlp binary on PATH or VelocityDM's bin folder."
                />
              </div>
            </div>
          )}
        </div>

        <div
          className="flex justify-end gap-2 border-t px-4 py-3"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-subtle)",
          }}
        >
          <button
            type="button"
            onClick={onClose}
            className="rounded-md border px-3.5 py-1.5 text-[12.5px] hover:bg-[var(--bg-hover)]"
            style={{ borderColor: "var(--border-strong)" }}
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={() => void handleSave()}
            className="rounded-md px-4 py-1.5 text-[12.5px] font-semibold text-white"
            style={{ backgroundColor: "var(--accent)" }}
          >
            Save changes
          </button>
        </div>
      </div>
    </div>
  );
}

function ModalTab({
  active,
  icon,
  label,
  onClick,
}: {
  active: boolean;
  icon: React.ReactNode;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="inline-flex items-center gap-1.5 border-b-2 px-3 py-1.5 text-[12.5px] font-medium"
      style={{
        borderColor: active ? "var(--accent)" : "transparent",
        color: active ? "var(--text-primary)" : "var(--text-secondary)",
      }}
    >
      {icon}
      <span>{label}</span>
    </button>
  );
}

function PackRow({ name, desc }: { name: string; desc: string }) {
  return (
    <div
      className="rounded border px-2.5 py-2"
      style={{
        backgroundColor: "var(--bg-canvas)",
        borderColor: "var(--border-subtle)",
      }}
    >
      <div className="font-medium text-[var(--text-primary)]">{name}</div>
      <div className="text-[11.5px] text-[var(--text-secondary)]">{desc}</div>
    </div>
  );
}
