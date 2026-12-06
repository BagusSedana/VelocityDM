import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { SegmentDto } from "@protocol/index";
import { SegmentBar } from "./SegmentBar";

describe("SegmentBar", () => {
  it("renders proportional filled lanes for each active segment", () => {
    const segments: SegmentDto[] = [
      { index: 0, start: 0, current: 250, end: 249, status: "finished", speedBps: 0 },
      { index: 1, start: 250, current: 375, end: 499, status: "receiving", speedBps: 500_000 },
      { index: 2, start: 500, current: 500, end: 749, status: "connecting", speedBps: 0 },
      { index: 3, start: 750, current: 875, end: 999, status: "receiving", speedBps: 600_000 },
    ];

    const { container } = render(
      <SegmentBar segments={segments} totalSize={1000} downloadedBytes={500} />,
    );

    const rendered = container.querySelectorAll("[data-segment-index]");
    expect(rendered.length).toBe(4);
    expect((rendered[0] as HTMLElement).style.left).toBe("0%");
    expect((rendered[0] as HTMLElement).style.width).toBe("25%");
    expect((rendered[1] as HTMLElement).style.left).toBe("25%");
    expect((rendered[1] as HTMLElement).style.width).toBe("12.5%");
  });

  it("handles zero or unknown totalSize safely without NaN widths", () => {
    const { container } = render(
      <SegmentBar segments={[]} totalSize={0} downloadedBytes={0} />,
    );
    expect(container.querySelector("[data-testid='segment-track']")).toBeTruthy();
  });
});
