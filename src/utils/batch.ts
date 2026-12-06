const MAX_BATCH_URLS = 500;
const RANGE_PATTERN = /\[(\d+)-(\d+)\]|\[([a-zA-Z])-([a-zA-Z])\]/;

function expandSingleLine(line: string, limit: number): string[] {
  const match = RANGE_PATTERN.exec(line);
  if (!match) return [line];

  const out: string[] = [];
  const prefix = line.slice(0, match.index);
  const suffix = line.slice(match.index + match[0].length);

  if (match[1] !== undefined && match[2] !== undefined) {
    const startStr = match[1];
    const endStr = match[2];
    const padWidth = startStr.startsWith("0") ? startStr.length : 0;
    const start = Number.parseInt(startStr, 10);
    const end = Number.parseInt(endStr, 10);
    if (Number.isNaN(start) || Number.isNaN(end) || start > end) {
      return [line];
    }
    for (let n = start; n <= end && out.length < limit; n++) {
      const token = padWidth > 0 ? String(n).padStart(padWidth, "0") : String(n);
      out.push(`${prefix}${token}${suffix}`);
    }
    return out;
  }

  if (match[3] !== undefined && match[4] !== undefined) {
    const a = match[3];
    const b = match[4];
    const sameCase =
      (a >= "a" && a <= "z" && b >= "a" && b <= "z") ||
      (a >= "A" && a <= "Z" && b >= "A" && b <= "Z");
    const startCode = a.charCodeAt(0);
    const endCode = b.charCodeAt(0);
    if (!sameCase || startCode > endCode) return [line];
    for (let c = startCode; c <= endCode && out.length < limit; c++) {
      out.push(`${prefix}${String.fromCharCode(c)}${suffix}`);
    }
    return out;
  }

  return [line];
}

export function expandBatchInput(raw: string, maxItems = MAX_BATCH_URLS): string[] {
  const seen = new Set<string>();
  const result: string[] = [];

  for (const rawLine of raw.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    if (!line.startsWith("http://") && !line.startsWith("https://")) continue;

    const remaining = maxItems - result.length;
    if (remaining <= 0) break;

    for (const expanded of expandSingleLine(line, remaining)) {
      if (!seen.has(expanded)) {
        seen.add(expanded);
        result.push(expanded);
      }
      if (result.length >= maxItems) break;
    }
  }

  return result;
}
