import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AddTaskOptionsDto,
  AppSettingsDto,
  BatchResultDto,
  BridgeStatusDto,
  CategoryDto,
  ChecksumAlgorithm,
  DownloadQueueDto,
  EngineEventDto,
  MediaFormat,
  RemoteFileDto,
  SecurityReportDto,
  TaskDto,
  ToolchainStatusDto,
} from "@protocol/index";

interface EngineStore {
  tasks: TaskDto[];
  categories: CategoryDto[];
  queues: DownloadQueueDto[];
  settings: AppSettingsDto | null;
  bridgeStatus: BridgeStatusDto;
  toolchain: ToolchainStatusDto;
  selectedTaskIds: string[];
  activeFilter: string; // "all" | "unfinished" | "finished" | categoryId | "queue:<id>"
  searchQuery: string;
  theme: "dark" | "light";
  initialized: boolean;
  errorBanner: string | null;
  suppressedClipboardUrl: string | null;

  init: () => Promise<void>;
  setActiveFilter: (filter: string) => void;
  setSearchQuery: (q: string) => void;
  setSelectedTaskIds: (ids: string[]) => void;
  toggleTheme: () => void;
  clearError: () => void;
  suppressClipboardUrl: (url: string) => void;

  probeUrl: (url: string, headers?: Record<string, string>) => Promise<RemoteFileDto>;
  addTask: (options: AddTaskOptionsDto) => Promise<TaskDto>;
  addBatchTasks: (args: {
    urls: string[];
    outputFolder?: string | null;
    categoryId?: string | null;
    queueId?: string | null;
    connections?: number | null;
    startImmediately: boolean;
  }) => Promise<BatchResultDto>;
  setRelinkCaptureTask: (taskId: string | null) => Promise<void>;
  startTask: (id: string) => Promise<void>;
  pauseTask: (id: string) => Promise<void>;
  pauseAll: () => Promise<void>;
  removeTask: (id: string, deleteFiles: boolean) => Promise<void>;
  setTaskSpeedLimit: (id: string, limitBps: number) => Promise<TaskDto>;
  setGlobalSpeedLimit: (limitBps: number) => Promise<void>;
  setTaskQueue: (id: string, queueId: string | null) => Promise<TaskDto>;
  upsertQueue: (queue: DownloadQueueDto) => Promise<void>;
  deleteQueue: (id: string) => Promise<void>;
  startQueue: (id: string) => Promise<void>;
  stopQueue: (id: string) => Promise<void>;
  upsertCategory: (category: CategoryDto) => Promise<void>;
  verifyChecksum: (id: string, algorithm: ChecksumAlgorithm) => Promise<string>;
  rescanTaskSecurity: (id: string) => Promise<SecurityReportDto>;
  installYtDlp: () => Promise<ToolchainStatusDto>;
  relinkTask: (id: string, newUrl: string) => Promise<TaskDto>;
  openFile: (id: string) => Promise<void>;
  revealInExplorer: (id: string) => Promise<void>;
  openFileInfoWindow: (initialUrl?: string, initialFormat?: MediaFormat) => Promise<void>;
  openProgressWindow: (taskId: string) => Promise<void>;
  toggleDropBasketWindow: () => Promise<boolean>;
  resolveCategoryFolder: (categoryId: string) => Promise<string>;
  listRecentFolders: () => Promise<string[]>;
  saveSettings: (settings: AppSettingsDto) => Promise<void>;
  searchSpotifyInBrowser: (
    spotifyUrl: string,
    provider: "youtube" | "soundcloud",
  ) => Promise<string>;
}

let unlistenEvents: UnlistenFn | null = null;
let unlistenSettings: UnlistenFn | null = null;
let initInFlight: Promise<void> | null = null;

function applyThemeClass(theme: "dark" | "light") {
  const root = document.documentElement;
  if (theme === "dark") {
    root.classList.add("dark");
  } else {
    root.classList.remove("dark");
  }
}

export const useEngineStore = create<EngineStore>((set, get) => ({
  tasks: [],
  categories: [],
  queues: [],
  settings: null,
  bridgeStatus: { listeningPort: null, connectedClients: 0 },
  toolchain: { ytdlpPath: null, ffmpegPath: null },
  selectedTaskIds: [],
  activeFilter: "all",
  searchQuery: "",
  theme: "dark",
  initialized: false,
  errorBanner: null,
  suppressedClipboardUrl: null,

  init: async () => {
    if (get().initialized) return;
    if (initInFlight) return initInFlight;
    initInFlight = (async () => {
      try {
        const [tasks, categories, settings, queues, bridgeStatus, toolchain] =
          await Promise.all([
            invoke<TaskDto[]>("list_tasks"),
            invoke<CategoryDto[]>("list_categories"),
            invoke<AppSettingsDto>("get_settings"),
            invoke<DownloadQueueDto[]>("list_queues").catch(() => []),
            invoke<BridgeStatusDto>("get_bridge_status").catch(() => ({
              listeningPort: null,
              connectedClients: 0,
            })),
            invoke<ToolchainStatusDto>("get_toolchain_status").catch(() => ({
              ytdlpPath: null,
              ffmpegPath: null,
            })),
          ]);

        const resolvedTheme: "dark" | "light" =
          settings.theme === "light" ? "light" : "dark";
        applyThemeClass(resolvedTheme);

        set({
          tasks,
          categories,
          queues: queues ?? [],
          settings,
          bridgeStatus: bridgeStatus ?? {
            listeningPort: null,
            connectedClients: 0,
          },
          toolchain: toolchain ?? { ytdlpPath: null, ffmpegPath: null },
          theme: resolvedTheme,
          initialized: true,
        });

        if (!unlistenEvents) {
          unlistenEvents = await listen<EngineEventDto>("engine-event", (event) => {
            const payload = event.payload;
            set((state) => {
              switch (payload.type) {
                case "taskAdded":
                  return {
                    tasks: [
                      payload.task,
                      ...state.tasks.filter((t) => t.id !== payload.task.id),
                    ],
                  };
                case "taskUpdated":
                case "taskCompleted":
                case "taskFailed":
                  return {
                    tasks: state.tasks.map((t) =>
                      t.id === payload.task.id ? payload.task : t,
                    ),
                  };
                case "taskProgress":
                  return {
                    tasks: state.tasks.map((t) =>
                      t.id === payload.taskId
                        ? {
                            ...t,
                            status: payload.status,
                            downloadedBytes: payload.downloadedBytes,
                            totalSize: payload.totalSize ?? t.totalSize,
                            speedBps: payload.speedBps,
                            etaSeconds: payload.etaSeconds,
                            segments: payload.segments,
                          }
                        : t,
                    ),
                  };
                case "taskRemoved":
                  return {
                    tasks: state.tasks.filter((t) => t.id !== payload.taskId),
                    selectedTaskIds: state.selectedTaskIds.filter(
                      (id) => id !== payload.taskId,
                    ),
                  };
                case "categoriesUpdated":
                  return { categories: payload.categories };
                case "queuesUpdated":
                  return { queues: payload.queues };
                case "bridgeStatusChanged":
                  return {
                    bridgeStatus: {
                      listeningPort: payload.listeningPort,
                      connectedClients: payload.connectedClients,
                    },
                  };
                default:
                  return state;
              }
            });
          });
        }
        if (!unlistenSettings) {
          unlistenSettings = await listen<AppSettingsDto>(
            "settings-updated",
            (event) => {
              const nextSettings = event.payload;
              const nextTheme: "dark" | "light" =
                nextSettings.theme === "light" ? "light" : "dark";
              applyThemeClass(nextTheme);
              set({ settings: nextSettings, theme: nextTheme });
            },
          );
        }
      } catch (err) {
        set({ errorBanner: String(err), initialized: true });
      } finally {
        initInFlight = null;
      }
    })();
    return initInFlight;
  },

  setActiveFilter: (activeFilter) => set({ activeFilter }),
  setSearchQuery: (searchQuery) => set({ searchQuery }),
  setSelectedTaskIds: (selectedTaskIds) => set({ selectedTaskIds }),
  clearError: () => set({ errorBanner: null }),
  suppressClipboardUrl: (url) => set({ suppressedClipboardUrl: url }),

  toggleTheme: () => {
    const next: "dark" | "light" = get().theme === "dark" ? "light" : "dark";
    applyThemeClass(next);
    set({ theme: next });
    const current = get().settings;
    if (current) {
      void get().saveSettings({ ...current, theme: next });
    }
  },

  probeUrl: (url, headers) =>
    invoke<RemoteFileDto>("probe_url", { url, headers: headers ?? {} }),

  addTask: (options) => invoke<TaskDto>("add_task", { options }),

  addBatchTasks: async (args) => {
    const res = await invoke<BatchResultDto>("add_batch_tasks", {
      urls: args.urls,
      outputFolder: args.outputFolder ?? null,
      categoryId: args.categoryId ?? null,
      queueId: args.queueId ?? null,
      connections: args.connections ?? null,
      startImmediately: args.startImmediately,
    });
    if (res.failed.length > 0) {
      const sample = res.failed[0];
      set({
        errorBanner: `Batch: ${res.created.length} added, ${res.failed.length} failed (${sample.error})`,
      });
    }
    return res;
  },

  setRelinkCaptureTask: async (taskId) => {
    try {
      await invoke("set_relink_capture_task", { taskId });
    } catch {
      // ignore if bridge disabled
    }
  },

  startTask: async (id) => {
    try {
      await invoke("start_task", { id });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  pauseTask: async (id) => {
    try {
      await invoke("pause_task", { id });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  pauseAll: async () => {
    try {
      await invoke("pause_all");
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  removeTask: async (id, deleteFiles) => {
    try {
      await invoke("remove_task", { id, deleteFiles });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  setTaskSpeedLimit: async (id, limitBps) => {
    try {
      return await invoke<TaskDto>("set_task_speed_limit", { id, limitBps });
    } catch (err) {
      set({ errorBanner: String(err) });
      throw err;
    }
  },

  setGlobalSpeedLimit: async (limitBps) => {
    try {
      await invoke("set_global_speed_limit", { limitBps });
      const cur = get().settings;
      if (cur) set({ settings: { ...cur, speedLimitBps: limitBps } });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  setTaskQueue: async (id, queueId) => {
    try {
      return await invoke<TaskDto>("set_task_queue", { id, queueId });
    } catch (err) {
      set({ errorBanner: String(err) });
      throw err;
    }
  },

  upsertQueue: async (queue) => {
    try {
      await invoke("upsert_queue", { queue });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  deleteQueue: async (id) => {
    try {
      await invoke("delete_queue", { id });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  startQueue: async (id) => {
    try {
      await invoke("start_queue", { id });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  stopQueue: async (id) => {
    try {
      await invoke("stop_queue", { id });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  upsertCategory: async (category) => {
    try {
      await invoke("upsert_category", { category });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  verifyChecksum: async (id, algorithm) => {
    try {
      return await invoke<string>("verify_checksum", { id, algorithm });
    } catch (err) {
      set({ errorBanner: String(err) });
      throw err;
    }
  },

  rescanTaskSecurity: async (id) => {
    try {
      return await invoke<SecurityReportDto>("rescan_task_security", { id });
    } catch (err) {
      set({ errorBanner: String(err) });
      throw err;
    }
  },

  installYtDlp: async () => {
    try {
      const status = await invoke<ToolchainStatusDto>("install_ytdlp");
      set({ toolchain: status });
      return status;
    } catch (err) {
      set({ errorBanner: String(err) });
      throw err;
    }
  },

  relinkTask: async (id, newUrl) => {
    try {
      return await invoke<TaskDto>("relink_task", { id, newUrl, headers: {} });
    } catch (err) {
      set({ errorBanner: String(err) });
      throw err;
    }
  },

  openFile: async (id) => {
    try {
      await invoke("open_file", { id });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  revealInExplorer: async (id) => {
    try {
      await invoke("reveal_in_explorer", { id });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  openFileInfoWindow: async (initialUrl, initialFormat) => {
    try {
      await invoke("open_file_info_window", {
        initialUrl: initialUrl ?? null,
        initialFormat: initialFormat ?? null,
      });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  openProgressWindow: async (taskId) => {
    try {
      await invoke("open_progress_window", { taskId });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  toggleDropBasketWindow: () => invoke<boolean>("toggle_drop_basket_window"),

  resolveCategoryFolder: (categoryId) =>
    invoke<string>("resolve_category_folder", { categoryId }),

  listRecentFolders: () => invoke<string[]>("list_recent_folders", { limit: 8 }),

  saveSettings: async (settings) => {
    try {
      await invoke("save_settings", { settings });
      applyThemeClass(settings.theme === "light" ? "light" : "dark");
      set({
        settings,
        theme: settings.theme === "light" ? "light" : "dark",
      });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },

  searchSpotifyInBrowser: async (spotifyUrl, provider) => {
    try {
      const query = await invoke<string>("lookup_spotify_preview", {
        url: spotifyUrl,
      });
      await invoke("open_search_in_browser", { provider, query });
      return query;
    } catch (err) {
      set({ errorBanner: String(err) });
      throw err;
    }
  },
}));
