import type { SegmentDto } from "@protocol/index";
import { formatBytes, formatSpeed } from "@/utils/format";

interface SegmentBarProps {
  segments: SegmentDto[];
  totalSize: number | null;
  downloadedBytes: number;
  height?: number;
}

export function SegmentBar({
  segments,
  totalSize,
  downloadedBytes,
  height = 18,
}: SegmentBarProps) {
  const safeTotal = totalSize && totalSize > 0 ? totalSize : 0;

  return (
    <div
      data-testid="segment-track"
      className="relative w-full overflow-hidden rounded-[4px] border"
      style={{
        height: `${height}px`,
        backgroundColor: "var(--track-bg)",
        borderColor: "var(--border-subtle)",
      }}
    >
      {safeTotal > 0 && segments.length > 0 ? (
        segments.map((seg) => {
          const leftPct = Math.min(100, Math.max(0, (seg.start / safeTotal) * 100));
          const segTotal = seg.end >= seg.start ? seg.end - seg.start + 1 : 0;
          const downloaded = Math.min(
            segTotal,
            Math.max(0, seg.current - seg.start),
          );
          const widthPct = Math.min(
            100 - leftPct,
            Math.max(0, (downloaded / safeTotal) * 100),
          );

          const isFinished = seg.status === "finished" || downloaded >= segTotal;
          const isFailed = seg.status === "failed";
          const isReceiving = seg.status === "receiving";

          const fillClass = isReceiving
            ? "segment-receiving"
            : "";

          const backgroundColor = isFinished
            ? "var(--emerald)"
            : isFailed
              ? "var(--crimson)"
              : seg.status === "connecting"
                ? "var(--amber)"
                : "var(--accent)";

          return (
            <div key={seg.index}>
              {/* Segment start boundary marker */}
              {seg.start > 0 && (
                <div
                  className="pointer-events-none absolute top-0 bottom-0 z-10 w-px opacity-45"
                  style={{
                    left: `${leftPct}%`,
                    backgroundColor: "var(--bg-canvas)",
                  }}
                />
              )}
              {/* Segment filled progress region */}
              <div
                data-segment-index={seg.index}
                title={`Connection #${seg.index + 1}: ${formatBytes(downloaded)} / ${formatBytes(segTotal)} (${formatSpeed(seg.speedBps)})`}
                className={`absolute top-0 bottom-0 transition-[width] duration-150 ${fillClass}`}
                style={{
                  left: `${leftPct}%`,
                  width: `${widthPct}%`,
                  backgroundColor: isReceiving ? undefined : backgroundColor,
                }}
              />
            </div>
          );
        })
      ) : safeTotal > 0 ? (
        /* Fallback single continuous bar for completed or single-stream tasks */
        <div
          className="absolute top-0 bottom-0 left-0 transition-[width] duration-150"
          style={{
            width: `${Math.min(100, (downloadedBytes / safeTotal) * 100)}%`,
            backgroundColor:
              downloadedBytes >= safeTotal ? "var(--emerald)" : "var(--accent)",
          }}
        />
      ) : downloadedBytes > 0 ? (
        /* Indeterminate stream bar when Content-Length is unknown */
        <div className="segment-receiving absolute inset-0 opacity-85" />
      ) : null}
    </div>
  );
}
