// A line diff for side-by-side views: the longest common subsequence of two texts' lines, with runs of removed and
// added lines paired up as changed lines, and long unchanged runs folded around a few lines of context.

/** A row of a side-by-side diff: a line on either side or both, by index. */
export type DiffRow = { kind: "same" | "change" | "del" | "add"; left: number | null; right: number | null };

/** Rows to show, and runs of unchanged rows folded away. */
export type Hunk = { rows: DiffRow[] } | { folded: DiffRow[] };

/** The rows of a side-by-side diff of `a` against `b`. */
export function diffLines(a: string[], b: string[]): DiffRow[] {
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let endA = a.length;
  let endB = b.length;
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA--;
    endB--;
  }
  const n = endA - start;
  const m = endB - start;
  // lcs[i][j]: the length of the longest common subsequence of a[start+i..endA] and b[start+j..endB].
  const lcs = new Int32Array((n + 1) * (m + 1));
  const at = (i: number, j: number) => i * (m + 1) + j;
  for (let i = n - 1; i >= 0; i--)
    for (let j = m - 1; j >= 0; j--)
      lcs[at(i, j)] =
        a[start + i] === b[start + j] ? lcs[at(i + 1, j + 1)] + 1 : Math.max(lcs[at(i + 1, j)], lcs[at(i, j + 1)]);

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
  let i = 0;
  let j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && a[start + i] === b[start + j]) {
      flush();
      rows.push({ kind: "same", left: start + i, right: start + j });
      i++;
      j++;
    } else if (j >= m || (i < n && lcs[at(i + 1, j)] >= lcs[at(i, j + 1)])) {
      dels.push(start + i);
      i++;
    } else {
      adds.push(start + j);
      j++;
    }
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
