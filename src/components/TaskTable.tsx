import { useMemo, useState, useEffect } from "react";
import {
  useReactTable,
  getCoreRowModel,
  getSortedRowModel,
  flexRender,
  createColumnHelper,
  type SortingState,
} from "@tanstack/react-table";
import {
  FileArchive,
  FileAudio,
  FileCode2,
  FileText,
  FileVideo,
  File,
  Play,
  Pause,
  FolderOpen,
  ExternalLink,
  Trash2,
  Activity,
  ShieldCheck,
  Copy,
  ArrowUpDown,
  Loader2,
} from "lucide-react";
import type { CategoryDto, DownloadQueueDto, TaskDto, TaskStatus } from "@protocol/index";
import { SecurityBadge } from "@/components/SecurityBadge";
import {
  formatBytes,
  formatEta,
  formatPercent,
  formatSpeed,
  formatTimestamp,
} from "@/utils/format";

interface TaskTableProps {
  tasks: TaskDto[];
  categories: CategoryDto[];
  queues: DownloadQueueDto[];
  selectedTaskIds: string[];
  onSelectChange: (ids: string[]) => void;
  onStart: (id: string) => void;
  onPause: (id: string) => void;
  onRemove: (id: string, deleteFiles: boolean) => void;
  onAssignQueue: (id: string, queueId: string | null) => void;
  onOpenFile: (id: string) => void;
  onRevealFolder: (id: string) => void;
  onOpenProgress: (id: string) => void;
  onVerifySha256: (id: string) => void;
  onRescanSecurity: (id: string) => void;
  onCopyUrl: (url: string) => void;
}

const columnHelper = createColumnHelper<TaskDto>();

function categoryIcon(categoryId: string) {
  const props = { size: 15, className: "shrink-0 opacity-75" };
  switch (categoryId) {
    case "compressed":
      return <FileArchive {...props} />;
    case "documents":
      return <FileText {...props} />;
    case "music":
      return <FileAudio {...props} />;
    case "programs":
      return <FileCode2 {...props} />;
    case "video":
      return <FileVideo {...props} />;
    default:
      return <File {...props} />;
  }
}

function packTag(packId: string): string | null {
  switch (packId) {
    case "gdrive":
      return "Drive";
    case "ytdlp":
      return "Media";
    case "hls":
      return "HLS";
    default:
      return null;
  }
}

function statusMeta(status: TaskStatus): { label: string; color: string } {
  switch (status) {
    case "running":
      return { label: "Downloading", color: "var(--accent)" };
    case "completed":
      return { label: "Complete", color: "var(--emerald)" };
    case "paused":
      return { label: "Paused", color: "var(--amber)" };
    case "waiting":
      return { label: "Waiting", color: "var(--text-secondary)" };
    case "queued":
      return { label: "Queued", color: "var(--text-secondary)" };
    case "failed":
      return { label: "Error", color: "var(--crimson)" };
  }
}

export function TaskTable({
  tasks,
  categories,
  queues,
  selectedTaskIds,
  onSelectChange,
  onStart,
  onPause,
  onRemove,
  onAssignQueue,
  onOpenFile,
  onRevealFolder,
  onOpenProgress,
  onVerifySha256,
  onRescanSecurity,
  onCopyUrl,
}: TaskTableProps) {
  const [sorting, setSorting] = useState<SortingState>([
    { id: "createdAt", desc: true },
  ]);
  const [contextMenu, setContextMenu] = useState<{
    x: number;
    y: number;
    task: TaskDto;
  } | null>(null);

  useEffect(() => {
    const close = () => setContextMenu(null);
    window.addEventListener("click", close);
    window.addEventListener("blur", close);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("blur", close);
    };
  }, []);

  const categoryMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const c of categories) map.set(c.id, c.name);
    return map;
  }, [categories]);

  const columns = useMemo(
    () => [
      columnHelper.accessor("filename", {
        header: "File name",
        cell: (info) => {
          const task = info.row.original;
          const tag = packTag(task.packId);
          return (
            <div className="flex items-center gap-2 overflow-hidden">
              {categoryIcon(task.categoryId)}
              <span className="truncate font-medium" title={task.filename}>
                {task.filename}
              </span>
              {tag && (
                <span
                  className="shrink-0 rounded px-1.5 py-0.2 text-[10.5px] font-medium"
                  style={{
                    backgroundColor: "var(--bg-subtle)",
                    color: "var(--text-secondary)",
                  }}
                >
                  {tag}
                </span>
              )}
            </div>
          );
        },
      }),
      columnHelper.accessor("totalSize", {
        header: "Size",
        cell: (info) => (
          <span className="tabular-nums text-[var(--text-secondary)]">
            {formatBytes(info.getValue())}
          </span>
        ),
      }),
      columnHelper.accessor("status", {
        header: "Progress",
        cell: (info) => {
          const t = info.row.original;
          const meta = statusMeta(t.status);
          const isPreparing = t.status === "running" && t.downloadedBytes === 0;
          const isIndeterminate =
            t.status === "running" && (!t.totalSize || t.totalSize <= 0);
          const isWaiting = t.status === "waiting";
          const pct =
            t.totalSize && t.totalSize > 0
              ? Math.min(100, (t.downloadedBytes / t.totalSize) * 100)
              : t.status === "completed"
                ? 100
                : 0;
          return (
            <div className="flex items-center gap-2">
              <div
                className="relative h-1.5 w-16 shrink-0 overflow-hidden rounded-full"
                style={{ backgroundColor: "var(--track-bg)" }}
              >
                {isIndeterminate || isWaiting ? (
                  <div className="vdm-indeterminate-bar h-full rounded-full" />
                ) : (
                  <div
                    className="h-full rounded-full transition-[width] duration-150"
                    style={{
                      width: `${pct}%`,
                      backgroundColor: meta.color,
                    }}
                  />
                )}
              </div>
              {isPreparing ? (
                <span
                  className="inline-flex items-center gap-1.5 text-[12px] font-medium"
                  style={{ color: meta.color }}
                >
                  <Loader2 size={12} className="shrink-0 animate-spin" />
                  {t.packId === "ytdlp" ? "Extracting..." : "Connecting..."}
                </span>
              ) : isIndeterminate ? (
                <span
                  className="inline-flex items-center gap-1.5 tabular-nums text-[12px] font-medium"
                  style={{ color: meta.color }}
                >
                  <Loader2 size={12} className="shrink-0 animate-spin" />
                  {formatBytes(t.downloadedBytes)}
                </span>
              ) : isWaiting ? (
                <span
                  className="inline-flex items-center gap-1.5 text-[12px] font-medium"
                  style={{ color: meta.color }}
                >
                  <Loader2 size={12} className="shrink-0 animate-spin" />
                  Starting...
                </span>
              ) : (
                <span
                  className="tabular-nums text-[12px] font-medium"
                  style={{ color: meta.color }}
                >
                  {t.status === "running"
                    ? formatPercent(t.downloadedBytes, t.totalSize)
                    : t.status === "paused" && t.downloadedBytes > 0
                      ? `Paused (${formatPercent(t.downloadedBytes, t.totalSize)})`
                      : meta.label}
                </span>
              )}
            </div>
          );
        },
      }),
      columnHelper.accessor("speedBps", {
        header: "Speed",
        cell: (info) => {
          const t = info.row.original;
          if (t.status === "running" && t.downloadedBytes === 0 && info.getValue() === 0) {
            return (
              <span className="text-[12px] text-[var(--text-muted)]">
                Preparing...
              </span>
            );
          }
          return (
            <span className="tabular-nums font-medium">
              {t.status === "running" ? formatSpeed(info.getValue()) : "--"}
            </span>
          );
        },
      }),
      columnHelper.accessor("etaSeconds", {
        header: "Left",
        cell: (info) => (
          <span className="tabular-nums text-[var(--text-secondary)]">
            {info.row.original.status === "running"
              ? formatEta(info.getValue())
              : "--"}
          </span>
        ),
      }),
      columnHelper.display({
        id: "security",
        header: "Shield",
        cell: (info) => <SecurityBadge report={info.row.original.securityReport} />,
      }),
      columnHelper.accessor("categoryId", {
        header: "Category",
        cell: (info) => (
          <span className="text-[var(--text-secondary)]">
            {categoryMap.get(info.getValue()) ?? info.getValue()}
          </span>
        ),
      }),
      columnHelper.accessor("createdAt", {
        header: "Added",
        cell: (info) => (
          <span className="tabular-nums text-[var(--text-muted)]">
            {formatTimestamp(info.getValue())}
          </span>
        ),
      }),
    ],
    [categoryMap],
  );

  const table = useReactTable({
    data: tasks,
    columns,
    getRowId: (row) => row.id,
    state: { sorting },
    onSortingChange: setSorting,
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
  });

  const handleRowClick = (e: React.MouseEvent, id: string) => {
    if (e.ctrlKey || e.metaKey) {
      if (selectedTaskIds.includes(id)) {
        onSelectChange(selectedTaskIds.filter((x) => x !== id));
      } else {
        onSelectChange([...selectedTaskIds, id]);
      }
    } else {
      onSelectChange([id]);
    }
  };

  return (
    <div className="relative flex-1 overflow-auto">
      <table className="w-full border-collapse text-left">
        <thead
          className="sticky top-0 z-10 border-b text-[11.5px] font-medium"
          style={{
            backgroundColor: "var(--bg-canvas)",
            borderColor: "var(--border-subtle)",
            color: "var(--text-secondary)",
          }}
        >
          {table.getHeaderGroups().map((hg) => (
            <tr key={hg.id}>
              {hg.headers.map((header) => (
                <th
                  key={header.id}
                  onClick={header.column.getToggleSortingHandler()}
                  className="cursor-pointer whitespace-nowrap px-3.5 py-2 hover:text-[var(--text-primary)]"
                >
                  <span className="inline-flex items-center gap-1">
                    {flexRender(
                      header.column.columnDef.header,
                      header.getContext(),
                    )}
                    {header.column.getCanSort() && (
                      <ArrowUpDown size={10} className="opacity-40" />
                    )}
                  </span>
                </th>
              ))}
            </tr>
          ))}
        </thead>
        <tbody>
          {table.getRowModel().rows.map((row) => {
            const task = row.original;
            const isSelected = selectedTaskIds.includes(task.id);
            return (
              <tr
                key={row.id}
                onClick={(e) => handleRowClick(e, task.id)}
                onDoubleClick={() => {
                  // Never auto-launch a file flagged malicious by Security Shield — open Progress inspector instead
                  if (
                    task.status === "completed" &&
                    task.securityReport?.status !== "malicious"
                  ) {
                    onOpenFile(task.id);
                  } else {
                    onOpenProgress(task.id);
                  }
                }}
                onContextMenu={(e) => {
                  e.preventDefault();
                  if (!selectedTaskIds.includes(task.id)) {
                    onSelectChange([task.id]);
                  }
                  const estimatedHeight = 320 + queues.length * 30;
                  setContextMenu({
                    x: Math.min(e.clientX, Math.max(8, window.innerWidth - 220)),
                    y: Math.min(e.clientY, Math.max(8, window.innerHeight - estimatedHeight)),
                    task,
                  });
                }}
                className="cursor-default border-b transition-colors hover:bg-[var(--bg-hover)]"
                style={{
                  borderColor: "var(--border-subtle)",
                  backgroundColor: isSelected ? "var(--bg-selected)" : undefined,
                }}
              >
                {row.getVisibleCells().map((cell) => (
                  <td
                    key={cell.id}
                    className="max-w-[290px] whitespace-nowrap px-3.5 py-2.5"
                  >
                    {flexRender(cell.column.columnDef.cell, cell.getContext())}
                  </td>
                ))}
              </tr>
            );
          })}
        </tbody>
      </table>

      {contextMenu && (
        <div
          className="fixed z-50 w-54 rounded-lg border py-1.5 shadow-2xl"
          style={{
            left: contextMenu.x,
            top: contextMenu.y,
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-strong)",
          }}
        >
          {contextMenu.task.status === "running" ||
          contextMenu.task.status === "waiting" ||
          contextMenu.task.status === "queued" ? (
            <ContextItem
              icon={<Pause size={14} />}
              label="Pause download"
              onClick={() => onPause(contextMenu.task.id)}
            />
          ) : contextMenu.task.status !== "completed" ? (
            <ContextItem
              icon={<Play size={14} />}
              label="Resume download"
              onClick={() => onStart(contextMenu.task.id)}
            />
          ) : null}

          <ContextItem
            icon={<Activity size={14} />}
            label="Progress details"
            onClick={() => onOpenProgress(contextMenu.task.id)}
          />

          {queues.length > 0 && contextMenu.task.status !== "completed" && (
            <>
              <div
                className="my-1 border-t"
                style={{ borderColor: "var(--border-subtle)" }}
              />
              {queues.map((q) => (
                <ContextItem
                  key={q.id}
                  icon={<Play size={12} className="opacity-60" />}
                  label={
                    contextMenu.task.queueId === q.id
                      ? `In queue: ${q.name}`
                      : `Move to ${q.name}`
                  }
                  onClick={() => onAssignQueue(contextMenu.task.id, q.id)}
                />
              ))}
            </>
          )}

          <div
            className="my-1 border-t"
            style={{ borderColor: "var(--border-subtle)" }}
          />

          {contextMenu.task.status === "completed" && (
            <>
              {contextMenu.task.securityReport?.status !== "malicious" && (
                <ContextItem
                  icon={<ExternalLink size={14} />}
                  label="Open file"
                  onClick={() => onOpenFile(contextMenu.task.id)}
                />
              )}
              <ContextItem
                icon={<ShieldCheck size={14} />}
                label="Rescan security"
                onClick={() => onRescanSecurity(contextMenu.task.id)}
              />
              <ContextItem
                icon={<ShieldCheck size={14} />}
                label="Verify SHA-256"
                onClick={() => onVerifySha256(contextMenu.task.id)}
              />
            </>
          )}

          <ContextItem
            icon={<FolderOpen size={14} />}
            label="Show in folder"
            onClick={() => onRevealFolder(contextMenu.task.id)}
          />
          <ContextItem
            icon={<Copy size={14} />}
            label="Copy download URL"
            onClick={() => onCopyUrl(contextMenu.task.url)}
          />

          <div
            className="my-1 border-t"
            style={{ borderColor: "var(--border-subtle)" }}
          />

          <ContextItem
            icon={<Trash2 size={14} />}
            label="Remove from list"
            onClick={() => onRemove(contextMenu.task.id, false)}
          />
          <ContextItem
            icon={<Trash2 size={14} />}
            label="Delete record and file"
            danger
            onClick={() => onRemove(contextMenu.task.id, true)}
          />
        </div>
      )}
    </div>
  );
}

function ContextItem({
  icon,
  label,
  onClick,
  danger = false,
}: {
  icon: React.ReactNode;
  label: string;
  onClick: () => void;
  danger?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex w-full items-center gap-2.5 px-3 py-1.5 text-left text-[12.5px] hover:bg-[var(--bg-hover)]"
      style={{ color: danger ? "var(--crimson)" : "var(--text-primary)" }}
    >
      {icon}
      <span>{label}</span>
    </button>
  );
}
