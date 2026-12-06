import { describe, expect, it } from "vitest";
import { expandBatchInput } from "./batch";

describe("expandBatchInput", () => {
  it("expands zero-padded numeric ranges like [001-005]", () => {
    const urls = expandBatchInput("https://cdn.example.com/part_[001-004].zip");
    expect(urls).toEqual([
      "https://cdn.example.com/part_001.zip",
      "https://cdn.example.com/part_002.zip",
      "https://cdn.example.com/part_003.zip",
      "https://cdn.example.com/part_004.zip",
    ]);
  });

  it("expands single-character alphabetic ranges like [a-c]", () => {
    const urls = expandBatchInput("https://cdn.example.com/vol_[a-c].rar");
    expect(urls).toEqual([
      "https://cdn.example.com/vol_a.rar",
      "https://cdn.example.com/vol_b.rar",
      "https://cdn.example.com/vol_c.rar",
    ]);
  });

  it("parses multiline URL lists, ignores blank/comment lines, and deduplicates", () => {
    const raw = `
      # Comment line
      https://example.com/a.iso
      https://example.com/b.iso
      https://example.com/a.iso
      not-a-url
    `;
    expect(expandBatchInput(raw)).toEqual([
      "https://example.com/a.iso",
      "https://example.com/b.iso",
    ]);
  });

  it("caps overly large ranges safely at 500 items and ignores mixed-case letter ranges like [Z-a]", () => {
    const urls = expandBatchInput("https://example.com/f_[1-9999].bin");
    expect(urls.length).toBe(500);
    expect(expandBatchInput("https://example.com/part_[Z-a].bin")).toEqual([
      "https://example.com/part_[Z-a].bin",
    ]);
  });
});
