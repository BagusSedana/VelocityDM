import { describe, expect, it } from "vitest";
import { formatBytes, formatEta, formatPercent, formatSpeed } from "./format";

describe("format utilities", () => {
  it("formats byte sizes cleanly with 2 decimals above bytes", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.50 KB");
    expect(formatBytes(10 * 1024 * 1024)).toBe("10.00 MB");
    expect(formatBytes(5_700_000_000)).toBe("5.31 GB");
    expect(formatBytes(null)).toBe("Unknown");
  });

  it("formats transfer rates cleanly", () => {
    expect(formatSpeed(0)).toBe("--");
    expect(formatSpeed(15_728_640)).toBe("15.00 MB/s");
    expect(formatSpeed(850 * 1024)).toBe("850.00 KB/s");
  });

  it("formats ETA durations cleanly", () => {
    expect(formatEta(null)).toBe("--");
    expect(formatEta(0)).toBe("0s");
    expect(formatEta(45)).toBe("45s");
    expect(formatEta(134)).toBe("2m 14s");
    expect(formatEta(3665)).toBe("1h 1m");
  });

  it("computes bounded percentage strings", () => {
    expect(formatPercent(0, 1000)).toBe("0.0%");
    expect(formatPercent(642, 1000)).toBe("64.2%");
    expect(formatPercent(1200, 1000)).toBe("100.0%");
    expect(formatPercent(500, null)).toBe("--");
  });
});
