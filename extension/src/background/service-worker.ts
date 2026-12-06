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
import { classifyMediaResponse, TabMediaStore } from "./media-sniffer";

const EXTENSION_VERSION = "0.1.0";
const mediaStore = new TabMediaStore();

let settings: ExtensionSettings = { ...DEFAULT_EXTENSION_SETTINGS };
let ws: WebSocket | null = null;
let connectedPort: number | null = null;
let isAuthenticated = false;
let relinkTaskId: string | null = null;
let desktopTasks: DesktopTaskSummary[] = [];
let skipNextDownload = false;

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
  if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) {
    return;
  }
  await loadSettings();

  for (const port of CANDIDATE_PORTS) {
    const ok = await tryPort(port);
    if (ok) return;
  }
  connectedPort = null;
  isAuthenticated = false;
  updateBadge();
}

function tryPort(port: number): Promise<boolean> {
  return new Promise((resolve) => {
    let settled = false;
    const socket = new WebSocket(`ws://127.0.0.1:${port}`);

    const timeout = setTimeout(() => {
      if (!settled) {
        settled = true;
        try {
          socket.close();
        } catch {
          // ignore
        }
        resolve(false);
      }
    }, 900);

    socket.onopen = () => {
      if (settled) return;
      settled = true;
      clearTimeout(timeout);
      ws = socket;
      connectedPort = port;
      sendBridge({
        type: "hello",
        protocolVersion: BRIDGE_PROTOCOL_VERSION,
        extensionVersion: EXTENSION_VERSION,
        token: settings.authToken,
      });
      resolve(true);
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
        resolve(false);
      }
    };

    socket.onclose = () => {
      if (ws === socket) {
        ws = null;
        connectedPort = null;
        isAuthenticated = false;
        relinkTaskId = null;
        updateBadge();
      }
    };
  });
}

function handleServerMessage(msg: BridgeServerMessage) {
  switch (msg.type) {
    case "helloAck":
      isAuthenticated = msg.authenticated;
      relinkTaskId = msg.relinkTaskId;
      if (isAuthenticated) {
        sendBridge({ type: "subscribeTasks" });
      }
      updateBadge();
      break;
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
    case "taskSnapshot":
      desktopTasks = msg.tasks;
      updateBadge();
      break;
    case "relinkMode":
      relinkTaskId = msg.taskId;
      break;
    default:
      break;
  }
}

function shouldInterceptDownload(item: chrome.downloads.DownloadItem): boolean {
  if (!settings.enabled || !connectedPort || !isAuthenticated || skipNextDownload) {
    skipNextDownload = false;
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

  const candidateName = item.filename || url.split("?")[0];
  const ext = candidateName.includes(".")
    ? candidateName.split(".").pop()!.toLowerCase()
    : "";
  if (ext && settings.interceptExtensions.length > 0) {
    return settings.interceptExtensions.includes(ext);
  }
  return item.fileSize >= settings.minFileSizeBytes;
}

// Intercept browser downloads
chrome.downloads.onCreated.addListener((item) => {
  if (!shouldInterceptDownload(item)) return;
  const url = item.finalUrl || item.url;

  void (async () => {
    const headers = await buildForwardHeaders(url, item.referrer || undefined);
    const ok = relinkTaskId
      ? sendBridge({
          type: "relinkCapture",
          taskId: relinkTaskId,
          url,
          refererUrl: item.referrer || undefined,
          headers,
        })
      : sendBridge({
          type: "createTask",
          url,
          filename: item.filename ? item.filename.split(/[\\/]/).pop() : undefined,
          refererUrl: item.referrer || undefined,
          headers,
          fileSize: item.fileSize > 0 ? item.fileSize : undefined,
          source: "download",
        });

    if (ok) {
      try {
        await chrome.downloads.cancel(item.id);
        await chrome.downloads.erase({ id: item.id });
      } catch {
        // already finished or erased
      }
    }
  })();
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

    void chrome.tabs.get(details.tabId).then((tab) => {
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
      void chrome.tabs
        .sendMessage(details.tabId, { kind: "mediaUpdated", items: updated })
        .catch(() => {});
    }).catch(() => {});
  },
  { urls: ["http://*/*", "https://*/*"] },
  ["responseHeaders"],
);

chrome.tabs.onRemoved.addListener((tabId) => mediaStore.clearTab(tabId));
chrome.tabs.onUpdated.addListener((tabId, changeInfo) => {
  if (changeInfo.status === "loading" && changeInfo.url) {
    mediaStore.clearTab(tabId);
  }
});

// Context menu: "Download with VelocityDM"
chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({
    id: "velocity-download-link",
    title: "Download with VelocityDM",
    contexts: ["link", "video", "audio", "image"],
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
    await loadSettings();
    switch (msg?.kind) {
      case "getState": {
        if (!ws || ws.readyState !== WebSocket.OPEN) {
          await connectToDesktop();
        }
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
        const url = String(msg.url ?? "");
        const referer = String(msg.pageUrl ?? sender.tab?.url ?? "");
        const headers = await buildForwardHeaders(url, referer || undefined);
        const sent = sendBridge({
          type: "createTask",
          url,
          filename: msg.filename ? String(msg.filename) : undefined,
          refererUrl: referer || undefined,
          headers,
          fileSize: typeof msg.size === "number" ? msg.size : undefined,
          source: "media",
        });
        sendResponse({ ok: sent });
        break;
      }
      case "taskAction": {
        const sent = sendBridge({
          type: "taskAction",
          taskId: String(msg.taskId),
          action: msg.action,
        });
        sendResponse({ ok: sent });
        break;
      }
      case "skipNextDownload": {
        skipNextDownload = true;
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
