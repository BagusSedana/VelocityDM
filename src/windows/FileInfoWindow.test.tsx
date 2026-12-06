import { fireEvent, render, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
const listenMock = vi.fn(async (..._args: unknown[]) => () => {});
const closeMock = vi.fn(async () => {});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ close: closeMock }),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(async () => null),
}));

import { FileInfoWindow } from "./FileInfoWindow";
import { useEngineStore } from "@/stores/useEngineStore";

describe("FileInfoWindow & store regressions (Finding #4)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    listenMock.mockClear();
    closeMock.mockClear();
    useEngineStore.setState({
      tasks: [],
      categories: [],
      settings: null,
      selectedTaskIds: [],
      activeFilter: "all",
      searchQuery: "",
      theme: "dark",
      initialized: false,
      errorBanner: null,
    });

    invokeMock.mockImplementation(async (cmd: string) => {
      switch (cmd) {
        case "list_tasks":
          return [];
        case "list_categories":
          return [
            {
              id: "video",
              name: "Video",
              extensions: ["mp4"],
              folderTemplate: "{default}/Video",
              isBuiltin: true,
            },
            {
              id: "general",
              name: "General",
              extensions: [],
              folderTemplate: "{default}",
              isBuiltin: true,
            },
          ];
        case "get_settings":
          return {
            defaultFolder: "C:\\Downloads",
            defaultConnections: 8,
            maxConcurrentDownloads: 3,
            conflictPolicy: "autoRename",
            speedLimitBps: 0,
            theme: "dark",
          };
        case "list_recent_folders":
          return [];
        case "add_task":
          return { id: "tsk_new" };
        case "relink_task":
          throw new Error("Relink rejected: file size mismatch");
        case "verify_checksum":
          throw new Error("I/O error: file missing");
        default:
          return null;
      }
    });
  });

  it("allows clearing Save in folder without snapping back to defaultFolder and sends null categoryId when untouched", async () => {
    const { getByPlaceholderText, getByText, container } = render(
      <FileInfoWindow />,
    );

    const folderInput = await waitFor(() => {
      const input = container.querySelector(
        "input[list='recent-folders-list']",
      ) as HTMLInputElement;
      expect(input.value).toBe("C:\\Downloads");
      return input;
    });

    // Clearing the folder input MUST stay empty instead of snapping back!
    fireEvent.change(folderInput, { target: { value: "" } });
    expect(folderInput.value).toBe("");

    const urlInput = getByPlaceholderText("https://example.com/archive.zip");
    fireEvent.change(urlInput, {
      target: { value: "https://example.com/movie.mp4" },
    });

    fireEvent.click(getByText("Start download"));

    await waitFor(() => {
      const addCall = invokeMock.mock.calls.find((c) => c[0] === "add_task");
      expect(addCall).toBeDefined();
      const opts = (addCall![1] as { options: { categoryId: string | null } }).options;
      expect(opts.categoryId).toBeNull();
    });
  });

  it("surfaces relinkTask and verifyChecksum rejections into errorBanner and deduplicates concurrent init()", async () => {
    await Promise.all([useEngineStore.getState().init(), useEngineStore.getState().init()]);
    const listTaskCalls = invokeMock.mock.calls.filter((c) => c[0] === "list_tasks");
    expect(listTaskCalls.length).toBe(1);

    await expect(
      useEngineStore.getState().relinkTask("tsk_1", "https://example.com/other.bin"),
    ).rejects.toThrow();
    expect(useEngineStore.getState().errorBanner).toContain("file size mismatch");

    useEngineStore.getState().clearError();
    await expect(
      useEngineStore.getState().verifyChecksum("tsk_1", "sha256"),
    ).rejects.toThrow();
    expect(useEngineStore.getState().errorBanner).toContain("file missing");
  });
});
