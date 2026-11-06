// A tree's control flow, as in mockup 05: blocks of .sasm lines laid out top to bottom, true exits solid, false
// exits dashed and single exits dotted. A click on a line selects its node, which the tree's other views share; a
// selection made elsewhere is brought into view. Down steps to the next node, following the true or only exit, right
// takes the false exit, up goes back, Home goes to node 0, and ; comments on the selected node.
import { useEffect, useId, useMemo, type MouseEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import type { Source } from "../../../api/Source";
import { requestComment } from "../../../lib/annotations";
import { useGraph, useSource } from "../../../lib/queries";
import { fit, useCamera, type Size } from "./camera";
import { layoutFlow, type FlowLayout } from "./layout";
import { step, type Step } from "./navigate";
import styles from "./GraphView.module.css";

let charWidth: Promise<number> | undefined;

/** The width of a character in the graph's code font, once the font has loaded. */
function measureCharWidth(): Promise<number> {
  charWidth ??= (async () => {
    const family = getComputedStyle(document.documentElement).getPropertyValue("--code").trim() || "monospace";
    const font = `11px ${family}`;
    await document.fonts.load(font).catch(() => []);
    const ctx = document.createElement("canvas").getContext("2d");
    if (!ctx) return 6.8;
    ctx.font = font;
    return ctx.measureText("0".repeat(100)).width / 100;
  })();
  return charWidth;
}

/** Each node's .sasm instruction, from the source's node map, without the jumps that the edges draw. */
function lineReader(source: Source | undefined): (node: number) => string {
  const lines = source?.text.split("\n") ?? [];
  const at = new Map(source?.map.map((s) => [s.node, s.ranges[0]]) ?? []);
  return (node) => {
    const r = at.get(node);
    if (!r) return `node ${node}`;
    return lines[r.start.line]
      .slice(r.start.column, r.end.column)
      .replace(/\s+->\s.*$/, "")
      .trimEnd();
  };
}

export function GraphView({
  treeKey,
  owner,
  selected,
  onSelect,
}: {
  treeKey: string;
  owner: string | null;
  selected: readonly number[];
  onSelect: (nodes: number[]) => void;
}) {
  const graph = useGraph(treeKey, owner);
  const sasm = useSource(treeKey, "sasm", owner);
  const ready = graph.data && (sasm.data || sasm.error);
  const layout = useQuery({
    queryKey: ["flow", treeKey, owner, sasm.data?.version ?? null, sasm.dataUpdatedAt, graph.dataUpdatedAt],
    queryFn: async () => {
      const a = sasm.data?.annotations;
      const comments = new Map(a && !a.stale ? a.comments.map((c) => [c.node, c.text]) : []);
      return layoutFlow(graph.data!, lineReader(sasm.data), { charWidth: await measureCharWidth() }, (n) =>
        comments.get(n),
      );
    },
    enabled: !!ready,
    staleTime: Infinity,
  });
  const L: FlowLayout | undefined = layout.data;
  const ids = useId();
  // All of the graph, or its top centred on the entry block.
  const camera = useCamera(L, (el: HTMLElement, size: Size) => {
    const f = fit(el, size);
    const entry = L?.blocks[0];
    if (!entry || size.w * f.k <= el.clientWidth) return f;
    return { ...f, x: el.clientWidth / 2 - (entry.x + entry.w / 2) * f.k };
  });

  const blockOf = useMemo(() => {
    const m = new Map<number, number>();
    L?.blocks.forEach((b, i) => b.nodes.forEach((n) => m.set(n, i)));
    return m;
  }, [L]);
  const selectedBlocks = new Set(selected.map((n) => blockOf.get(n)).filter((b) => b !== undefined));

  // Brings a selection made in another view into sight.
  const { reveal } = camera;
  useEffect(() => {
    const b = L?.blocks[blockOf.get(selected[0]) ?? -1];
    if (b) reveal(b);
  }, [selected, L, blockOf, reveal]);

  const pickRow = (e: MouseEvent) => {
    const row = (e.target as HTMLElement).closest<HTMLElement>("[data-node]");
    if (row) onSelect([Number(row.dataset.node)]);
  };

  const error = graph.error ?? layout.error;
  const marker = (kind: string) => `${ids}-${kind}`;
  return (
    // The graph takes focus, so keys such as ; and Space reach it and the view around it.
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions
    <section
      {...camera.viewProps}
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex
      tabIndex={0}
      className={styles.view}
      aria-label="Graph"
      onKeyDown={(e) => {
        if (e.ctrlKey || e.metaKey || e.altKey) return;
        const ways: Record<string, Step> = { ArrowDown: "down", ArrowRight: "false", ArrowUp: "up", Home: "start" };
        const way = ways[e.key];
        if (way && graph.data) {
          e.preventDefault();
          const from = selected.length ? Math.min(...selected) : null;
          const to = from === null ? step(graph.data, 0, "start") : step(graph.data, from, way);
          if (to !== null) onSelect([to]);
        } else if (e.key === ";" && selected.length) {
          // The comment is edited in the inspector: a block's size is fixed by its layout.
          e.preventDefault();
          requestComment(Math.min(...selected));
        }
      }}
    >
      {error && <div className={styles.wait}>{error.message}</div>}
      {!error && !L && <div className={styles.wait}>Laying out</div>}
      {L && camera.cam && (
        // A click on a line selects its node; the keyboard steps through nodes in the code views.
        // oxlint-disable-next-line jsx-a11y/no-static-element-interactions, jsx-a11y/click-events-have-key-events
        <div className={styles.canvas} style={camera.canvasStyle(L)} onClick={pickRow}>
          <svg
            className={styles.edges}
            data-dim={selected.length > 0 || undefined}
            width={L.w}
            height={L.h}
            aria-hidden="true"
          >
            <defs>
              {(["t", "f", "x"] as const).map((k) => (
                <marker
                  key={k}
                  id={marker(k)}
                  viewBox="0 0 8 8"
                  refX="7.5"
                  refY="4"
                  markerWidth="7"
                  markerHeight="7"
                  markerUnits="userSpaceOnUse"
                  orient="auto"
                >
                  <path className={styles[k]} d="M0,0.6 L8,4 L0,7.4 z" />
                </marker>
              ))}
            </defs>
            {L.edges.map((e, i) => (
              <path
                // Edges have no identity of their own; their order is the graph's.
                // oxlint-disable-next-line react/no-array-index-key
                key={i}
                className={styles[e.kind]}
                data-on={selectedBlocks.has(e.from) || (e.to !== null && selectedBlocks.has(e.to)) || undefined}
                d={e.d}
                markerEnd={`url(#${marker(e.kind)})`}
              />
            ))}
          </svg>
          {L.blocks.map((b, bi) => (
            <div
              key={b.nodes[0]}
              className={styles.block}
              data-selected={selectedBlocks.has(bi) || undefined}
              data-unreachable={!b.reachable || undefined}
              title={b.reachable ? undefined : "Node 0 doesn't reach this block"}
              style={{ left: b.x, top: b.y, width: b.w, height: b.h }}
            >
              {b.rows.map((r) => (
                <div
                  key={`${r.node}:${r.text}`}
                  className={styles.row}
                  data-node={r.node}
                  data-selected={selected.includes(r.node) || undefined}
                >
                  <span className={styles.index}>{r.first ? r.node : ""}</span>
                  <span className={r.comment ? styles.comment : undefined}>{r.text}</span>
                </div>
              ))}
            </div>
          ))}
          {L.exits.map((x) => (
            <div key={`${x.x},${x.y}`} className={styles.exit} style={{ left: x.x, top: x.y, width: x.w, height: x.h }}>
              {x.label}
            </div>
          ))}
        </div>
      )}
      {L && (
        <div className={styles.legend} aria-hidden="true">
          <span>
            <i className={styles.lt} />
            True
          </span>
          <span>
            <i className={styles.lf} />
            False
          </span>
          <span>
            <i className={styles.lx} />
            Single exit
          </span>
        </div>
      )}
      {camera.tools}
    </section>
  );
}
