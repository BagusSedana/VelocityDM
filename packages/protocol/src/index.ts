// Shared protocol & IPC contracts between Rust Engine, Desktop UI, and Browser Extension.
export const PROTOCOL_VERSION = 1 as const;

export type TaskStatus =
  | "waiting"
  | "queued"
  | "running"
  | "paused"
  | "completed"
  | "failed";

export type SegmentStatus =
  | "idle"
  | "connecting"
  | "receiving"
  | "finished"
  | "failed";

export type ConflictPolicy = "ask" | "autoRename" | "overwriteToTrash";

export type ChecksumAlgorithm = "sha256" | "md5";

export type PostQueueAction = "none" | "exitApp" | "sleep" | "hibernate" | "shutdown";

export type MediaFormat =
  | "auto"
  | "videoBest"
  | "video1080p"
  | "video720p"
  | "audioMp3"
  | "audioM4a";

export type SecurityStatus =
  | "pending"
  | "scanning"
  | "clean"
  | "warning"
  | "malicious"
  | "skipped";

export interface SecurityReportDto {
  status: SecurityStatus;
  sha256: string | null;
  magicType: string | null;
  spoofingDetected: boolean;
  suspiciousFilename: boolean;
  reputationChecked: boolean;
  reputationSource: string | null;
  reputationHits: number;
  avScanned: boolean;
  avEngine: string | null;
  summary: string;
  scanDurationMs: number;
}

export interface ToolchainStatusDto {
  ytdlpPath: string | null;
  ffmpegPath: string | null;
}

export interface SegmentDto {
  index: number;
  start: number;
  current: number;
  end: number;
  status: SegmentStatus;
  speedBps: number;
}

export interface RemoteFileDto {
  url: string;
  finalUrl: string;
  filename: string;
  fileSize: number | null;
  supportsRange: boolean;
  etag: string | null;
  lastModified: string | null;
  contentType: string | null;
}

export interface CategoryDto {
  id: string;
  name: string;
  extensions: string[];
  folderTemplate: string;
  isBuiltin: boolean;
}

export interface DownloadQueueDto {
  id: string;
  name: string;
  maxConcurrent: number;
  scheduleEnabled: boolean;
  startTimeHhmm: string | null;
  stopTimeHhmm: string | null;
  postAction: PostQueueAction;
  isRunning: boolean;
  isBuiltin: boolean;
}

export interface BridgeStatusDto {
  listeningPort: number | null;
  connectedClients: number;
}

export interface BatchFailureDto {
  url: string;
  error: string;
}

export interface BatchResultDto {
  created: TaskDto[];
  failed: BatchFailureDto[];
}

export interface TaskDto {
  id: string;
  url: string;
  refererUrl: string | null;
  filename: string;
  outputFolder: string;
  categoryId: string;
  queueId: string | null;
  packId: string;
  mediaFormat: MediaFormat;
  status: TaskStatus;
  totalSize: number | null;
  downloadedBytes: number;
  speedBps: number;
  speedLimitBps: number;
  etaSeconds: number | null;
  supportsRange: boolean;
  connections: number;
  headers: Record<string, string>;
  etag: string | null;
  lastModified: string | null;
  errorMessage: string | null;
  checksums: Partial<Record<ChecksumAlgorithm, string>>;
  securityReport: SecurityReportDto | null;
  description: string;
  createdAt: number;
  updatedAt: number;
  completedAt: number | null;
  segments: SegmentDto[];
}

export interface AddTaskOptionsDto {
  url: string;
  refererUrl?: string | null;
  filename?: string | null;
  outputFolder?: string | null;
  categoryId?: string | null;
  queueId?: string | null;
  mediaFormat?: MediaFormat | null;
  connections?: number | null;
  speedLimitBps?: number | null;
  headers?: Record<string, string>;
  description?: string;
  conflictPolicy?: ConflictPolicy | null;
  startImmediately?: boolean;
  probed?: RemoteFileDto | null;
}

export interface AppSettingsDto {
  defaultFolder: string;
  defaultConnections: number;
  maxConcurrentDownloads: number;
  conflictPolicy: ConflictPolicy;
  speedLimitBps: number;
  theme: "system" | "light" | "dark" | string;
  clipboardMonitorEnabled: boolean;
  minimizeToTrayOnClose: boolean;
  githubMirrorPrefix: string;
  browserBridgeEnabled: boolean;
  pairingCode: string;
  bridgeToken: string;
  securityScanEnabled: boolean;
  securityHashLookupEnabled: boolean;
  securityDeepAvForExecutables: boolean;
  virustotalApiKey: string;
}

export type EngineEventDto =
  | { type: "taskAdded"; task: TaskDto }
  | { type: "taskUpdated"; task: TaskDto }
  | {
      type: "taskProgress";
      taskId: string;
      status: TaskStatus;
      downloadedBytes: number;
      totalSize: number | null;
      speedBps: number;
      etaSeconds: number | null;
      segments: SegmentDto[];
    }
  | { type: "taskCompleted"; task: TaskDto }
  | { type: "taskFailed"; task: TaskDto; error: string }
  | { type: "taskRemoved"; taskId: string }
  | { type: "categoriesUpdated"; categories: CategoryDto[] }
  | { type: "queuesUpdated"; queues: DownloadQueueDto[] }
  | {
      type: "bridgeStatusChanged";
      listeningPort: number | null;
      connectedClients: number;
    }
  | {
      type: "postQueueActionTriggered";
      queueId: string;
      action: PostQueueAction;
    };

export interface InstagramGridSlideDto {
  index: number;
  mediaUrl: string;
  thumbnailUrl: string;
  thumbnailDataUrl: string | null;
  ext: string;
  isVideo: boolean;
  suggestedFilename: string;
}

export interface InstagramGridItemDto {
  id: string;
  shortcode: string;
  postUrl: string;
  downloadUrl: string;
  thumbnailUrl: string;
  thumbnailDataUrl: string | null;
  kind: "photo" | "video" | "carousel" | string;
  slideCount: number;
  caption: string;
  suggestedFilename: string;
  slides: InstagramGridSlideDto[];
}

export interface InstagramGridResponseDto {
  mode: "profile" | "carousel" | "post" | string;
  username: string;
  sourceUrl: string;
  totalItems: number;
  notice: string | null;
  items: InstagramGridItemDto[];
}
