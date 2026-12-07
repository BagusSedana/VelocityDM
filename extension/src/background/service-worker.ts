import {
  BRIDGE_PROTOCOL_VERSION,
  CANDIDATE_PORTS,
  DEFAULT_EXTENSION_SETTINGS,
  type BridgeClientMessage,
  type BridgeServerMessage,
  type DesktopTaskSummary,
  type ExtensionSettings,
  type SniffedMedia,
} from "../shared/protocol";
import {
  classifyMediaResponse,
  extractDownloadExtension,
  TabMediaStore,
} from "./media-sniffer";

const EXTENSION_VERSION = "0.1.0";
const mediaStore = new TabMediaStore();

let settings: ExtensionSettings = { ...DEFAULT_EXTENSION_SETTINGS };
let ws: WebSocket | null = null;
let connectedPort: number | null = null;
let isAuthenticated = false;
let relinkTaskId: string | null = null;
let desktopTasks: DesktopTaskSummary[] = [];
let skipUntilMs = 0;
let sessionHydrated = false;
let connectInFlight: Promise<void> | null = null;

let pendingHelloResolve: (() => void) | null = null;
const pendingTaskWaiters: Array<(res: { ok: boolean; taskId?: string; error?: string }) => void> = [];

async function hydrateSessionState(): Promise<void> {
  if (sessionHydrated) return;
  sessionHydrated = true;
  try {
    const stored = await chrome.storage.session.get(["vdmMedia", "vdmRelinkTaskId"]);
    if (stored.vdmMedia) {
      mediaStore.hydrate(stored.vdmMedia as Record<string, SniffedMedia[]>);
    }
    if (typeof stored.vdmRelinkTaskId === "string") {
      relinkTaskId = stored.vdmRelinkTaskId;
    }
  } catch {
    // storage.session may be unavailable in older/non-standard environments
  }
}

function persistMediaSession(): void {
  void chrome.storage.session
    .set({ vdmMedia: mediaStore.serialize() })
    .catch(() => {});
}

function setRelinkTaskId(next: string | null): void {
  relinkTaskId = next;
  void chrome.storage.session
    .set({ vdmRelinkTaskId: next })
    .catch(() => {});
}

async function loadSettings(): Promise<ExtensionSettings> {
  const stored = await chrome.storage.local.get("vdmSettings");
  settings = { ...DEFAULT_EXTENSION_SETTINGS, ...(stored.vdmSettings ?? {}) };
  return settings;
}

async function saveSettings(partial: Partial<ExtensionSettings>): Promise<ExtensionSettings> {
  settings = { ...settings, ...partial };
  await chrome.storage.local.set({ vdmSettings: settings });
  return settings;
}

function sendBridge(msg: BridgeClientMessage): boolean {
  if (!ws || ws.readyState !== WebSocket.OPEN) return false;
  ws.send(JSON.stringify(msg));
  return true;
}

function sendBridgeAndAwaitResult(
  msg: BridgeClientMessage,
  timeoutMs = 3500,
): Promise<{ ok: boolean; taskId?: string; error?: string }> {
  if (!sendBridge(msg)) {
    return Promise.resolve({ ok: false, error: "Desktop app is not connected" });
  }
  return new Promise((resolve) => {
    let settled = false;
    const finish = (res: { ok: boolean; taskId?: string; error?: string }) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolve(res);
    };
    const timer = setTimeout(() => {
      const idx = pendingTaskWaiters.indexOf(finish);
      if (idx >= 0) pendingTaskWaiters.splice(idx, 1);
      finish({ ok: false, error: "Timed out waiting for VelocityDM desktop response" });
    }, timeoutMs);
    pendingTaskWaiters.push(finish);
  });
}

async function collectCookiesHeader(url: string): Promise<string> {
  try {
    const cookies = await chrome.cookies.getAll({ url });
    return cookies.map((c) => `${c.name}=${c.value}`).join("; ");
  } catch {
    return "";
  }
}

async function buildForwardHeaders(
  url: string,
  refererUrl?: string,
): Promise<Record<string, string>> {
  const headers: Record<string, string> = {
    "User-Agent": navigator.userAgent,
  };
  if (refererUrl && (refererUrl.startsWith("http://") || refererUrl.startsWith("https://"))) {
    headers["Referer"] = refererUrl;
  }
  const cookie = await collectCookiesHeader(url);
  if (cookie) {
    headers["Cookie"] = cookie;
  }
  return headers;
}

function updateBadge() {
  if (connectedPort && isAuthenticated) {
    const active = desktopTasks.filter((t) => t.status === "running").length;
    void chrome.action.setBadgeText({ text: active > 0 ? String(active) : "" });
    void chrome.action.setBadgeBackgroundColor({ color: "#2563eb" });
  } else if (connectedPort) {
    void chrome.action.setBadgeText({ text: "PAIR" });
    void chrome.action.setBadgeBackgroundColor({ color: "#d97706" });
  } else {
    void chrome.action.setBadgeText({ text: "OFF" });
    void chrome.action.setBadgeBackgroundColor({ color: "#64748b" });
  }
}

async function connectToDesktop(): Promise<void> {
  if (ws && ws.readyState === WebSocket.OPEN && connectedPort !== null) {
    return;
  }
  if (connectInFlight) return connectInFlight;

  connectInFlight = (async () => {
    try {
      await hydrateSessionState();
      await loadSettings();

      for (const port of CANDIDATE_PORTS) {
        const ok = await tryPort(port);
        if (ok) return;
      }
      connectedPort = null;
      isAuthenticated = false;
      updateBadge();
    } finally {
      connectInFlight = null;
    }
  })();

  return connectInFlight;
}

function tryPort(port: number): Promise<boolean> {
  return new Promise((resolve) => {
    let settled = false;
    const socket = new WebSocket(`ws://127.0.0.1:${port}`);

    const timeout = setTimeout(() => {
      if (!settled) {
        settled = true;
        pendingHelloResolve = null;
        try {
          socket.close();
        } catch {
          // ignore
        }
        resolve(false);
      }
    }, 1200);

    socket.onopen = () => {
      if (settled) return;
      ws = socket;
      connectedPort = port;
      // Wait for helloAck so auth state is known before callers inspect isAuthenticated
      pendingHelloResolve = () => {
        if (!settled) {
          settled = true;
          clearTimeout(timeout);
          resolve(true);
        }
      };
      sendBridge({
        type: "hello",
        protocolVersion: BRIDGE_PROTOCOL_VERSION,
        extensionVersion: EXTENSION_VERSION,
        token: settings.authToken,
      });
    };

    socket.onmessage = (ev) => {
      try {
        const msg = JSON.parse(String(ev.data)) as BridgeServerMessage;
        handleServerMessage(msg);
      } catch {
        // ignore malformed frames
      }
    };

    socket.onerror = () => {
      if (!settled) {
        settled = true;
        clearTimeout(timeout);
        pendingHelloResolve = null;
        resolve(false);
      }
    };

    socket.onclose = () => {
      if (ws === socket) {
        ws = null;
        connectedPort = null;
        isAuthenticated = false;
        setRelinkTaskId(null);
        while (pendingTaskWaiters.length > 0) {
          pendingTaskWaiters.shift()?.({ ok: false, error: "Bridge disconnected" });
        }
        updateBadge();
      }
    };
  });
}

function handleServerMessage(msg: BridgeServerMessage) {
  switch (msg.type) {
    case "helloAck": {
      isAuthenticated = msg.authenticated;
      setRelinkTaskId(msg.relinkTaskId);
      if (isAuthenticated) {
        sendBridge({ type: "subscribeTasks" });
      }
      updateBadge();
      const cb = pendingHelloResolve;
      pendingHelloResolve = null;
      cb?.();
      break;
    }
    case "pairResult":
      if (msg.ok && msg.token) {
        isAuthenticated = true;
        void saveSettings({ authToken: msg.token }).then(() => {
          sendBridge({ type: "subscribeTasks" });
          updateBadge();
        });
      }
      void chrome.runtime.sendMessage({ kind: "pairResult", ...msg }).catch(() => {});
      break;
    case "createTaskResult": {
      const waiter = pendingTaskWaiters.shift();
      waiter?.({ ok: msg.ok, taskId: msg.taskId, error: msg.error });
      break;
    }
    case "error": {
      const waiter = pendingTaskWaiters.shift();
      waiter?.({ ok: false, error: msg.message || msg.code });
      break;
    }
    case "taskSnapshot":
      desktopTasks = msg.tasks;
      updateBadge();
      break;
    case "relinkMode":
      setRelinkTaskId(msg.taskId);
      break;
    default:
      break;
  }
}

function shouldInterceptDownload(item: chrome.downloads.DownloadItem): boolean {
  if (!settings.enabled || !connectedPort || !isAuthenticated) {
    return false;
  }
  if (Date.now() < skipUntilMs) {
    skipUntilMs = 0;
    return false;
  }
  const url = item.finalUrl || item.url;
  if (!url.startsWith("http://") && !url.startsWith("https://")) return false;

  try {
    const host = new URL(url).hostname.toLowerCase();
    if (settings.excludedDomains.some((d) => host === d || host.endsWith(`.${d}`))) {
      return false;
    }
  } catch {
    return false;
  }

  if (relinkTaskId) return true;

  if (item.fileSize > 0 && item.fileSize < settings.minFileSizeBytes) {
    return false;
  }

  const ext = extractDownloadExtension(item.filename, url);
  if (ext && settings.interceptExtensions.length > 0) {
    return settings.interceptExtensions.includes(ext);
  }
  const mime = (item.mime || "").toLowerCase();
  if (
    item.fileSize <= 0 &&
    (mime === "application/octet-stream" ||
      mime.startsWith("application/zip") ||
      mime.startsWith("application/x-rar") ||
      mime.startsWith("application/x-7z") ||
      mime.startsWith("application/x-msdownload") ||
      mime.startsWith("video/") ||
      mime.startsWith("audio/"))
  ) {
    return true;
  }
  return item.fileSize >= settings.minFileSizeBytes;
}

// Intercept browser downloads in onDeterminingFilename so Content-Disposition filename & size are known
// and MV3 service-worker wake-up can cleanly load settings & reconnect before deciding.
chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
  void (async () => {
    try {
      await connectToDesktop();
      if (!shouldInterceptDownload(item)) {
        suggest();
        return;
      }

      const url = item.finalUrl || item.url;
      const headers = await buildForwardHeaders(url, item.referrer || undefined);
      const activeRelink = relinkTaskId;
      if (activeRelink) {
        // Clear immediately so subsequent downloads are never hijacked
        setRelinkTaskId(null);
      }

      const res = activeRelink
        ? await sendBridgeAndAwaitResult({
            type: "relinkCapture",
            taskId: activeRelink,
            url,
            refererUrl: item.referrer || undefined,
            headers,
          })
        : await sendBridgeAndAwaitResult({
            type: "createTask",
            url,
            filename: item.filename ? item.filename.split(/[\\/]/).pop() : undefined,
            refererUrl: item.referrer || undefined,
            headers,
            fileSize: item.fileSize > 0 ? item.fileSize : undefined,
            source: "download",
          });

      suggest();
      if (res.ok) {
        try {
          await chrome.downloads.cancel(item.id);
          await chrome.downloads.erase({ id: item.id });
        } catch {
          // already cancelled or erased
        }
      }
    } catch {
      try {
        suggest();
      } catch {
        // suggest already invoked
      }
    }
  })();
  return true;
});

// Media Sniffer via webRequest
chrome.webRequest.onResponseStarted.addListener(
  (details) => {
    if (details.tabId < 0 || details.statusCode < 200 || details.statusCode >= 400) {
      return;
    }
    let contentType: string | null = null;
    let contentLength: number | null = null;
    for (const h of details.responseHeaders ?? []) {
      const name = h.name.toLowerCase();
      if (name === "content-type") contentType = h.value ?? null;
      if (name === "content-length" && h.value) {
        const n = Number(h.value);
        if (Number.isFinite(n)) contentLength = n;
      }
    }

    const classified = classifyMediaResponse(details.url, contentType, contentLength);
    if (!classified) return;

    void (async () => {
      await hydrateSessionState();
      try {
        const tab = await chrome.tabs.get(details.tabId);
        const item: SniffedMedia = {
          id: `${details.tabId}-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
          url: details.url,
          filename: classified.filename,
          contentType: contentType ?? "",
          size: contentLength,
          kind: classified.kind,
          tabId: details.tabId,
          pageUrl: tab.url ?? "",
          pageTitle: tab.title ?? "",
          detectedAt: Date.now(),
        };
        const updated = mediaStore.record(item);
        persistMediaSession();
        void chrome.tabs
          .sendMessage(details.tabId, { kind: "mediaUpdated", items: updated })
          .catch(() => {});
      } catch {
        // tab closed
      }
    })();
  },
  { urls: ["http://*/*", "https://*/*"] },
  ["responseHeaders"],
);

chrome.tabs.onRemoved.addListener((tabId) => {
  mediaStore.clearTab(tabId);
  persistMediaSession();
});
chrome.tabs.onUpdated.addListener((tabId, changeInfo) => {
  if (changeInfo.status === "loading" && changeInfo.url) {
    mediaStore.clearTab(tabId);
    persistMediaSession();
  }
});

// Context menu: "Download with VelocityDM"
chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: "velocity-download-link",
      title: "Download with VelocityDM",
      contexts: ["link", "video", "audio", "image"],
    });
  });
  chrome.alarms.create("vdm-keepalive", { periodInMinutes: 0.5 });
  void connectToDesktop();
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  if (info.menuItemId !== "velocity-download-link") return;
  const targetUrl = info.linkUrl || info.srcUrl;
  if (!targetUrl) return;
  void (async () => {
    await connectToDesktop();
    const headers = await buildForwardHeaders(targetUrl, tab?.url);
    sendBridge({
      type: "createTask",
      url: targetUrl,
      refererUrl: tab?.url,
      headers,
      source: "contextMenu",
    });
  })();
});

chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === "vdm-keepalive") {
    void connectToDesktop();
  }
});

// Internal messages from Popup & Content Scripts
chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  void (async () => {
    await hydrateSessionState();
    await loadSettings();
    switch (msg?.kind) {
      case "getState": {
        await connectToDesktop();
        const [activeTab] = await chrome.tabs.query({ active: true, currentWindow: true });
        const tabId = activeTab?.id ?? -1;
        sendResponse({
          connected: connectedPort !== null,
          port: connectedPort,
          authenticated: isAuthenticated,
          relinkTaskId,
          settings,
          tasks: desktopTasks,
          media: tabId >= 0 ? mediaStore.list(tabId) : [],
        });
        break;
      }
      case "getTabMedia": {
        await connectToDesktop();
        const tabId = sender.tab?.id ?? -1;
        sendResponse({
          showOverlay: settings.showVideoOverlay && connectedPort !== null && isAuthenticated,
          items: tabId >= 0 ? mediaStore.list(tabId) : [],
        });
        break;
      }
      case "pair": {
        await connectToDesktop();
        const sent = sendBridge({ type: "pairRequest", code: String(msg.code ?? "").trim() });
        sendResponse({ sent });
        break;
      }
      case "updateSettings": {
        const next = await saveSettings(msg.patch ?? {});
        sendResponse({ settings: next });
        break;
      }
      case "downloadMedia": {
        await connectToDesktop();
        if (!connectedPort || !isAuthenticated) {
          sendResponse({ ok: false, error: "VelocityDM desktop app is offline or not paired" });
          break;
        }
        const url = String(msg.url ?? "");
        const referer = String(msg.pageUrl ?? sender.tab?.url ?? "");
        const headers = await buildForwardHeaders(url, referer || undefined);
        const res = await sendBridgeAndAwaitResult({
          type: "createTask",
          url,
          filename: msg.filename ? String(msg.filename) : undefined,
          refererUrl: referer || undefined,
          headers,
          fileSize: typeof msg.size === "number" ? msg.size : undefined,
          source: "media",
        });
        sendResponse(res);
        break;
      }
      case "taskAction": {
        await connectToDesktop();
        const sent = sendBridge({
          type: "taskAction",
          taskId: String(msg.taskId),
          action: msg.action,
        });
        sendResponse({ ok: sent });
        break;
      }
      case "skipNextDownload": {
        // Short 4-second Alt-click bypass window so Alt+Tab never silently eats a later download
        skipUntilMs = Date.now() + 4000;
        sendResponse({ ok: true });
        break;
      }
      case "clearSkipDownload": {
        skipUntilMs = 0;
        sendResponse({ ok: true });
        break;
      }
      default:
        sendResponse({ ok: false });
    }
  })();
  return true;
});

void connectToDesktop();
