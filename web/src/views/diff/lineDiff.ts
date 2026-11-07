// A line diff for side-by-side views: the shortest edit script between two texts' lines, with runs of removed and
// added lines paired up as changed lines, and long unchanged runs folded around a few lines of context.

/** A row of a side-by-side diff: a line on either side or both, by index. */
export type DiffRow = { kind: "same" | "change" | "del" | "add"; left: number | null; right: number | null };

/** Rows to show, and runs of unchanged rows folded away. */
export type Hunk = { rows: DiffRow[] } | { folded: DiffRow[] };

/** The most lines that may differ for a diff to be made: past it the texts are too far apart to show usefully. */
export const MAX_EDITS = 2000;

type Op = "same" | "del" | "add";

/**
 * The shortest edit script from `a` to `b` (Myers, O(ND) in time and O(D²) in memory for D edits), or null when it
 * takes more than `limit` edits.
 */
function edits(a: string[], b: string[], limit: number): Op[] | null {
  const n = a.length;
  const m = b.length;
  const max = Math.min(n + m, limit);
  // v[k] is the furthest x reached on diagonal k = x - y; a round's window of it is kept for the walk back.
  const offset = max + 1;
  const v = new Int32Array(2 * max + 3);
  const trace: Int32Array[] = [];
  let found = -1;
  for (let d = 0; d <= max && found < 0; d++) {
    trace.push(v.slice(offset - d - 1, offset + d + 2));
    for (let k = -d; k <= d; k += 2) {
      let x =
        k === -d || (k !== d && v[offset + k - 1] < v[offset + k + 1]) ? v[offset + k + 1] : v[offset + k - 1] + 1;
      let y = x - k;
      while (x < n && y < m && a[x] === b[y]) {
        x++;
        y++;
      }
      v[offset + k] = x;
      if (x >= n && y >= m) {
        found = d;
        break;
      }
    }
  }
  if (found < 0) return null;
  const ops: Op[] = [];
  let x = n;
  let y = m;
  for (let d = found; d > 0; d--) {
    const prev = trace[d];
    const at = (k: number) => prev[k + d + 1];
    const k = x - y;
    const from = k === -d || (k !== d && at(k - 1) < at(k + 1)) ? k + 1 : k - 1;
    const px = at(from);
    const py = px - from;
    while (x > px && y > py) {
      ops.push("same");
      x--;
      y--;
    }
    ops.push(x === px ? "add" : "del");
    x = px;
    y = py;
  }
  while (x > 0 && y > 0) {
    ops.push("same");
    x--;
    y--;
  }
  return ops.toReversed();
}

/**
 * The rows of a side-by-side diff of `a` against `b`, or null when they differ by more than `limit` lines and the
 * diff would be too large to make or read.
 */
export function diffLines(a: string[], b: string[], limit = MAX_EDITS): DiffRow[] | null {
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let endA = a.length;
  let endB = b.length;
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA--;
    endB--;
  }
  const ops = edits(a.slice(start, endA), b.slice(start, endB), limit);
  if (!ops) return null;

  const rows: DiffRow[] = [];
  for (let k = 0; k < start; k++) rows.push({ kind: "same", left: k, right: k });
  let dels: number[] = [];
  let adds: number[] = [];
  const flush = () => {
    const pairs = Math.min(dels.length, adds.length);
    for (let k = 0; k < pairs; k++) rows.push({ kind: "change", left: dels[k], right: adds[k] });
    for (const l of dels.slice(pairs)) rows.push({ kind: "del", left: l, right: null });
    for (const r of adds.slice(pairs)) rows.push({ kind: "add", left: null, right: r });
    dels = [];
    adds = [];
  };
  let i = start;
  let j = start;
  for (const op of ops) {
    if (op === "same") {
      flush();
      rows.push({ kind: "same", left: i++, right: j++ });
    } else if (op === "del") dels.push(i++);
    else adds.push(j++);
  }
  flush();
  for (let k = 0; k < a.length - endA; k++) rows.push({ kind: "same", left: endA + k, right: endB + k });
  return rows;
}

/** The rows with unchanged runs longer than twice `context` folded, keeping `context` rows by each change. */
export function hunks(rows: DiffRow[], context = 3): Hunk[] {
  const out: Hunk[] = [];
  let shown: DiffRow[] = [];
  let k = 0;
  while (k < rows.length) {
    if (rows[k].kind !== "same") {
      shown.push(rows[k++]);
      continue;
    }
    let end = k;
    while (end < rows.length && rows[end].kind === "same") end++;
    const run = rows.slice(k, end);
    const head = k === 0 ? 0 : context;
    const tail = end === rows.length ? 0 : context;
    if (run.length > head + tail + 1) {
      shown.push(...run.slice(0, head));
      if (shown.length) out.push({ rows: shown });
      out.push({ folded: run.slice(head, run.length - tail) });
      shown = run.slice(run.length - tail);
    } else shown.push(...run);
    k = end;
  }
  if (shown.length) out.push({ rows: shown });
  return out;
}
