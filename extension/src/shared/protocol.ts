export const CANDIDATE_PORTS = [17320, 17321, 17322, 17323, 17324] as const;
export const BRIDGE_PROTOCOL_VERSION = 1 as const;

export interface SniffedMedia {
  id: string;
  url: string;
  filename: string;
  contentType: string;
  size: number | null;
  kind: "video" | "audio" | "hls" | "dash";
  tabId: number;
  pageUrl: string;
  pageTitle: string;
  detectedAt: number;
}

export interface ExtensionSettings {
  enabled: boolean;
  showVideoOverlay: boolean;
  minFileSizeBytes: number;
  interceptExtensions: string[];
  excludedDomains: string[];
  authToken: string | null;
}

export const DEFAULT_EXTENSION_SETTINGS: ExtensionSettings = {
  enabled: true,
  showVideoOverlay: true,
  minFileSizeBytes: 512 * 1024, // 512 KiB
  interceptExtensions: [
    "zip", "rar", "7z", "tar", "gz", "xz", "zst", "001", "part",
    "exe", "msi", "iso", "dmg", "pkg", "apk", "deb", "rpm", "bin",
    "mp4", "mkv", "webm", "avi", "mov", "flv", "ts", "m3u8",
    "mp3", "m4a", "flac", "wav", "aac", "ogg", "opus",
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx",
  ],
  excludedDomains: [],
  authToken: null,
};

export interface DesktopTaskSummary {
  id: string;
  filename: string;
  status: string;
  totalSize: number | null;
  downloadedBytes: number;
  speedBps: number;
}

export type BridgeClientMessage =
  | {
      type: "hello";
      protocolVersion: number;
      extensionVersion: string;
      token: string | null;
    }
  | { type: "pairRequest"; code: string }
  | {
      type: "createTask";
      url: string;
      filename?: string;
      refererUrl?: string;
      headers: Record<string, string>;
      fileSize?: number;
      source: "download" | "media" | "contextMenu";
    }
  | {
      type: "relinkCapture";
      taskId?: string;
      url: string;
      refererUrl?: string;
      headers: Record<string, string>;
    }
  | {
      type: "taskAction";
      taskId: string;
      action: "pause" | "resume" | "remove" | "openFile" | "openFolder";
    }
  | { type: "subscribeTasks" };

export type BridgeServerMessage =
  | {
      type: "helloAck";
      protocolVersion: number;
      appVersion: string;
      authenticated: boolean;
      relinkTaskId: string | null;
    }
  | { type: "pairResult"; ok: boolean; token?: string; error?: string }
  | { type: "createTaskResult"; ok: boolean; taskId?: string; error?: string }
  | { type: "taskSnapshot"; tasks: DesktopTaskSummary[] }
  | { type: "relinkMode"; taskId: string | null; refererUrl: string | null }
  | { type: "error"; code: string; message: string };
