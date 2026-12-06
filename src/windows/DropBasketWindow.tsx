import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Download, X } from "lucide-react";
import { useEngineStore } from "@/stores/useEngineStore";
import { formatSpeed } from "@/utils/format";

export function DropBasketWindow() {
  const { tasks, init, openFileInfoWindow } = useEngineStore();
  const [dragOver, setDragOver] = useState(false);

  useEffect(() => {
    void init();
  }, [init]);

  const active = tasks.filter((t) => t.status === "running");
  const totalSpeed = active.reduce((acc, t) => acc + t.speedBps, 0);

  const handleDrop = (e: React.DragEvent) => {
    e.preventDefault();
    setDragOver(false);
    const dropped =
      e.dataTransfer.getData("text/uri-list") ||
      e.dataTransfer.getData("text/plain");
    const firstUrl = dropped
      .split(/\r?\n/)
      .map((s) => s.trim())
      .find((s) => s.startsWith("http://") || s.startsWith("https://"));
    if (firstUrl) {
      void openFileInfoWindow(firstUrl);
    }
  };

  return (
    <div
      data-tauri-drag-region
      onDragOver={(e) => {
        e.preventDefault();
        setDragOver(true);
      }}
      onDragLeave={() => setDragOver(false)}
      onDrop={handleDrop}
      className="flex h-screen flex-col justify-between rounded-lg border p-2.5 select-none"
      style={{
        backgroundColor: dragOver ? "var(--accent-soft)" : "var(--bg-surface)",
        borderColor: dragOver ? "var(--accent)" : "var(--border-strong)",
      }}
    >
      <div data-tauri-drag-region className="flex items-center justify-between">
        <span
          data-tauri-drag-region
          className="flex items-center gap-1.5 text-[11.5px] font-semibold"
        >
          <Download size={13} style={{ color: "var(--accent)" }} />
          Drop URL here
        </span>
        <button
          type="button"
          onClick={() => void getCurrentWindow().close()}
          className="rounded p-0.5 opacity-60 hover:opacity-100"
          title="Close basket"
        >
          <X size={12} />
        </button>
      </div>

      <div
        data-tauri-drag-region
        className="flex items-end justify-between tabular-nums"
      >
        <span className="text-[11px] text-[var(--text-secondary)]">
          {active.length} active
        </span>
        <span
          className="text-[13px] font-semibold"
          style={{ color: active.length > 0 ? "var(--accent)" : "var(--text-muted)" }}
        >
          {active.length > 0 ? formatSpeed(totalSpeed) : "Idle"}
        </span>
      </div>
    </div>
  );
}
