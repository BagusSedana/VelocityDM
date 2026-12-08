import { describe, expect, it } from "vitest";
import { detectUrlSource } from "./url-detect";

describe("detectUrlSource", () => {
  it("identifies Google Drive, YouTube, SoundCloud, HLS, direct links, and flags Spotify DRM", () => {
    expect(
      detectUrlSource("https://drive.google.com/file/d/1AbC_123/view?usp=sharing"),
    ).toEqual({ label: "Google Drive", kind: "gdrive" });

    expect(
      detectUrlSource("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
    ).toEqual({ label: "YouTube", kind: "media" });

    expect(
      detectUrlSource("https://soundcloud.com/artist/track-name"),
    ).toEqual({ label: "SoundCloud", kind: "media" });

    expect(
      detectUrlSource("https://cdn.example.com/live/master.m3u8?token=1"),
    ).toEqual({ label: "HLS stream", kind: "hls" });

    expect(
      detectUrlSource("https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT"),
    ).toEqual({ label: "Spotify (DRM protected)", kind: "drm_unsupported" });

    expect(
      detectUrlSource("https://releases.ubuntu.com/24.04/ubuntu.iso"),
    ).toEqual({ label: "Direct link", kind: "direct" });

    expect(detectUrlSource("not-a-url")).toBeNull();
  });

  it("identifies Pinterest regional domains and pin.it shortlinks without catching pinimg direct CDN files", () => {
    expect(
      detectUrlSource("https://www.pinterest.com/pin/123456789/"),
    ).toEqual({ label: "Pinterest", kind: "media" });

    expect(
      detectUrlSource("https://id.pinterest.com/pin/987654321/"),
    ).toEqual({ label: "Pinterest", kind: "media" });

    expect(
      detectUrlSource("https://www.pinterest.co.uk/pin/111222333/"),
    ).toEqual({ label: "Pinterest", kind: "media" });

    expect(detectUrlSource("https://pin.it/3AbCdEfGh")).toEqual({
      label: "Pinterest",
      kind: "media",
    });

    expect(
      detectUrlSource("https://i.pinimg.com/originals/ab/cd/ef/pic.jpg"),
    ).toEqual({ label: "Direct link", kind: "direct" });

    expect(
      detectUrlSource("https://pinterest.evil.com/pin/123"),
    ).toEqual({ label: "Direct link", kind: "direct" });
  });

  it("distinguishes Instagram profile URLs from carousel/post and reel URLs", () => {
    expect(
      detectUrlSource("https://www.instagram.com/pukat.denpasar/"),
    ).toEqual({ label: "Instagram Profile", kind: "media" });

    expect(
      detectUrlSource("https://www.instagram.com/p/C9xAbCdEfGh/"),
    ).toEqual({ label: "Instagram", kind: "media" });

    expect(
      detectUrlSource("https://www.instagram.com/user123/reel/DR123456/"),
    ).toEqual({ label: "Instagram", kind: "media" });
  });
});
