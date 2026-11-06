// A tree's callers and callees as a graph, as in mockup 05: callers to the left, the tree in the middle, callees to
// the right. A tree opens on a click; drag to pan, Ctrl+wheel to zoom.
import { useId } from "react";
import { useQuery } from "@tanstack/react-query";
import type { Tree } from "../../../api/Tree";
import { useCalls } from "../../../lib/queries";
import { navigate } from "../../../route";
import { callGraph, layoutCalls, type CallNode } from "./calls";
import { useCamera } from "./camera";
import styles from "./GraphView.module.css";

let measurer: CanvasRenderingContext2D | null | undefined;

/** The width of a node's name and sub line in the UI's fonts. */
function measure(node: CallNode): number {
  measurer ??= document.createElement("canvas").getContext("2d");
  if (!measurer) return Math.max(node.name.length * 7, node.sub.length * 6.5);
  const css = getComputedStyle(document.documentElement);
  measurer.font = `500 12px ${css.getPropertyValue("--ui").trim() || "sans-serif"}`;
  const name = measurer.measureText(node.name).width;
  measurer.font = `10px ${css.getPropertyValue("--code").trim() || "monospace"}`;
  return Math.max(name, measurer.measureText(node.sub).width);
}

export function CallGraphView({ tree, owner, depth }: { tree: Tree; owner: string | null; depth: number }) {
  const callers = useCalls("callers", tree.key, owner, depth);
  const callees = useCalls("callees", tree.key, owner, depth);
  const layout = useQuery({
    queryKey: ["call-graph", tree.key, owner, depth, callers.dataUpdatedAt, callees.dataUpdatedAt],
    queryFn: async () => {
      await document.fonts.ready;
      return layoutCalls(callGraph(tree, callers.data!, callees.data!), measure);
    },
    enabled: !!callers.data && !!callees.data,
    staleTime: Infinity,
  });
  const L = layout.data;
  const camera = useCamera(L);
  const ids = useId();
  const error = callers.error ?? callees.error ?? layout.error;
  const marker = (kind: string) => `${ids}-${kind}`;
  return (
    <section {...camera.viewProps} className={styles.view} aria-label="Call graph">
      {error && <div className={styles.wait}>{error.message}</div>}
      {!error && !L && <div className={styles.wait}>Laying out</div>}
      {L && camera.cam && (
        <div className={styles.canvas} style={camera.canvasStyle(L)}>
          <svg className={styles.edges} width={L.w} height={L.h} aria-hidden="true">
            <defs>
              {(["c", "d"] as const).map((k) => (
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
            {L.edges.map((e) => (
              <path
                key={`${e.from}>${e.to}`}
                className={styles[e.kind]}
                data-on={e.from === tree.key || e.to === tree.key || undefined}
                d={e.d}
                markerEnd={`url(#${marker(e.kind)})`}
              />
            ))}
          </svg>
          {L.nodes.map((n) => (
            <button
              key={n.id}
              type="button"
              className={styles.callNode}
              data-side={n.side}
              disabled={!n.key || n.side === "self"}
              style={{ left: n.x, top: n.y, width: n.w, height: n.h }}
              onClick={() => n.key && navigate({ view: "resource", key: n.key })}
            >
              {n.name}
              <small>{n.sub}</small>
            </button>
          ))}
        </div>
      )}
      {L && (
        <div className={styles.legend} aria-hidden="true">
          <span>
            <i className={styles.lc} />
            Calls
          </span>
          <span>
            <i className={styles.ld} />
            Runs from an interaction or hook
          </span>
        </div>
      )}
      {camera.tools}
    </section>
  );
}
