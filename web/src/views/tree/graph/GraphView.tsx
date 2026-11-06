// A tree's control flow, as in mockup 05: blocks of .sasm lines laid out top to bottom, true exits solid, false
// exits dashed and single exits dotted. Drag to pan, wheel to scroll, Ctrl+wheel to zoom. A click on a line
// selects its node, which the tree's other views share; a selection made elsewhere is brought into view.
import { useEffect, useId, useMemo, useRef, useState, type MouseEvent, type PointerEvent } from "react";
import { useQuery } from "@tanstack/react-query";
import type { Source } from "../../../api/Source";
import { useGraph, useSource } from "../../../lib/queries";
import { layoutFlow, type FlowLayout } from "./layout";
import styles from "./GraphView.module.css";

type Camera = { x: number; y: number; k: number };

const MIN_ZOOM = 0.25;
const MAX_ZOOM = 2;
const clampZoom = (k: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, k));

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

/** A camera showing all of the graph if it fits at a readable size, else its top at full width. */
function fit(view: HTMLElement, L: FlowLayout, exact = false): Camera {
  const W = view.clientWidth;
  const H = view.clientHeight;
  let k = Math.min(1, W / L.w, H / L.h);
  if (!exact && k < 0.72) k = Math.max(0.72, Math.min(1, W / L.w));
  return { k, x: Math.max(0, (W - L.w * k) / 2), y: L.h * k < H ? (H - L.h * k) / 2 : 0 };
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
    queryKey: ["flow", treeKey, owner, sasm.data?.version ?? null, graph.dataUpdatedAt],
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
  const L = layout.data;
  const view = useRef<HTMLDivElement>(null);
  const [cam, setCam] = useState<Camera | null>(null);
  const drag = useRef<{ x: number; y: number; cam: Camera } | null>(null);
  const [dragging, setDragging] = useState(false);
  const ids = useId();

  // The first camera once the graph and the view's size are known: all of it, or its top centred on the entry.
  useEffect(() => {
    const el = view.current;
    if (!L || !el) return;
    setCam((c) => {
      if (c) return c;
      const f = fit(el, L);
      const entry = L.blocks[0];
      if (!entry || L.w * f.k <= el.clientWidth) return f;
      return { ...f, x: el.clientWidth / 2 - (entry.x + entry.w / 2) * f.k };
    });
  }, [L]);

  // Ctrl+wheel zooms about the pointer and the wheel alone scrolls; React's wheel events can't prevent the page's.
  useEffect(() => {
    const el = view.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      setCam((c) => {
        if (!c) return c;
        if (!e.ctrlKey) return { ...c, x: c.x - e.deltaX, y: c.y - e.deltaY };
        const box = el.getBoundingClientRect();
        const [mx, my] = [e.clientX - box.left, e.clientY - box.top];
        const k = clampZoom(c.k * Math.exp(-e.deltaY * 0.002));
        return { k, x: mx - ((mx - c.x) * k) / c.k, y: my - ((my - c.y) * k) / c.k };
      });
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  const blockOf = useMemo(() => {
    const m = new Map<number, number>();
    L?.blocks.forEach((b, i) => b.nodes.forEach((n) => m.set(n, i)));
    return m;
  }, [L]);
  const selectedBlocks = new Set(selected.map((n) => blockOf.get(n)).filter((b) => b !== undefined));

  // Brings a selection made in another view into sight, centred, when it is out of view.
  useEffect(() => {
    const el = view.current;
    const b = L?.blocks[blockOf.get(selected[0]) ?? -1];
    if (!el || !b) return;
    setCam((c) => {
      if (!c) return c;
      const [x1, y1] = [c.x + b.x * c.k, c.y + b.y * c.k];
      const [x2, y2] = [x1 + b.w * c.k, y1 + b.h * c.k];
      if (x1 >= 0 && y1 >= 0 && x2 <= el.clientWidth && y2 <= el.clientHeight) return c;
      return { ...c, x: el.clientWidth / 2 - (b.x + b.w / 2) * c.k, y: el.clientHeight / 3 - b.y * c.k };
    });
  }, [selected, L, blockOf]);

  const zoomBy = (f: number) =>
    setCam((c) => {
      const el = view.current;
      if (!c || !el) return c;
      const [mx, my] = [el.clientWidth / 2, el.clientHeight / 2];
      const k = clampZoom(c.k * f);
      return { k, x: mx - ((mx - c.x) * k) / c.k, y: my - ((my - c.y) * k) / c.k };
    });

  const onPointerDown = (e: PointerEvent) => {
    if (e.button !== 0 || !cam || (e.target as HTMLElement).closest("[data-node], button")) return;
    drag.current = { x: e.clientX, y: e.clientY, cam };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    setDragging(true);
  };
  const onPointerMove = (e: PointerEvent) => {
    const d = drag.current;
    if (d) setCam({ ...d.cam, x: d.cam.x + e.clientX - d.x, y: d.cam.y + e.clientY - d.y });
  };
  const endDrag = () => {
    drag.current = null;
    setDragging(false);
  };
  const pickRow = (e: MouseEvent) => {
    const row = (e.target as HTMLElement).closest<HTMLElement>("[data-node]");
    if (row) onSelect([Number(row.dataset.node)]);
  };

  const error = graph.error ?? layout.error;
  const marker = (kind: string) => `${ids}-${kind}`;
  return (
    // The graph takes focus, so keys such as Space reach the view around it.
    <section
      ref={view}
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex
      tabIndex={0}
      className={styles.view}
      aria-label="Graph"
      data-dragging={dragging || undefined}
      style={
        cam
          ? { backgroundPosition: `${cam.x}px ${cam.y}px`, backgroundSize: `${18 * cam.k}px ${18 * cam.k}px` }
          : undefined
      }
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
    >
      {error && <div className={styles.wait}>{error.message}</div>}
      {!error && !L && <div className={styles.wait}>Laying out</div>}
      {L && cam && (
        // A click on a line selects its node; the keyboard steps through nodes in the code views.
        // oxlint-disable-next-line jsx-a11y/no-static-element-interactions, jsx-a11y/click-events-have-key-events
        <div
          className={styles.canvas}
          style={{ width: L.w, height: L.h, transform: `translate(${cam.x}px, ${cam.y}px) scale(${cam.k})` }}
          onClick={pickRow}
        >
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
        <>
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
          <div className={styles.tools}>
            <button type="button" aria-label="Zoom out" onClick={() => zoomBy(1 / 1.2)}>
              −
            </button>
            <button
              type="button"
              className={styles.zoom}
              title="Actual size"
              onClick={() => setCam((c) => c && { ...c, k: 1 })}
            >
              {Math.round((cam?.k ?? 1) * 100)}%
            </button>
            <button type="button" aria-label="Zoom in" onClick={() => zoomBy(1.2)}>
              +
            </button>
            <button type="button" onClick={() => view.current && setCam(fit(view.current, L, true))}>
              Fit
            </button>
          </div>
        </>
      )}
    </section>
  );
}
