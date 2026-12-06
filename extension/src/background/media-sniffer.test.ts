import { describe, expect, it } from "vitest";
import {
  classifyMediaResponse,
  extractDownloadExtension,
  TabMediaStore,
} from "./media-sniffer";

describe("media-sniffer", () => {
  it("classifies HLS playlists, DASH manifests, and MP4 streams while ignoring raw .ts chunks", () => {
    expect(
      classifyMediaResponse(
        "https://cdn.example.com/stream/master.m3u8?token=abc",
        "application/vnd.apple.mpegurl",
        1024,
      ),
    ).toEqual({ kind: "hls", filename: "master.m3u8" });

    expect(
      classifyMediaResponse(
        "https://cdn.example.com/stream/seg-0001.ts",
        "video/mp2t",
        500_000,
      ),
    ).toBeNull();

    expect(
      classifyMediaResponse(
        "https://cdn.example.com/video/clip.mp4",
        "video/mp4",
        5_000_000,
      ),
    ).toEqual({ kind: "video", filename: "clip.mp4" });

    // Tiny preview pings < 128 KiB should be ignored
    expect(
      classifyMediaResponse(
        "https://cdn.example.com/video/tiny.mp4",
        "video/mp4",
        40_000,
      ),
    ).toBeNull();
  });

  it("deduplicates URLs per tab and clears on tab navigation", () => {
    const store = new TabMediaStore();
    store.record({
      id: "1",
      url: "https://cdn.example.com/a.mp4",
      filename: "a.mp4",
      contentType: "video/mp4",
      size: 2_000_000,
      kind: "video",
      tabId: 10,
      pageUrl: "https://example.com",
      pageTitle: "Demo",
      detectedAt: 100,
    });
    store.record({
      id: "2",
      url: "https://cdn.example.com/a.mp4",
      filename: "a.mp4",
      contentType: "video/mp4",
      size: 2_000_000,
      kind: "video",
      tabId: 10,
      pageUrl: "https://example.com",
      pageTitle: "Demo",
      detectedAt: 200,
    });

    expect(store.list(10).length).toBe(1);
    store.clearTab(10);
    expect(store.list(10).length).toBe(0);
  });

  it("extracts download extension strictly from filename or URL pathname last segment", () => {
    expect(extractDownloadExtension("report.zip", "https://example.com/download")).toBe("zip");
    expect(extractDownloadExtension("", "https://example.com/download")).toBe("");
    expect(
      extractDownloadExtension("", "https://cdn.example.com/files/archive.tar.gz?token=1"),
    ).toBe("gz");
    expect(
      extractDownloadExtension("C:\\Downloads\\installer.exe", "https://example.com/get"),
    ).toBe("exe");
  });

  it("does not throw on malformed percent-encoding in media URLs", () => {
    expect(
      classifyMediaResponse(
        "https://cdn.example.com/video/100%ZZ_broken.mp4",
        "video/mp4",
        2_000_000,
      ),
    ).toEqual({ kind: "video", filename: "100%ZZ_broken.mp4" });
  });
});
