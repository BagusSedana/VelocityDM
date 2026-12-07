import React from "react";
import type { MediaFormat } from "@protocol/index";
import { MainWindow } from "@/windows/MainWindow";
import { FileInfoWindow } from "@/windows/FileInfoWindow";
import { ProgressWindow } from "@/windows/ProgressWindow";
import { DropBasketWindow } from "@/windows/DropBasketWindow";

class WindowErrorBoundary extends React.Component<
  { children: React.ReactNode },
  { error: Error | null }
> {
  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { error: null };
  }

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  render() {
    if (this.state.error) {
      return (
        <div
          className="flex h-screen flex-col items-center justify-center gap-2 p-6 text-center"
          style={{ backgroundColor: "var(--bg-canvas)", color: "var(--text-primary)" }}
        >
          <div className="text-[14px] font-semibold" style={{ color: "var(--crimson)" }}>
            Window failed to render
          </div>
          <pre className="max-w-full overflow-auto rounded border p-2 text-left font-mono text-[11.5px] opacity-80">
            {this.state.error.message}
          </pre>
        </div>
      );
    }
    return this.props.children;
  }
}

export default function App() {
  const params = new URLSearchParams(window.location.search);
  const view = params.get("window");

  let content: React.ReactNode = <MainWindow />;
  if (view === "file-info") {
    const initialUrl = params.get("url") ?? undefined;
    const rawFmt = params.get("format") as MediaFormat | null;
    const validFormats: MediaFormat[] = [
      "auto",
      "videoBest",
      "video1080p",
      "video720p",
      "audioMp3",
      "audioM4a",
    ];
    const initialFormat =
      rawFmt && validFormats.includes(rawFmt) ? rawFmt : undefined;
    content = (
      <FileInfoWindow initialUrl={initialUrl} initialFormat={initialFormat} />
    );
  } else if (view === "progress") {
    const taskId = params.get("taskId") ?? "";
    content = <ProgressWindow taskId={taskId} />;
  } else if (view === "drop-basket") {
    content = <DropBasketWindow />;
  }

  return <WindowErrorBoundary>{content}</WindowErrorBoundary>;
}
