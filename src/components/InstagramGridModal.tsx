import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  ArrowLeft,
  Check,
  Clock,
  Download,
  Film,
  FolderOpen,
  Image as ImageIcon,
  Layers,
  LayoutGrid,
  Loader2,
  X,
} from "lucide-react";
import type {
  InstagramGridItemDto,
  InstagramGridResponseDto,
} from "@protocol/index";
import { useEngineStore } from "@/stores/useEngineStore";

type FilterKind = "all" | "carousel" | "video" | "photo";

const BROWSER_OPTIONS = [
  { value: "", label: "Public (no login)" },
  { value: "chrome", label: "Chrome session" },
  { value: "safari", label: "Safari session" },
  { value: "brave", label: "Brave session" },
  { value: "edge", label: "Edge session" },
  { value: "firefox", label: "Firefox session" },
] as const;

export function InstagramGridModal({
  initialUrl,
  onClose,
}: {
  initialUrl?: string;
  onClose: () => void;
}) {
  const { settings, addTask } = useEngineStore();
  const [inputUrl, setInputUrl] = useState(initialUrl?.trim() ?? "");
  const [browserCookies, setBrowserCookies] = useState("");
  const [cookieHeader, setCookieHeader] = useState("");
  const [showCookieField, setShowCookieField] = useState(false);
  const [outputFolder, setOutputFolder] = useState(settings?.defaultFolder ?? "");

  const [loading, setLoading] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [grid, setGrid] = useState<InstagramGridResponseDto | null>(null);
  const [parentGrid, setParentGrid] = useState<InstagramGridResponseDto | null>(null);
  const [filterKind, setFilterKind] = useState<FilterKind>("all");
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [submitting, setSubmitting] = useState(false);
  const [submitStatus, setSubmitStatus] = useState<string | null>(null);

  const loadGrid = async (
    targetInput: string,
    preserveParent?: InstagramGridResponseDto | null,
  ) => {
    const clean = targetInput.trim();
    if (!clean) return;
    setLoading(true);
    setLoadError(null);
    setSubmitStatus(null);
    try {
      const res = await invoke<InstagramGridResponseDto>("inspect_instagram_grid", {
        input: clean,
        browserCookies: browserCookies || null,
        cookieHeader: cookieHeader.trim() || null,
      });
      setParentGrid(preserveParent ?? null);
      setGrid(res);
      setFilterKind("all");
      // Auto-select all slides when inspecting a single carousel post for 1-click download
      if (res.mode === "carousel" || res.mode === "post") {
        setSelectedIds(res.items.map((item) => item.id));
      } else {
        setSelectedIds([]);
      }
    } catch (err) {
      setLoadError(String(err));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (initialUrl && initialUrl.trim().length > 0) {
      void loadGrid(initialUrl.trim(), null);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const visibleItems = useMemo(() => {
    if (!grid) return [];
    if (filterKind === "all") return grid.items;
    return grid.items.filter((item) => item.kind === filterKind);
  }, [grid, filterKind]);

  const counts = useMemo(() => {
    const items = grid?.items ?? [];
    return {
      all: items.length,
      carousel: items.filter((i) => i.kind === "carousel").length,
      video: items.filter((i) => i.kind === "video").length,
      photo: items.filter((i) => i.kind === "photo").length,
    };
  }, [grid]);

  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds]);

  const toggleSelect = (id: string) => {
    setSelectedIds((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id],
    );
  };

  const handleSelectAllVisible = () => {
    setSelectedIds((prev) => {
      const merged = new Set(prev);
      for (const item of visibleItems) {
        merged.add(item.id);
      }
      return Array.from(merged);
    });
  };

  const handleClearSelection = () => {
    setSelectedIds([]);
  };

  const handleInspectCarouselSlides = (item: InstagramGridItemDto) => {
    if (!grid) return;
    if (item.slides.length > 0) {
      const slideItems: InstagramGridItemDto[] = item.slides.map((s) => ({
        id: `${item.shortcode}_slide_${String(s.index).padStart(2, "0")}`,
        shortcode: item.shortcode,
        postUrl: item.postUrl,
        downloadUrl: s.mediaUrl,
        thumbnailUrl: s.thumbnailUrl,
        thumbnailDataUrl: s.thumbnailDataUrl ?? item.thumbnailDataUrl,
        kind: s.isVideo ? "video" : "photo",
        slideCount: 1,
        caption: item.caption
          ? `Slide ${s.index} — ${item.caption}`
          : `Slide ${s.index}`,
        suggestedFilename: s.suggestedFilename,
        slides: [s],
      }));
      setParentGrid(grid);
      setGrid({
        mode: slideItems.length > 1 ? "carousel" : "post",
        username: grid.username,
        sourceUrl: item.postUrl,
        totalItems: slideItems.length,
        notice: null,
        items: slideItems,
      });
      setFilterKind("all");
      setSelectedIds(slideItems.map((i) => i.id));
      return;
    }
    setInputUrl(item.postUrl);
    void loadGrid(item.postUrl, grid);
  };

  const handleBackToProfile = () => {
    if (!parentGrid) return;
    setGrid(parentGrid);
    setParentGrid(null);
    setFilterKind("all");
    setSelectedIds([]);
    setInputUrl(parentGrid.sourceUrl);
  };

  const handleBrowseFolder = async () => {
    const picked = await openDialog({
      directory: true,
      multiple: false,
      defaultPath: outputFolder || undefined,
    });
    if (typeof picked === "string" && picked.length > 0) {
      setOutputFolder(picked);
    }
  };

  const handleDownloadSelected = async (startImmediately: boolean) => {
    if (!grid || selectedIds.length === 0 || submitting) return;
    const picked = grid.items.filter((item) => selectedSet.has(item.id));
    if (picked.length === 0) return;

    setSubmitting(true);
    setLoadError(null);
    setSubmitStatus(null);

    const folder = outputFolder.trim() || null;
    const igHeaders: Record<string, string> = {
      Referer: "https://www.instagram.com/",
    };
    if (cookieHeader.trim()) {
      igHeaders.Cookie = cookieHeader.trim();
    }

    type QueueEntry = {
      url: string;
      filename: string | null;
      description: string;
    };
    const entries: QueueEntry[] = [];

    for (const item of picked) {
      if (grid.mode === "profile" && item.kind === "carousel" && item.slides.length > 0) {
        for (const slide of item.slides) {
          entries.push({
            url: slide.mediaUrl,
            filename: slide.suggestedFilename || null,
            description: `Instagram @${grid.username} (${item.shortcode} slide ${slide.index})`,
          });
        }
      } else {
        const isDirectCdn = !item.downloadUrl.includes("instagram.com/");
        entries.push({
          url: item.downloadUrl,
          filename: isDirectCdn ? item.suggestedFilename || null : null,
          description: `Instagram @${grid.username} (${item.shortcode})`,
        });
      }
    }

    let createdCount = 0;
    let failedCount = 0;
    let firstError = "";

    try {
      for (let i = 0; i < entries.length; i += 4) {
        const chunk = entries.slice(i, i + 4);
        const results = await Promise.allSettled(
          chunk.map((entry) =>
            addTask({
              url: entry.url,
              refererUrl: "https://www.instagram.com/",
              filename: entry.filename,
              outputFolder: folder,
              mediaFormat: "auto",
              headers: igHeaders,
              description: entry.description,
              startImmediately,
            }),
          ),
        );
        for (const r of results) {
          if (r.status === "fulfilled") {
            createdCount += 1;
          } else {
            failedCount += 1;
            if (!firstError) firstError = String(r.reason);
          }
        }
      }

      if (createdCount === 0 && failedCount > 0) {
        setLoadError(`Failed to queue ${failedCount} item(s): ${firstError}`);
        return;
      }
      if (failedCount > 0) {
        setSubmitStatus(
          `Queued ${createdCount} item(s), ${failedCount} failed (${firstError}).`,
        );
        return;
      }
      onClose();
    } catch (err) {
      setLoadError(String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
      <div
        className="flex max-h-[90vh] w-full max-w-4xl flex-col rounded-lg border shadow-2xl"
        style={{
          backgroundColor: "var(--bg-canvas)",
          borderColor: "var(--border-strong)",
        }}
      >
        {/* Header */}
        <div
          className="flex items-center justify-between border-b px-4 py-3"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-subtle)",
          }}
        >
          <span className="flex items-center gap-2 font-semibold">
            <LayoutGrid size={16} style={{ color: "var(--accent)" }} />
            Instagram Grid &amp; Carousel Picker
          </span>
          <button
            type="button"
            aria-label="Close Instagram grid"
            onClick={onClose}
            className="rounded p-1 hover:bg-[var(--bg-hover)]"
          >
            <X size={15} />
          </button>
        </div>

        {/* Input & Session Bar */}
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void loadGrid(inputUrl, null);
          }}
          className="space-y-2 border-b px-4 py-3"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <div className="flex flex-wrap items-center gap-2">
            <input
              type="text"
              value={inputUrl}
              onChange={(e) => setInputUrl(e.target.value)}
              placeholder="Paste Instagram profile URL, @username, or carousel /p/... link"
              className="min-w-[240px] flex-1 rounded-md border px-3 py-1.5 text-[12.5px] focus:outline-none"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            />
            <select
              aria-label="Browser session"
              value={browserCookies}
              onChange={(e) => setBrowserCookies(e.target.value)}
              className="rounded-md border px-2.5 py-1.5 text-[12px]"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            >
              {BROWSER_OPTIONS.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
            <button
              type="submit"
              disabled={loading || !inputUrl.trim()}
              className="inline-flex items-center gap-1.5 rounded-md px-3.5 py-1.5 text-[12.5px] font-semibold text-white disabled:opacity-45"
              style={{ backgroundColor: "var(--accent)" }}
            >
              {loading ? (
                <Loader2 size={14} className="animate-spin" />
              ) : (
                <LayoutGrid size={14} />
              )}
              {loading ? "Loading..." : "Load grid"}
            </button>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2 text-[11.5px] opacity-80">
            <span>
              Paste 1 profile link to browse all posts &amp; carousels at once, or 1 carousel link to pick individual slides.
            </span>
            <button
              type="button"
              onClick={() => setShowCookieField((v) => !v)}
              className="underline hover:opacity-100"
            >
              {showCookieField ? "Hide custom cookie" : "Optional: paste Cookie header"}
            </button>
          </div>

          {showCookieField && (
            <input
              type="password"
              value={cookieHeader}
              onChange={(e) => setCookieHeader(e.target.value)}
              placeholder="Optional raw Cookie header (e.g. sessionid=...; csrftoken=...)"
              className="w-full rounded-md border px-3 py-1.5 text-[12px] focus:outline-none"
              style={{
                backgroundColor: "var(--bg-surface)",
                borderColor: "var(--border-strong)",
              }}
            />
          )}
        </form>

        {/* Body */}
        <div className="flex-1 space-y-3 overflow-y-auto p-4">
          {loadError && (
            <div
              className="rounded-md border px-3 py-2 text-[12px]"
              style={{
                borderColor: "var(--crimson)",
                color: "var(--crimson)",
                backgroundColor: "rgba(220, 38, 38, 0.1)",
              }}
            >
              {loadError}
            </div>
          )}

          {submitStatus && (
            <div
              className="rounded-md border px-3 py-2 text-[12px]"
              style={{
                borderColor: "var(--accent)",
                color: "var(--accent)",
                backgroundColor: "var(--accent-soft)",
              }}
            >
              {submitStatus}
            </div>
          )}

          {grid && (
            <>
              {/* Filter + Selection Strip */}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2">
                  {parentGrid && (
                    <button
                      type="button"
                      onClick={handleBackToProfile}
                      className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[12px] font-medium hover:bg-[var(--bg-hover)]"
                      style={{ borderColor: "var(--border-strong)" }}
                    >
                      <ArrowLeft size={13} />
                      Back to @{parentGrid.username}
                    </button>
                  )}
                  <span className="text-[13px] font-semibold">
                    @{grid.username} · {grid.totalItems}{" "}
                    {grid.mode === "profile" ? "posts" : "slides"}
                  </span>
                </div>

                <div className="flex flex-wrap items-center gap-1.5">
                  {(
                    [
                      ["all", `All (${counts.all})`],
                      ["carousel", `Carousels (${counts.carousel})`],
                      ["video", `Videos (${counts.video})`],
                      ["photo", `Photos (${counts.photo})`],
                    ] as const
                  )
                    .filter(([k]) => k === "all" || counts[k] > 0)
                    .map(([k, label]) => (
                      <button
                        key={k}
                        type="button"
                        onClick={() => setFilterKind(k)}
                        className="rounded-full border px-2.5 py-0.5 text-[11.5px] font-medium transition-colors"
                        style={
                          filterKind === k
                            ? {
                                backgroundColor: "var(--accent)",
                                borderColor: "var(--accent)",
                                color: "#ffffff",
                              }
                            : {
                                backgroundColor: "var(--bg-surface)",
                                borderColor: "var(--border-strong)",
                              }
                        }
                      >
                        {label}
                      </button>
                    ))}

                  <button
                    type="button"
                    onClick={handleSelectAllVisible}
                    className="ml-1 rounded-md border px-2.5 py-0.5 text-[11.5px] font-medium hover:bg-[var(--bg-hover)]"
                    style={{ borderColor: "var(--border-strong)" }}
                  >
                    Select all
                  </button>
                  <button
                    type="button"
                    onClick={handleClearSelection}
                    disabled={selectedIds.length === 0}
                    className="rounded-md border px-2.5 py-0.5 text-[11.5px] font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
                    style={{ borderColor: "var(--border-strong)" }}
                  >
                    Clear
                  </button>
                </div>
              </div>

              {grid.notice && (
                <div
                  className="rounded-md border px-3 py-1.5 text-[11.5px] opacity-85"
                  style={{
                    backgroundColor: "var(--bg-surface)",
                    borderColor: "var(--border-subtle)",
                  }}
                >
                  {grid.notice}
                </div>
              )}

              {/* 3-Column Instagram Visual Grid */}
              <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3">
                {visibleItems.map((item) => {
                  const isSelected = selectedSet.has(item.id);
                  const isCarouselCard =
                    grid.mode === "profile" &&
                    (item.kind === "carousel" || item.slides.length > 1);
                  return (
                    <div
                      key={item.id}
                      onClick={() => toggleSelect(item.id)}
                      role="button"
                      tabIndex={0}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          toggleSelect(item.id);
                        }
                      }}
                      className="group relative flex cursor-pointer flex-col overflow-hidden rounded-lg border transition-all"
                      style={{
                        backgroundColor: "var(--bg-surface)",
                        borderColor: isSelected
                          ? "var(--accent)"
                          : "var(--border-subtle)",
                        boxShadow: isSelected
                          ? "0 0 0 2px var(--accent)"
                          : undefined,
                      }}
                    >
                      <div className="relative aspect-square w-full overflow-hidden bg-black/30">
                        {item.thumbnailDataUrl ? (
                          <img
                            src={item.thumbnailDataUrl}
                            alt={item.caption || item.shortcode}
                            className="h-full w-full object-cover transition-transform duration-200 group-hover:scale-[1.02]"
                          />
                        ) : (
                          <div className="flex h-full w-full flex-col items-center justify-center gap-1.5 opacity-55">
                            {item.kind === "carousel" ? (
                              <Layers size={26} />
                            ) : item.kind === "video" ? (
                              <Film size={26} />
                            ) : (
                              <ImageIcon size={26} />
                            )}
                            <span className="text-[11px]">{item.shortcode}</span>
                          </div>
                        )}

                        {/* Selection checkbox */}
                        <div
                          className="absolute top-2 left-2 flex h-6 w-6 items-center justify-center rounded-full border shadow-sm"
                          style={
                            isSelected
                              ? {
                                  backgroundColor: "var(--accent)",
                                  borderColor: "var(--accent)",
                                  color: "#ffffff",
                                }
                              : {
                                  backgroundColor: "rgba(0,0,0,0.55)",
                                  borderColor: "rgba(255,255,255,0.7)",
                                  color: "transparent",
                                }
                          }
                        >
                          <Check size={14} strokeWidth={2.75} />
                        </div>

                        {/* Media type badge */}
                        <div className="absolute top-2 right-2 inline-flex items-center gap-1 rounded-full bg-black/70 px-2 py-0.5 text-[11px] font-medium text-white">
                          {item.kind === "carousel" ? (
                            <>
                              <Layers size={11} />
                              {item.slideCount > 1
                                ? `${item.slideCount} slides`
                                : "Carousel"}
                            </>
                          ) : item.kind === "video" ? (
                            <>
                              <Film size={11} />
                              Video
                            </>
                          ) : (
                            <>
                              <ImageIcon size={11} />
                              Photo
                            </>
                          )}
                        </div>
                      </div>

                      <div className="flex items-center justify-between gap-2 px-2.5 py-2 text-[11.5px]">
                        <span className="truncate opacity-85" title={item.caption || item.suggestedFilename}>
                          {item.caption || item.suggestedFilename}
                        </span>
                        {isCarouselCard && (
                          <button
                            type="button"
                            onClick={(e) => {
                              e.stopPropagation();
                              handleInspectCarouselSlides(item);
                            }}
                            className="shrink-0 rounded border px-2 py-0.5 text-[11px] font-medium hover:bg-[var(--bg-hover)]"
                            style={{ borderColor: "var(--border-strong)" }}
                          >
                            Slides
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </>
          )}

          {!grid && !loading && !loadError && (
            <div
              className="flex flex-col items-center justify-center rounded-lg border border-dashed px-6 py-12 text-center opacity-75"
              style={{ borderColor: "var(--border-strong)" }}
            >
              <LayoutGrid size={28} className="mb-2 opacity-60" />
              <p className="text-[13px] font-medium">
                Browse an entire Instagram profile or carousel in one grid
              </p>
              <p className="mt-1 max-w-md text-[12px] opacity-80">
                Paste a profile link (e.g. <code>https://www.instagram.com/username/</code>) or a carousel link (<code>/p/...</code>) above, then click <strong>Load grid</strong>.
              </p>
            </div>
          )}
        </div>

        {/* Footer */}
        <div
          className="flex flex-wrap items-center justify-between gap-2 border-t px-4 py-3"
          style={{
            backgroundColor: "var(--bg-surface)",
            borderColor: "var(--border-subtle)",
          }}
        >
          <div className="flex min-w-[220px] flex-1 items-center gap-1.5">
            <input
              type="text"
              value={outputFolder}
              onChange={(e) => setOutputFolder(e.target.value)}
              placeholder="Default download folder"
              className="w-full rounded-md border px-2.5 py-1 text-[12px]"
              style={{
                backgroundColor: "var(--bg-canvas)",
                borderColor: "var(--border-strong)",
              }}
            />
            <button
              type="button"
              onClick={() => void handleBrowseFolder()}
              className="inline-flex shrink-0 items-center gap-1 rounded-md border px-2.5 py-1 text-[12px] hover:bg-[var(--bg-hover)]"
              style={{ borderColor: "var(--border-strong)" }}
            >
              <FolderOpen size={13} />
              Browse
            </button>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={submitting || selectedIds.length === 0}
              onClick={() => void handleDownloadSelected(false)}
              className="inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-[12px] font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
              style={{ borderColor: "var(--border-strong)" }}
            >
              <Clock size={13} />
              Add to queue ({selectedIds.length})
            </button>
            <button
              type="button"
              disabled={submitting || selectedIds.length === 0}
              onClick={() => void handleDownloadSelected(true)}
              className="inline-flex items-center gap-1.5 rounded-md px-3.5 py-1.5 text-[12px] font-semibold text-white disabled:opacity-45"
              style={{ backgroundColor: "var(--accent)" }}
            >
              <Download size={13} />
              {submitting
                ? "Queuing..."
                : `Download selected (${selectedIds.length})`}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
