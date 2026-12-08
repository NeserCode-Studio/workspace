export interface DiffLine {
  kind: "equal" | "remove" | "add";
  text: string;
  before?: number;
  after?: number;
}

export interface DiffHunk {
  start: number;
  lines: DiffLine[];
  hiddenBefore: number;
}

export interface DiffTarget {
  side: "before" | "after";
  startLine: number;
  endLine: number;
}

export function diffTarget(hunk: DiffHunk): DiffTarget | null {
  const added = hunk.lines.filter((line) => line.kind === "add");
  const rows = added.length
    ? added
    : hunk.lines.filter((line) => line.kind === "remove");
  if (!rows.length) return null;
  const side = added.length ? "after" : "before";
  return { side, startLine: rows[0][side]!, endLine: rows.at(-1)![side]! };
}

// Keep comparison work bounded for large rewrites; unique shared lines split
// large ranges before the smaller ranges use an exact LCS comparison.
export function planDiff(before: string, after: string) {
  const split = (body: string) => (body ? body.split("\n") : []);
  const old = split(before),
    next = split(after);
  const lines: DiffLine[] = [];
  let remaining = 1_000_000;
  let coarse = false;
  const emit = (kind: DiffLine["kind"], a: number, b: number) => {
    lines.push({
      kind,
      text: kind === "add" ? next[b] : old[a],
      before: kind === "add" ? undefined : a + 1,
      after: kind === "remove" ? undefined : b + 1,
    });
  };
  function compare(
    a: number,
    endA: number,
    b: number,
    endB: number,
    depth = 0
  ) {
    while (a < endA && b < endB && old[a] === next[b]) emit("equal", a++, b++);
    let suffix = 0;
    while (
      a < endA - suffix &&
      b < endB - suffix &&
      old[endA - suffix - 1] === next[endB - suffix - 1]
    )
      suffix++;
    const x = endA - suffix,
      y = endB - suffix;
    if (a === x || b === y) {
      for (let i = a; i < x; i++) emit("remove", i, b);
      for (let j = b; j < y; j++) emit("add", a, j);
    } else if ((x - a + 1) * (y - b + 1) <= Math.min(remaining, 250_000)) {
      const width = y - b + 1,
        height = x - a + 1;
      remaining -= width * height;
      const lengths = new Uint32Array(width * height);
      for (let i = height - 2; i >= 0; i--)
        for (let j = width - 2; j >= 0; j--)
          lengths[i * width + j] =
            old[a + i] === next[b + j]
              ? lengths[(i + 1) * width + j + 1] + 1
              : Math.max(
                  lengths[(i + 1) * width + j],
                  lengths[i * width + j + 1]
                );
      let i = 0,
        j = 0;
      while (i < height - 1 || j < width - 1) {
        if (i < height - 1 && j < width - 1 && old[a + i] === next[b + j])
          emit("equal", a + i++, b + j++);
        else if (
          i < height - 1 &&
          (j === width - 1 ||
            lengths[(i + 1) * width + j] >= lengths[i * width + j + 1])
        )
          emit("remove", a + i++, b + j);
        else emit("add", a + i, b + j++);
      }
    } else if (depth < 12 && remaining > 0) {
      remaining -= x - a + y - b;
      const unique = (values: string[], start: number, end: number) => {
        const map = new Map<string, number>();
        for (let i = start; i < end; i++)
          map.set(values[i], map.has(values[i]) ? -1 : i);
        return map;
      };
      const left = unique(old, a, x),
        right = unique(next, b, y);
      const pairs = [...left].flatMap(([line, i]) => {
        const j = right.get(line);
        return i >= 0 && j !== undefined && j >= 0 ? [[i, j]] : [];
      });
      const tails: number[] = [],
        parents: number[] = [];
      pairs.forEach((pair, index) => {
        let lo = 0,
          hi = tails.length;
        while (lo < hi) {
          const mid = (lo + hi) >>> 1;
          if (pairs[tails[mid]][1] < pair[1]) lo = mid + 1;
          else hi = mid;
        }
        parents[index] = lo ? tails[lo - 1] : -1;
        tails[lo] = index;
      });
      const anchors: number[][] = [];
      for (let i = tails.at(-1) ?? -1; i >= 0; i = parents[i])
        anchors.push(pairs[i]);
      anchors.reverse();
      if (anchors.length) {
        for (const [i, j] of anchors) {
          compare(a, i, b, j, depth + 1);
          emit("equal", i, j);
          a = i + 1;
          b = j + 1;
        }
        compare(a, x, b, y, depth + 1);
      } else {
        coarse = true;
        for (let i = a; i < x; i++) emit("remove", i, b);
        for (let j = b; j < y; j++) emit("add", a, j);
      }
    } else {
      coarse = true;
      for (let i = a; i < x; i++) emit("remove", i, b);
      for (let j = b; j < y; j++) emit("add", a, j);
    }
    for (let i = 0; i < suffix; i++) emit("equal", x + i, y + i);
  }
  compare(0, old.length, 0, next.length);
  const ranges: { start: number; end: number }[] = [];
  lines.forEach((line, i) => {
    if (line.kind === "equal") return;
    const start = Math.max(0, i - 2),
      end = Math.min(lines.length, i + 3);
    const last = ranges.at(-1);
    if (last && start <= last.end) last.end = end;
    else ranges.push({ start, end });
  });
  const hunks: DiffHunk[] = ranges.map((range, i) => ({
    start: range.start,
    lines: lines.slice(range.start, range.end),
    hiddenBefore: range.start - (ranges[i - 1]?.end ?? 0),
  }));
  return {
    hunks,
    coarse,
    added: lines.filter((line) => line.kind === "add").length,
    removed: lines.filter((line) => line.kind === "remove").length,
    hiddenAfter: lines.length - (ranges.at(-1)?.end ?? 0),
  };
}
