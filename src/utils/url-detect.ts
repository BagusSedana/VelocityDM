export interface DetectedSource {
  label: string;
  kind: "direct" | "gdrive" | "media" | "hls" | "drm_unsupported";
}

const MEDIA_HOSTS = [
  "youtube.com",
  "youtu.be",
  "bilibili.com",
  "b23.tv",
  "soundcloud.com",
  "vimeo.com",
  "tiktok.com",
  "twitch.tv",
  "dailymotion.com",
  "dai.ly",
  "facebook.com",
  "fb.watch",
  "instagram.com",
  "x.com",
  "twitter.com",
  "reddit.com",
  "v.redd.it",
  "rumble.com",
  "bandcamp.com",
  "mixcloud.com",
  "ted.com",
];

function isPinterestHost(host: string): boolean {
  const lower = host.replace(/\.+$/, "").toLowerCase();
  if (lower === "pin.it" || lower.endsWith(".pin.it")) {
    return true;
  }
  const parts = lower.split(".");
  if (parts.length < 2) {
    return false;
  }
  const idx = parts.lastIndexOf("pinterest");
  if (idx === -1) {
    return false;
  }
  const tldParts = parts.slice(idx + 1);
  if (tldParts.length === 1) {
    return /^[a-z]{2,6}$/.test(tldParts[0]);
  }
  if (tldParts.length === 2) {
    return (
      ["co", "com", "org", "net"].includes(tldParts[0]) &&
      /^[a-z]{2}$/.test(tldParts[1])
    );
  }
  return false;
}

function isInstagramProfilePath(pathname: string): boolean {
  const segs = pathname.split("/").filter((s) => s.trim().length > 0);
  if (segs.length === 0) return false;
  const first = segs[0].toLowerCase();
  const reserved = new Set([
    "p",
    "reel",
    "reels",
    "tv",
    "stories",
    "explore",
    "accounts",
    "direct",
    "about",
  ]);
  if (reserved.has(first)) return false;
  if (
    segs.length >= 2 &&
    ["p", "reel", "reels", "tv"].includes(segs[1].toLowerCase())
  ) {
    return false;
  }
  return /^[a-z0-9._]{1,30}$/.test(first);
}

export function detectUrlSource(raw: string): DetectedSource | null {
  const trimmed = raw.trim();
  if (!trimmed.startsWith("http://") && !trimmed.startsWith("https://")) {
    return null;
  }
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  const host = parsed.hostname.toLowerCase();

  if (host === "spotify.com" || host.endsWith(".spotify.com")) {
    return { label: "Spotify (DRM protected)", kind: "drm_unsupported" };
  }
  if (
    (host === "drive.google.com" &&
      (parsed.pathname.includes("/d/") || parsed.searchParams.has("id"))) ||
    host === "drive.usercontent.google.com" ||
    (host === "docs.google.com" &&
      parsed.pathname === "/uc" &&
      parsed.searchParams.has("id"))
  ) {
    return { label: "Google Drive", kind: "gdrive" };
  }
  if (parsed.pathname.toLowerCase().endsWith(".m3u8")) {
    return { label: "HLS stream", kind: "hls" };
  }
  if (isPinterestHost(host)) {
    return { label: "Pinterest", kind: "media" };
  }
  if (MEDIA_HOSTS.some((h) => host === h || host.endsWith(`.${h}`))) {
    if (host.includes("youtu")) return { label: "YouTube", kind: "media" };
    if (host.includes("instagram")) {
      return {
        label: isInstagramProfilePath(parsed.pathname)
          ? "Instagram Profile"
          : "Instagram",
        kind: "media",
      };
    }
    if (host.includes("soundcloud")) return { label: "SoundCloud", kind: "media" };
    if (host.includes("bilibili") || host === "b23.tv") return { label: "Bilibili", kind: "media" };
    if (host.includes("tiktok")) return { label: "TikTok", kind: "media" };
    if (host.includes("vimeo")) return { label: "Vimeo", kind: "media" };
    if (host.includes("facebook") || host === "fb.watch") return { label: "Facebook", kind: "media" };
    if (host === "x.com" || host.endsWith(".x.com") || host.includes("twitter")) return { label: "X / Twitter", kind: "media" };
    return { label: "Media site", kind: "media" };
  }
  return { label: "Direct link", kind: "direct" };
}

