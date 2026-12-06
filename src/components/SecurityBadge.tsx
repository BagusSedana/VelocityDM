import { ShieldAlert, ShieldCheck, ShieldOff, AlertTriangle, Loader2 } from "lucide-react";
import type { SecurityReportDto } from "@protocol/index";

export function SecurityBadge({
  report,
  compact = true,
}: {
  report: SecurityReportDto | null | undefined;
  compact?: boolean;
}) {
  if (!report) {
    return (
      <span className="inline-flex items-center gap-1 text-[11.5px] text-[var(--text-muted)]">
        --
      </span>
    );
  }

  switch (report.status) {
    case "scanning":
    case "pending":
      return (
        <span
          title={report.summary}
          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
          style={{ backgroundColor: "var(--accent-soft)", color: "var(--accent)" }}
        >
          <Loader2 size={11} className="animate-spin" />
          Scanning
        </span>
      );
    case "clean":
      return (
        <span
          title={report.summary}
          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium tabular-nums"
          style={{ backgroundColor: "var(--emerald-soft)", color: "var(--emerald)" }}
        >
          <ShieldCheck size={11} />
          {compact
            ? report.scanDurationMs > 0
              ? `Safe · ${report.scanDurationMs}ms`
              : "Safe"
            : report.summary}
        </span>
      );
    case "warning":
      return (
        <span
          title={report.summary}
          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
          style={{ backgroundColor: "var(--amber-soft)", color: "var(--amber)" }}
        >
          <AlertTriangle size={11} />
          {compact ? "Caution" : report.summary}
        </span>
      );
    case "malicious":
      return (
        <span
          title={report.summary}
          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold"
          style={{ backgroundColor: "var(--crimson-soft)", color: "var(--crimson)" }}
        >
          <ShieldAlert size={11} />
          {compact ? "Threat" : report.summary}
        </span>
      );
    case "skipped":
      return (
        <span
          title={report.summary}
          className="inline-flex items-center gap-1 text-[11px] text-[var(--text-muted)]"
        >
          <ShieldOff size={11} />
          Off
        </span>
      );
  }
}
