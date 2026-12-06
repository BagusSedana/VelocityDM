import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AddTaskOptionsDto,
  AppSettingsDto,
  CategoryDto,
  ChecksumAlgorithm,
  EngineEventDto,
  RemoteFileDto,
  TaskDto,
} from "@protocol/index";

interface EngineStore {
  tasks: TaskDto[];
  categories: CategoryDto[];
  settings: AppSettingsDto | null;
  selectedTaskIds: string[];
  activeFilter: string; // "all" | "unfinished" | "finished" | categoryId
  searchQuery: string;
  theme: "dark" | "light";
  initialized: boolean;
  errorBanner: string | null;

  init: () => Promise<void>;
  setActiveFilter: (filter: string) => void;
  setSearchQuery: (q: string) => void;
  setSelectedTaskIds: (ids: string[]) => void;
  toggleTheme: () => void;
  clearError: () => void;

  probeUrl: (url: string, headers?: Record<string, string>) => Promise<RemoteFileDto>;
  addTask: (options: AddTaskOptionsDto) => Promise<TaskDto>;
  startTask: (id: string) => Promise<void>;
  pauseTask: (id: string) => Promise<void>;
  pauseAll: () => Promise<void>;
  removeTask: (id: string, deleteFiles: boolean) => Promise<void>;
  verifyChecksum: (id: string, algorithm: ChecksumAlgorithm) => Promise<string>;
  relinkTask: (id: string, newUrl: string) => Promise<TaskDto>;
  openFile: (id: string) => Promise<void>;
  revealInExplorer: (id: string) => Promise<void>;
  openFileInfoWindow: (initialUrl?: string) => Promise<void>;
  openProgressWindow: (taskId: string) => Promise<void>;
  resolveCategoryFolder: (categoryId: string) => Promise<string>;
  listRecentFolders: () => Promise<string[]>;
  saveSettings: (settings: AppSettingsDto) => Promise<void>;
}

let unlistenEvents: UnlistenFn | null = null;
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
  settings: null,
  selectedTaskIds: [],
  activeFilter: "all",
  searchQuery: "",
  theme: "dark",
  initialized: false,
  errorBanner: null,

  init: async () => {
    if (get().initialized) return;
    if (initInFlight) return initInFlight;
    initInFlight = (async () => {
      try {
        const [tasks, categories, settings] = await Promise.all([
          invoke<TaskDto[]>("list_tasks"),
          invoke<CategoryDto[]>("list_categories"),
          invoke<AppSettingsDto>("get_settings"),
        ]);

        const resolvedTheme: "dark" | "light" =
          settings.theme === "light" ? "light" : "dark";
        applyThemeClass(resolvedTheme);

        set({
          tasks,
          categories,
          settings,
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
                  return {
                    tasks: state.tasks.map((t) =>
                      t.id === payload.task.id ? payload.task : t,
                    ),
                  };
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
                default:
                  return state;
              }
            });
          });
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

  verifyChecksum: async (id, algorithm) => {
    try {
      return await invoke<string>("verify_checksum", { id, algorithm });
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

  openFileInfoWindow: async (initialUrl) => {
    try {
      await invoke("open_file_info_window", { initialUrl: initialUrl ?? null });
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

  resolveCategoryFolder: (categoryId) =>
    invoke<string>("resolve_category_folder", { categoryId }),

  listRecentFolders: () => invoke<string[]>("list_recent_folders", { limit: 8 }),

  saveSettings: async (settings) => {
    try {
      await invoke("save_settings", { settings });
      set({ settings });
    } catch (err) {
      set({ errorBanner: String(err) });
    }
  },
}));
