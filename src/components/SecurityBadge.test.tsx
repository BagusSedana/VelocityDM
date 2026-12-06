import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { SecurityBadge } from "./SecurityBadge";

describe("SecurityBadge", () => {
  it("renders Safe with scan timing, Caution for warnings, and Threat for spoofed files", () => {
    const clean = render(
      <SecurityBadge
        report={{
          status: "clean",
          sha256: "abc",
          magicType: "MP4 / M4A Media",
          spoofingDetected: false,
          suspiciousFilename: false,
          reputationChecked: true,
          reputationSource: "MalwareBazaar",
          reputationHits: 0,
          avScanned: false,
          avEngine: null,
          summary: "Verified safe (MP4 / M4A Media, MalwareBazaar clean, 120 ms)",
          scanDurationMs: 120,
        }}
      />,
    );
    expect(clean.getByText("Safe · 120ms")).toBeTruthy();

    const malicious = render(
      <SecurityBadge
        report={{
          status: "malicious",
          sha256: "bad",
          magicType: "Windows PE Executable (MZ)",
          spoofingDetected: true,
          suspiciousFilename: false,
          reputationChecked: false,
          reputationSource: null,
          reputationHits: 0,
          avScanned: true,
          avEngine: "Windows Defender",
          summary: "Danger: File disguised as mp4 but contains Windows PE Executable (MZ)!",
          scanDurationMs: 45,
        }}
      />,
    );
    expect(malicious.getByText("Threat")).toBeTruthy();

    const full = render(
      <SecurityBadge
        compact={false}
        report={{
          status: "warning",
          sha256: "warn",
          magicType: null,
          spoofingDetected: false,
          suspiciousFilename: true,
          reputationChecked: false,
          reputationSource: null,
          reputationHits: 0,
          avScanned: false,
          avEngine: null,
          summary: "Caution: Suspicious double extension detected",
          scanDurationMs: 8,
        }}
      />,
    );
    expect(full.getByText("Caution: Suspicious double extension detected")).toBeTruthy();
  });
});
