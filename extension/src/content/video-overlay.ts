import type { SniffedMedia } from "../shared/protocol";

const OVERLAY_ID = "velocity-dm-video-overlay";
let sniffedItems: SniffedMedia[] = [];
let showOverlay = true;
let activeVideo: HTMLVideoElement | null = null;
let dropdownOpen = false;
let statusMessage: string | null = null;
let lastRenderSignature = "";
let observer: MutationObserver | null = null;

function formatSize(bytes: number | null): string {
  if (!bytes || bytes <= 0) return "";
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function getOrCreateOverlay(): HTMLDivElement {
  let root = document.getElementById(OVERLAY_ID) as HTMLDivElement | null;
  if (root) return root;

  root = document.createElement("div");
  root.id = OVERLAY_ID;
  Object.assign(root.style, {
    position: "fixed",
    zIndex: "2147483646",
    display: "none",
    fontFamily: '"Segoe UI", system-ui, sans-serif',
    fontSize: "12px",
  });
  runWithoutObserving(() => {
    document.documentElement.appendChild(root!);
  });
  return root;
}

function runWithoutObserving(fn: () => void) {
  observer?.disconnect();
  try {
    fn();
  } finally {
    observer?.observe(document.documentElement, { childList: true, subtree: true });
  }
}

function collectCandidateUrls(video: HTMLVideoElement): SniffedMedia[] {
  const map = new Map<string, SniffedMedia>();
  for (const item of sniffedItems) {
    map.set(item.url, item);
  }
  const src = video.currentSrc || video.src;
  if (src && (src.startsWith("http://") || src.startsWith("https://")) && !map.has(src)) {
    map.set(src, {
      id: "dom-src",
      url: src,
      filename: (document.title || "video").replace(/[<>:"/\\|?*]/g, "_").slice(0, 60) + ".mp4",
      contentType: "video/mp4",
      size: null,
      kind: src.includes(".m3u8") ? "hls" : "video",
      tabId: -1,
      pageUrl: window.location.href,
      pageTitle: document.title,
      detectedAt: Date.now(),
    });
  }
  return Array.from(map.values());
}

function positionOverlayOnly() {
  const root = document.getElementById(OVERLAY_ID) as HTMLDivElement | null;
  if (!root || !showOverlay || !activeVideo) return;
  const rect = activeVideo.getBoundingClientRect();
  if (rect.width < 180 || rect.height < 120 || rect.bottom < 0 || rect.top > window.innerHeight) {
    root.style.display = "none";
    return;
  }
  if (lastRenderSignature) {
    root.style.display = "block";
    root.style.top = `${Math.max(8, rect.top + 8)}px`;
    root.style.left = `${Math.min(window.innerWidth - 190, Math.max(8, rect.right - 180))}px`;
  }
}

async function sendMediaToDesktop(item: SniffedMedia) {
  try {
    const res = (await chrome.runtime.sendMessage({
      kind: "downloadMedia",
      url: item.url,
      filename: item.filename,
      size: item.size,
      pageUrl: window.location.href,
    })) as { ok?: boolean; error?: string } | undefined;

    statusMessage = res?.ok ? "Sent to VelocityDM" : (res?.error ?? "Not connected");
  } catch {
    statusMessage = "VelocityDM offline";
  }
  renderOverlay(true);
  setTimeout(() => {
    statusMessage = null;
    renderOverlay(true);
  }, 1800);
}

function renderOverlay(force = false) {
  const root = getOrCreateOverlay();
  if (!showOverlay || !activeVideo) {
    root.style.display = "none";
    lastRenderSignature = "";
    return;
  }

  const rect = activeVideo.getBoundingClientRect();
  if (rect.width < 180 || rect.height < 120 || rect.bottom < 0 || rect.top > window.innerHeight) {
    root.style.display = "none";
    return;
  }

  const candidates = collectCandidateUrls(activeVideo);
  if (candidates.length === 0) {
    root.style.display = "none";
    lastRenderSignature = "";
    return;
  }

  root.style.display = "block";
  root.style.top = `${Math.max(8, rect.top + 8)}px`;
  root.style.left = `${Math.min(window.innerWidth - 190, Math.max(8, rect.right - 180))}px`;

  const signature = `${candidates.map((c) => c.url).join("|")}#${dropdownOpen}#${statusMessage ?? ""}`;
  if (!force && signature === lastRenderSignature) {
    return;
  }
  lastRenderSignature = signature;

  runWithoutObserving(() => {
    root.innerHTML = "";
    const btn = document.createElement("button");
    btn.textContent = statusMessage ?? `Download video (${candidates.length})`;
    Object.assign(btn.style, {
      background: statusMessage && statusMessage !== "Sent to VelocityDM" ? "#b91c1c" : "#1d4ed8",
      color: "#ffffff",
      border: "1px solid rgba(255,255,255,0.22)",
      borderRadius: "6px",
      padding: "5px 10px",
      cursor: "pointer",
      fontWeight: "600",
      fontSize: "12px",
      boxShadow: "0 4px 14px rgba(0,0,0,0.35)",
    });

    btn.onclick = (e) => {
      e.stopPropagation();
      if (candidates.length === 1) {
        void sendMediaToDesktop(candidates[0]);
      } else {
        dropdownOpen = !dropdownOpen;
        renderOverlay(true);
      }
    };
    root.appendChild(btn);

    if (dropdownOpen && candidates.length > 1) {
      const menu = document.createElement("div");
      Object.assign(menu.style, {
        marginTop: "4px",
        background: "#151c24",
        color: "#e6edf3",
        border: "1px solid #324256",
        borderRadius: "6px",
        padding: "4px",
        minWidth: "220px",
        maxHeight: "200px",
        overflowY: "auto",
        boxShadow: "0 8px 24px rgba(0,0,0,0.45)",
      });

      for (const item of candidates) {
        const row = document.createElement("button");
        const badge = item.kind.toUpperCase();
        const sz = formatSize(item.size);
        row.textContent = `[${badge}] ${item.filename}${sz ? ` (${sz})` : ""}`;
        Object.assign(row.style, {
          display: "block",
          width: "100%",
          textAlign: "left",
          background: "transparent",
          color: "#e6edf3",
          border: "none",
          borderRadius: "4px",
          padding: "5px 8px",
          cursor: "pointer",
          fontSize: "11.5px",
          overflow: "hidden",
          textOverflow: "ellipsis",
          whiteSpace: "nowrap",
        });
        row.onmouseenter = () => (row.style.background = "#212c3a");
        row.onmouseleave = () => (row.style.background = "transparent");
        row.onclick = (e) => {
          e.stopPropagation();
          dropdownOpen = false;
          void sendMediaToDesktop(item);
        };
        menu.appendChild(row);
      }
      root.appendChild(menu);
    }
  });
}

function scanVideos() {
  const videos = Array.from(document.querySelectorAll("video"));
  const best = videos
    .filter((v) => v.getBoundingClientRect().width >= 180)
    .sort((a, b) => b.getBoundingClientRect().width - a.getBoundingClientRect().width)[0];
  activeVideo = best ?? null;
  renderOverlay();
}

// Alt-click bypass for links: active only while Alt is held (cleared on keyup/blur + 4s TTL)
window.addEventListener("keydown", (e) => {
  if (e.key === "Alt" && !e.repeat) {
    void chrome.runtime.sendMessage({ kind: "skipNextDownload" }).catch(() => {});
  }
});
window.addEventListener("keyup", (e) => {
  if (e.key === "Alt") {
    void chrome.runtime.sendMessage({ kind: "clearSkipDownload" }).catch(() => {});
  }
});
window.addEventListener("blur", () => {
  void chrome.runtime.sendMessage({ kind: "clearSkipDownload" }).catch(() => {});
});

chrome.runtime.onMessage.addListener((msg) => {
  if (msg?.kind === "mediaUpdated") {
    sniffedItems = msg.items ?? [];
    scanVideos();
  }
});

void chrome.runtime
  .sendMessage({ kind: "getTabMedia" })
  .then((res) => {
    if (res) {
      showOverlay = Boolean(res.showOverlay);
      sniffedItems = res.items ?? [];
      scanVideos();
    }
  })
  .catch(() => {});

observer = new MutationObserver((mutations) => {
  const root = document.getElementById(OVERLAY_ID);
  if (root && mutations.every((m) => m.target === root || root.contains(m.target))) {
    return;
  }
  scanVideos();
});
observer.observe(document.documentElement, { childList: true, subtree: true });
window.addEventListener("scroll", positionOverlayOnly, { passive: true });
window.addEventListener("resize", positionOverlayOnly, { passive: true });
