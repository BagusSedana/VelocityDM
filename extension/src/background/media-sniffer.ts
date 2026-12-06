import type { SniffedMedia } from "../shared/protocol";

const MEDIA_MIME_MAP: Array<[string, SniffedMedia["kind"]]> = [
  ["application/vnd.apple.mpegurl", "hls"],
  ["application/x-mpegurl", "hls"],
  ["audio/mpegurl", "hls"],
  ["application/dash+xml", "dash"],
  ["video/", "video"],
  ["audio/", "audio"],
];

const MEDIA_EXT_MAP: Record<string, SniffedMedia["kind"]> = {
  m3u8: "hls",
  mpd: "dash",
  mp4: "video",
  webm: "video",
  mkv: "video",
  mov: "video",
  flv: "video",
  m4v: "video",
  mp3: "audio",
  m4a: "audio",
  flac: "audio",
  aac: "audio",
  ogg: "audio",
};

const IGNORED_SEGMENT_EXTS = new Set(["ts", "m4s", "cmfv", "cmfa", "key"]);

export function classifyMediaResponse(
  url: string,
  contentType: string | null,
  contentLength: number | null,
): { kind: SniffedMedia["kind"]; filename: string } | null {
  if (!url.startsWith("http://") && !url.startsWith("https://")) {
    return null;
  }

  let pathname = "";
  try {
    pathname = new URL(url).pathname;
  } catch {
    return null;
  }

  const lastSegment = pathname.split("/").filter(Boolean).pop() ?? "media";
  const ext = lastSegment.includes(".")
    ? lastSegment.split(".").pop()!.toLowerCase()
    : "";

  // Skip individual HLS/DASH tiny media segments so the sniffer lists the playlist instead of 500 .ts chunks
  if (IGNORED_SEGMENT_EXTS.has(ext)) {
    return null;
  }

  const normalizedMime = (contentType ?? "").split(";")[0].trim().toLowerCase();
  let kind: SniffedMedia["kind"] | null = MEDIA_EXT_MAP[ext] ?? null;

  if (!kind && normalizedMime) {
    for (const [prefix, mapped] of MEDIA_MIME_MAP) {
      if (normalizedMime === prefix || (prefix.endsWith("/") && normalizedMime.startsWith(prefix))) {
        kind = mapped;
        break;
      }
    }
  }

  if (!kind) return null;

  // Ignore tiny video/audio thumbnails/pings (< 128 KiB), except playlists (.m3u8 / .mpd) which are tiny text files
  if (
    (kind === "video" || kind === "audio") &&
    contentLength !== null &&
    contentLength > 0 &&
    contentLength < 128 * 1024
  ) {
    return null;
  }

  const decodedName = decodeURIComponent(lastSegment).replace(/[<>:"/\\|?*]/g, "_");
  const filename = decodedName.includes(".")
    ? decodedName
    : `${decodedName}.${kind === "hls" ? "m3u8" : kind === "dash" ? "mpd" : kind === "audio" ? "mp3" : "mp4"}`;

  return { kind, filename };
}

export class TabMediaStore {
  private byTab = new Map<number, Map<string, SniffedMedia>>();

  record(item: SniffedMedia): SniffedMedia[] {
    let tabMap = this.byTab.get(item.tabId);
    if (!tabMap) {
      tabMap = new Map();
      this.byTab.set(item.tabId, tabMap);
    }
    tabMap.set(item.url, item);
    // Keep at most 25 entries per tab
    if (tabMap.size > 25) {
      const oldestKey = tabMap.keys().next().value;
      if (oldestKey) tabMap.delete(oldestKey);
    }
    return this.list(item.tabId);
  }

  list(tabId: number): SniffedMedia[] {
    const tabMap = this.byTab.get(tabId);
    if (!tabMap) return [];
    return Array.from(tabMap.values()).sort((a, b) => b.detectedAt - a.detectedAt);
  }

  clearTab(tabId: number): void {
    this.byTab.delete(tabId);
  }
}
