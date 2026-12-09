import { fireEvent, render, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
const listenMock = vi.fn(async (..._args: unknown[]) => () => {});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: (...args: unknown[]) => listenMock(...args),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(async () => null),
}));

import { MainWindow } from "./MainWindow";
import { useEngineStore } from "@/stores/useEngineStore";

describe("MainWindow MP4 / MP3 format selector regressions", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    listenMock.mockClear();
    useEngineStore.setState({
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
    });

    invokeMock.mockImplementation(async (cmd: string) => {
      switch (cmd) {
        case "list_tasks":
        case "list_queues":
          return [];
        case "list_categories":
          return [];
        case "get_settings":
          return {
            defaultFolder: "C:\\Downloads",
            defaultConnections: 8,
            maxConcurrentDownloads: 3,
            conflictPolicy: "autoRename",
            speedLimitBps: 0,
            theme: "dark",
            clipboardMonitorEnabled: false,
            minimizeToTrayOnClose: true,
            browserBridgeEnabled: true,
            pairingCode: "VDM-1234-5678",
            bridgeToken: "tok_test",
            githubMirrorPrefix: "",
            securityScanEnabled: true,
            securityHashLookupEnabled: true,
            securityDeepAvForExecutables: true,
            virustotalApiKey: "",
          };
        case "get_bridge_status":
          return { listeningPort: 17320, connectedClients: 0 };
        case "get_toolchain_status":
          return { ytdlpPath: "C:\\bin\\yt-dlp.exe", ffmpegPath: "C:\\bin\\ffmpeg.exe" };
        case "add_task":
          return { id: "tsk_yt_1" };
        case "lookup_spotify_preview":
          return "About You The 1975";
        case "open_search_in_browser":
          return null;
        case "inspect_instagram_grid":
          return {
            mode: "profile",
            username: "studio_bali",
            sourceUrl: "https://www.instagram.com/studio_bali/",
            totalItems: 1,
            notice: null,
            items: [
              {
                id: "1001",
                shortcode: "CAROUSEL1",
                postUrl: "https://www.instagram.com/p/CAROUSEL1/",
                downloadUrl: "https://www.instagram.com/p/CAROUSEL1/",
                thumbnailUrl: "https://scontent.cdninstagram.com/thumb1.jpg",
                thumbnailDataUrl: null,
                kind: "carousel",
                slideCount: 3,
                caption: "Bali carousel",
                suggestedFilename: "studio_bali_CAROUSEL1.jpg",
                slides: [],
              },
            ],
          };
        default:
          return null;
      }
    });
  });

  it("preserves chosen MP3/MP4 format BEFORE pasting a URL and sends selected mediaFormat on YouTube download", async () => {
    const { getByLabelText, getByPlaceholderText, getByText } = render(
      <MainWindow />,
    );

    const select = (await waitFor(() =>
      getByLabelText("Output format"),
    )) as HTMLSelectElement;

    // 1. User selects Audio MP3 BEFORE pasting any URL — must NOT snap back to "auto"!
    fireEvent.change(select, { target: { value: "audioMp3" } });
    expect(select.value).toBe("audioMp3");

    // 2. User pastes a YouTube link -> 1-click format pills appear & Audio MP3 stays selected
    const urlInput = getByPlaceholderText(/Paste any download link/i);
    fireEvent.change(urlInput, {
      target: { value: "https://youtu.be/pyf8cbqyfPs?si=8gQBC93rsQH8ueNm" },
    });
    expect(select.value).toBe("audioMp3");
    expect(getByText("Best MP4")).toBeTruthy();
    expect(getByText("Audio MP3")).toBeTruthy();

    // 3. Clicking 1080p MP4 pill updates the selector immediately
    fireEvent.click(getByText("1080p MP4"));
    expect(select.value).toBe("video1080p");

    // 4. Clicking Audio MP3 pill and pressing Download sends mediaFormat: "audioMp3"
    fireEvent.click(getByText("Audio MP3"));
    fireEvent.click(getByText("Download"));

    await waitFor(() => {
      const addCall = invokeMock.mock.calls.find((c) => c[0] === "add_task");
      expect(addCall).toBeDefined();
      const opts = (addCall![1] as { options: { url: string; mediaFormat: string } })
        .options;
      expect(opts.url).toBe("https://youtu.be/pyf8cbqyfPs?si=8gQBC93rsQH8ueNm");
      expect(opts.mediaFormat).toBe("audioMp3");
    });

    // 5. Pasting a direct .zip file disables the media format picker
    fireEvent.change(urlInput, {
      target: { value: "https://example.com/archive.zip" },
    });
    expect(select.disabled).toBe(true);
    expect(select.value).toBe("auto");

    // 6. Pasting a Spotify DRM link keeps Download disabled and offers Search on YouTube shortcut
    fireEvent.change(urlInput, {
      target: {
        value:
          "https://open.spotify.com/intl-id/track/3hEfpBHxgieRLz4t3kLNEg?si=400b12ce51f047b1",
      },
    });
    expect(getByText("Spotify (DRM protected)")).toBeTruthy();
    fireEvent.click(getByText("Search on YouTube"));
    await waitFor(() => {
      const openCall = invokeMock.mock.calls.find(
        (c) => c[0] === "open_search_in_browser",
      );
      expect(openCall).toBeDefined();
      expect(openCall![1]).toEqual({
        provider: "youtube",
        query: "About You The 1975",
      });
    });
  });

  it("opens Instagram Grid modal automatically when downloading an Instagram profile URL", async () => {
    const { getByPlaceholderText, getByText } = render(<MainWindow />);

    const urlInput = await waitFor(() =>
      getByPlaceholderText(/Paste any download link/i),
    );
    fireEvent.change(urlInput, {
      target: { value: "https://www.instagram.com/studio_bali/" },
    });

    expect(getByText("Open IG Grid")).toBeTruthy();
    fireEvent.click(getByText("Download"));

    await waitFor(() => {
      expect(getByText("Instagram Grid & Carousel Picker")).toBeTruthy();
      expect(getByText("3 slides")).toBeTruthy();
      expect(getByText("Bali carousel")).toBeTruthy();
    });
  });

  it("shows live extracting spinner and stage label while a media task is preparing", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "list_tasks") {
        return [
          {
            id: "tsk_ig_1",
            url: "https://www.instagram.com/reel/ABC123/",
            refererUrl: null,
            filename: "instagram_ABC123.mp4",
            outputFolder: "C:\\Downloads",
            categoryId: "video",
            queueId: null,
            packId: "ytdlp",
            mediaFormat: "videoBest",
            status: "running",
            totalSize: null,
            downloadedBytes: 0,
            speedBps: 0,
            speedLimitBps: 0,
            etaSeconds: null,
            supportsRange: false,
            connections: 8,
            headers: {},
            etag: null,
            lastModified: null,
            errorMessage: null,
            checksums: {},
            securityReport: null,
            description: "",
            createdAt: 1700000000,
            updatedAt: 1700000000,
            completedAt: null,
            segments: [],
          },
        ];
      }
      if (cmd === "list_categories" || cmd === "list_queues") return [];
      if (cmd === "get_bridge_status")
        return { listeningPort: 17320, connectedClients: 0 };
      if (cmd === "get_toolchain_status")
        return { ytdlpPath: "C:\\bin\\yt-dlp.exe", ffmpegPath: "C:\\bin\\ffmpeg.exe" };
      if (cmd === "get_settings")
        return {
          defaultFolder: "C:\\Downloads",
          defaultConnections: 8,
          maxConcurrentDownloads: 3,
          conflictPolicy: "autoRename",
          speedLimitBps: 0,
          theme: "dark",
          clipboardMonitorEnabled: false,
          minimizeToTrayOnClose: true,
          browserBridgeEnabled: true,
          pairingCode: "VDM-1234-5678",
          bridgeToken: "tok_test",
          githubMirrorPrefix: "",
          securityScanEnabled: true,
          securityHashLookupEnabled: true,
          securityDeepAvForExecutables: true,
          virustotalApiKey: "",
        };
      return null;
    });

    const { getByText } = render(<MainWindow />);

    await waitFor(() => {
      expect(getByText("Extracting...")).toBeTruthy();
      expect(getByText("Preparing...")).toBeTruthy();
    });

    fireEvent.click(getByText("instagram_ABC123.mp4"));

    await waitFor(() => {
      expect(getByText("Extracting media stream & formats...")).toBeTruthy();
    });
  });
});
