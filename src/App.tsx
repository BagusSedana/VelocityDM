import { MainWindow } from "@/windows/MainWindow";
import { FileInfoWindow } from "@/windows/FileInfoWindow";
import { ProgressWindow } from "@/windows/ProgressWindow";
import { DropBasketWindow } from "@/windows/DropBasketWindow";

export default function App() {
  const params = new URLSearchParams(window.location.search);
  const view = params.get("window");

  if (view === "file-info") {
    const initialUrl = params.get("url") ?? undefined;
    return <FileInfoWindow initialUrl={initialUrl} />;
  }

  if (view === "progress") {
    const taskId = params.get("taskId") ?? "";
    return <ProgressWindow taskId={taskId} />;
  }

  if (view === "drop-basket") {
    return <DropBasketWindow />;
  }

  return <MainWindow />;
}
