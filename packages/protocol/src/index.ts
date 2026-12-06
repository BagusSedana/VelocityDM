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

export interface TaskDto {
  id: string;
  url: string;
  refererUrl: string | null;
  filename: string;
  outputFolder: string;
  categoryId: string;
  packId: string;
  status: TaskStatus;
  totalSize: number | null;
  downloadedBytes: number;
  speedBps: number;
  etaSeconds: number | null;
  supportsRange: boolean;
  connections: number;
  headers: Record<string, string>;
  etag: string | null;
  lastModified: string | null;
  errorMessage: string | null;
  checksums: Partial<Record<ChecksumAlgorithm, string>>;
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
  connections?: number | null;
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
  | { type: "categoriesUpdated"; categories: CategoryDto[] };
