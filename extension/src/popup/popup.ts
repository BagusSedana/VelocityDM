import type {
  DesktopTaskSummary,
  ExtensionSettings,
  SniffedMedia,
} from "../shared/protocol";

interface PopupState {
  connected: boolean;
  port: number | null;
  authenticated: boolean;
  settings: ExtensionSettings;
  tasks: DesktopTaskSummary[];
  media: SniffedMedia[];
}

const statusDot = document.getElementById("status-dot")!;
const statusText = document.getElementById("status-text")!;
const pairSection = document.getElementById("pair-section")!;
const pairInput = document.getElementById("pair-input") as HTMLInputElement;
const pairBtn = document.getElementById("pair-btn") as HTMLButtonElement;
const pairError = document.getElementById("pair-error")!;
const toggleIntercept = document.getElementById("toggle-intercept") as HTMLInputElement;
const toggleOverlay = document.getElementById("toggle-overlay") as HTMLInputElement;
const mediaCount = document.getElementById("media-count")!;
const mediaList = document.getElementById("media-list")!;
const taskCount = document.getElementById("task-count")!;
const taskList = document.getElementById("task-list")!;

function formatBytes(n: number | null): string {
  if (!n || n <= 0) return "";
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

function render(state: PopupState) {
  statusDot.className = "dot";
  if (state.connected && state.authenticated) {
    statusDot.classList.add("ok");
    statusText.textContent = `Connected (:${state.port})`;
    pairSection.classList.add("hidden");
  } else if (state.connected) {
    statusDot.classList.add("warn");
    statusText.textContent = `Pairing required (:${state.port})`;
    pairSection.classList.remove("hidden");
  } else {
    statusText.textContent = "Desktop app offline";
    pairSection.classList.add("hidden");
  }

  toggleIntercept.checked = state.settings.enabled;
  toggleOverlay.checked = state.settings.showVideoOverlay;

  mediaCount.textContent = String(state.media.length);
  mediaList.innerHTML = "";
  if (state.media.length === 0) {
    mediaList.innerHTML = `<div class="empty">Play a video on this tab to detect streams.</div>`;
  } else {
    for (const m of state.media) {
      const row = document.createElement("div");
      row.className = "item";
      const name = document.createElement("span");
      name.className = "item-name";
      name.title = m.url;
      name.textContent = `[${m.kind.toUpperCase()}] ${m.filename} ${formatBytes(m.size)}`;
      const btn = document.createElement("button");
      btn.className = "primary";
      btn.textContent = "Download";
      btn.onclick = () => {
        btn.disabled = true;
        btn.textContent = "Sending...";
        void chrome.runtime
          .sendMessage({
            kind: "downloadMedia",
            url: m.url,
            filename: m.filename,
            size: m.size,
            pageUrl: m.pageUrl,
          })
          .then((res: { ok?: boolean; error?: string } | undefined) => {
            btn.textContent = res?.ok ? "Sent" : "Error";
            btn.title = res?.error ?? "";
            setTimeout(() => {
              btn.disabled = false;
              btn.textContent = "Download";
            }, 1500);
          })
          .catch(() => {
            btn.disabled = false;
            btn.textContent = "Error";
          });
      };
      row.append(name, btn);
      mediaList.appendChild(row);
    }
  }

  const visibleTasks = state.tasks.slice(0, 6);
  taskCount.textContent = String(state.tasks.filter((t) => t.status === "running").length);
  taskList.innerHTML = "";
  if (visibleTasks.length === 0) {
    taskList.innerHTML = `<div class="empty">No active downloads.</div>`;
  } else {
    for (const t of visibleTasks) {
      const row = document.createElement("div");
      row.className = "item";
      const pct =
        t.totalSize && t.totalSize > 0
          ? `${Math.min(100, (t.downloadedBytes / t.totalSize) * 100).toFixed(0)}%`
          : t.status;
      const name = document.createElement("span");
      name.className = "item-name";
      name.textContent = `${t.filename} (${pct})`;
      const btn = document.createElement("button");
      btn.textContent = t.status === "running" ? "Pause" : "Resume";
      btn.onclick = () => {
        void chrome.runtime.sendMessage({
          kind: "taskAction",
          taskId: t.id,
          action: t.status === "running" ? "pause" : "resume",
        });
      };
      row.append(name, btn);
      taskList.appendChild(row);
    }
  }
}

async function refresh() {
  const state = (await chrome.runtime.sendMessage({ kind: "getState" })) as PopupState;
  if (state) render(state);
}

pairBtn.onclick = () => {
  pairError.classList.add("hidden");
  void chrome.runtime.sendMessage({ kind: "pair", code: pairInput.value });
};

toggleIntercept.onchange = () => {
  void chrome.runtime.sendMessage({
    kind: "updateSettings",
    patch: { enabled: toggleIntercept.checked },
  });
};

toggleOverlay.onchange = () => {
  void chrome.runtime.sendMessage({
    kind: "updateSettings",
    patch: { showVideoOverlay: toggleOverlay.checked },
  });
};

chrome.runtime.onMessage.addListener((msg) => {
  if (msg?.kind === "pairResult") {
    if (msg.ok) {
      void refresh();
    } else {
      pairError.textContent = msg.error ?? "Invalid pairing code";
      pairError.classList.remove("hidden");
    }
  }
});

void refresh();
