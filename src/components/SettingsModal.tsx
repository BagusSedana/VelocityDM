import { useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  X,
  FolderOpen,
  Copy,
  Check,
  Settings,
  Puzzle,
  Zap,
  ShieldCheck,
  Download,
  Loader2,
} from "lucide-react";
import type { AppSettingsDto, ConflictPolicy } from "@protocol/index";
import { useEngineStore } from "@/stores/useEngineStore";

export function SettingsModal({ onClose }: { onClose: () => void }) {
  const { settings, bridgeStatus, toolchain, saveSettings, installYtDlp } =
    useEngineStore();
  const [tab, setTab] = useState<"general" | "security" | "extension" | "packs">(
    "general",
  );
  const [draft, setDraft] = useState<AppSettingsDto | null>(
    settings ? { ...settings } : null,
  );
  const [copiedCode, setCopiedCode] = useState(false);
  const [installingYtdlp, setInstallingYtdlp] = useState(false);
  const [installMsg, setInstallMsg] = useState<string | null>(null);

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

  const handleInstallYtdlp = async () => {
    setInstallingYtdlp(true);
    setInstallMsg(null);
    try {
      const st = await installYtDlp();
      if (st.ytdlpPath && st.ffmpegPath) {
        setInstallMsg("Ready! Both yt-dlp and ffmpeg are installed cleanly.");
      } else if (st.ytdlpPath) {
        setInstallMsg(`Installed yt-dlp at ${st.ytdlpPath}`);
      } else {
        setInstallMsg("Media toolchain installation completed.");
      }
    } catch (err) {
      setInstallMsg(`Install failed: ${String(err)}`);
    } finally {
      setInstallingYtdlp(false);
    }
  };

  const handleSave = async () => {
    await saveSettings(draft);
    onClose();
  };

  const limitKb = Math.round(draft.speedLimitBps / 1024);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4">
      <div
        className="flex h-[540px] w-full max-w-2xl flex-col rounded-xl border shadow-2xl"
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
            label="General"
            onClick={() => setTab("general")}
          />
          <ModalTab
            active={tab === "security"}
            icon={<ShieldCheck size={13} />}
            label="Security shield"
            onClick={() => setTab("security")}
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
            label="Media & mirrors"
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
                        speedLimitBps:
                          Math.max(0, Number(e.target.value) || 0) * 1024,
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
                    <option value="overwriteToTrash">
                      Overwrite (move old to Trash)
                    </option>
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
                    <option value="light">Light minimal</option>
                  </select>
                </div>
              </div>

              <div className="space-y-2 pt-1">
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={draft.minimizeToTrayOnClose}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        minimizeToTrayOnClose: e.target.checked,
                      })
                    }
                  />
                  Minimize to system tray when closing main window
                </label>
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={draft.clipboardMonitorEnabled}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        clipboardMonitorEnabled: e.target.checked,
                      })
                    }
                  />
                  Watch clipboard for direct download links when app is focused
                </label>
              </div>
            </>
          )}

          {tab === "security" && (
            <div className="space-y-4">
              <div
                className="rounded-lg border p-3.5 space-y-2.5"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                }}
              >
                <div className="font-semibold">Fast 3-Layer Download Shield</div>
                <p className="text-[12px] text-[var(--text-secondary)]">
                  Designed for zero slowdown on video &amp; MP3 downloads: checks file magic-bytes for disguised executables in &lt;2 ms, queries threat hash databases without ever uploading your files, and only runs deep OS antivirus on executables/archives.
                </p>

                <label className="flex items-center gap-2 pt-1">
                  <input
                    type="checkbox"
                    checked={draft.securityScanEnabled}
                    onChange={(e) =>
                      setDraft({ ...draft, securityScanEnabled: e.target.checked })
                    }
                  />
                  Enable automatic Fast Security Shield on every completed download
                </label>

                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    disabled={!draft.securityScanEnabled}
                    checked={draft.securityHashLookupEnabled}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        securityHashLookupEnabled: e.target.checked,
                      })
                    }
                  />
                  Check SHA-256 hash against MalwareBazaar (zero file upload, ~150 ms)
                </label>

                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    disabled={!draft.securityScanEnabled}
                    checked={draft.securityDeepAvForExecutables}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        securityDeepAvForExecutables: e.target.checked,
                      })
                    }
                  />
                  Run Windows Defender / macOS Quarantine scan on executables, archives &amp; spoofed files
                </label>
              </div>

              <div>
                <label className="mb-1 block text-[var(--text-secondary)]">
                  VirusTotal v3 API key (optional — hash lookup only, never uploads files)
                </label>
                <input
                  type="password"
                  value={draft.virustotalApiKey}
                  onChange={(e) =>
                    setDraft({ ...draft, virustotalApiKey: e.target.value })
                  }
                  placeholder="Leave blank to use free MalwareBazaar + local heuristics"
                  className="w-full rounded-md border px-2.5 py-1.5 font-mono text-[12px]"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-strong)",
                  }}
                />
              </div>
            </div>
          )}

          {tab === "extension" && (
            <div className="space-y-4">
              <div
                className="flex items-center justify-between rounded-lg border p-3"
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
                      setDraft({
                        ...draft,
                        browserBridgeEnabled: e.target.checked,
                      })
                    }
                  />
                  Enabled
                </label>
              </div>

              <div
                className="rounded-lg border p-3 space-y-2"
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
                    {copiedCode ? (
                      <Check size={14} style={{ color: "var(--emerald)" }} />
                    ) : (
                      <Copy size={14} />
                    )}
                    {copiedCode ? "Copied" : "Copy code"}
                  </button>
                </div>
              </div>

              <div
                className="rounded-lg border p-3 text-[12px] text-[var(--text-secondary)] space-y-1"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                }}
              >
                <div className="font-semibold text-[var(--text-primary)]">
                  Install Chrome / Edge / Brave Extension (MV3)
                </div>
                <div>
                  1. Open <code>chrome://extensions</code> or{" "}
                  <code>edge://extensions</code>.
                </div>
                <div>
                  2. Enable <strong>Developer mode</strong> and click{" "}
                  <strong>Load unpacked</strong>.
                </div>
                <div>
                  3. Select <code>extension/dist</code> from the VelocityDM folder.
                </div>
              </div>
            </div>
          )}

          {tab === "packs" && (
            <div className="space-y-4">
              {/* 1-Click Media Toolchain */}
              <div
                className="rounded-lg border p-3.5 space-y-2.5"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                }}
              >
                <div className="flex items-center justify-between">
                  <div>
                    <div className="font-semibold">
                      YouTube / SoundCloud / Video Engine (yt-dlp &amp; ffmpeg)
                    </div>
                    <div className="text-[12px] text-[var(--text-secondary)]">
                      Required for YouTube, SoundCloud, TikTok, Vimeo, X, and MP3 conversion.
                    </div>
                  </div>
                  <button
                    type="button"
                    disabled={installingYtdlp}
                    onClick={() => void handleInstallYtdlp()}
                    className="inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-[12px] font-semibold text-white disabled:opacity-50"
                    style={{ backgroundColor: "var(--accent)" }}
                  >
                    {installingYtdlp ? (
                      <Loader2 size={13} className="animate-spin" />
                    ) : (
                      <Download size={13} />
                    )}
                    {toolchain.ytdlpPath && toolchain.ffmpegPath
                      ? "Update yt-dlp + ffmpeg"
                      : "Install yt-dlp + ffmpeg"}
                  </button>
                </div>

                <div className="grid grid-cols-2 gap-2 text-[11.5px]">
                  <div
                    className="rounded border px-2.5 py-1.5"
                    style={{
                      backgroundColor: "var(--bg-canvas)",
                      borderColor: "var(--border-subtle)",
                    }}
                  >
                    <div className="text-[var(--text-muted)]">yt-dlp status</div>
                    <div
                      className="truncate font-mono"
                      style={{
                        color: toolchain.ytdlpPath
                          ? "var(--emerald)"
                          : "var(--amber)",
                      }}
                      title={toolchain.ytdlpPath ?? "Not installed"}
                    >
                      {toolchain.ytdlpPath ?? "Not installed (click Install)"}
                    </div>
                  </div>
                  <div
                    className="rounded border px-2.5 py-1.5"
                    style={{
                      backgroundColor: "var(--bg-canvas)",
                      borderColor: "var(--border-subtle)",
                    }}
                  >
                    <div className="text-[var(--text-muted)]">ffmpeg status</div>
                    <div
                      className="truncate font-mono"
                      style={{
                        color: toolchain.ffmpegPath
                          ? "var(--emerald)"
                          : "var(--text-secondary)",
                      }}
                      title={
                        toolchain.ffmpegPath ??
                        "Required for YouTube HD MP4 merge & MP3 (auto-installed)"
                      }
                    >
                      {toolchain.ffmpegPath ?? "Auto-installed on 1st download"}
                    </div>
                  </div>
                </div>
                {installMsg && (
                  <div className="text-[11.5px] text-[var(--text-secondary)]">
                    {installMsg}
                  </div>
                )}
              </div>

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
                className="rounded-lg border p-3 space-y-2"
                style={{
                  backgroundColor: "var(--bg-surface)",
                  borderColor: "var(--border-subtle)",
                }}
              >
                <div className="font-semibold">Registered Protocol Packs</div>
                <PackRow
                  name="HttpPack (Priority 10)"
                  desc="Multi-segment direct HTTP/HTTPS (1–32 workers), zero-merge direct I/O, dynamic work-stealing."
                />
                <PackRow
                  name="HlsPack (Priority 20)"
                  desc="Native .m3u8 HLS parser with disk-streamed parallel segments and automatic FFmpeg MP4 remux."
                />
                <PackRow
                  name="GoogleDrivePack (Priority 25)"
                  desc="Auto-resolves Google Drive public share links & virus-scan interstitials into multi-segment transfers."
                />
                <PackRow
                  name="YtDlpPack (Priority 30)"
                  desc="YouTube, YouTube Music, SoundCloud, Bilibili, TikTok, Vimeo, Twitch & X video (MP4) or audio (MP3/M4A)."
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
