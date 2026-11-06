// The camera over a laid-out graph, shared by the flow and call graphs: drag to pan, wheel to scroll, Ctrl+wheel to
// zoom about the pointer, and tools to zoom, show actual size and fit.
import { useCallback, useEffect, useRef, useState, type CSSProperties, type PointerEvent } from "react";
import styles from "./GraphView.module.css";

export type Camera = { x: number; y: number; k: number };
export type Size = { w: number; h: number };
export type Box = Size & { x: number; y: number };

const MIN_ZOOM = 0.25;
const MAX_ZOOM = 2;
const clampZoom = (k: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, k));

/** A camera showing all of the graph if it fits at a readable size, else its top at full width; `exact` shows all
 *  of it whatever the size. */
export function fit(view: HTMLElement, size: Size, exact = false): Camera {
  const W = view.clientWidth;
  const H = view.clientHeight;
  let k = Math.min(1, W / size.w, H / size.h);
  if (!exact && k < 0.72) k = Math.max(0.72, Math.min(1, W / size.w));
  return { k, x: Math.max(0, (W - size.w * k) / 2), y: size.h * k < H ? (H - size.h * k) / 2 : 0 };
}

/** Zooms `c` by `f` about the view point (`mx`, `my`). */
const zoomAbout = (c: Camera, f: number, mx: number, my: number): Camera => {
  const k = clampZoom(c.k * f);
  return { k, x: mx - ((mx - c.x) * k) / c.k, y: my - ((my - c.y) * k) / c.k };
};

/** The camera for a graph of `size`, starting where `first` puts it once the graph and the view are known. */
export function useCamera(size: Size | undefined, first: (view: HTMLElement, size: Size) => Camera = fit) {
  const view = useRef<HTMLElement>(null);
  const [cam, setCam] = useState<Camera | null>(null);
  const [dragging, setDragging] = useState(false);
  const drag = useRef<{ x: number; y: number; cam: Camera } | null>(null);
  const start = useRef(first);
  useEffect(() => {
    start.current = first;
  });

  useEffect(() => {
    const el = view.current;
    if (size && el) setCam((c) => c ?? start.current(el, size));
  }, [size]);

  // React's wheel events can't prevent the page's own scrolling, so the listener is the DOM's.
  useEffect(() => {
    const el = view.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      setCam((c) => {
        if (!c) return c;
        if (!e.ctrlKey) return { ...c, x: c.x - e.deltaX, y: c.y - e.deltaY };
        const box = el.getBoundingClientRect();
        return zoomAbout(c, Math.exp(-e.deltaY * 0.002), e.clientX - box.left, e.clientY - box.top);
      });
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  const zoomBy = (f: number) =>
    setCam((c) => {
      const el = view.current;
      return c && el ? zoomAbout(c, f, el.clientWidth / 2, el.clientHeight / 2) : c;
    });

  /** Centres `box` when any of it is out of view. */
  const reveal = useCallback((box: Box) => {
    const el = view.current;
    if (!el) return;
    setCam((c) => {
      if (!c) return c;
      const [x1, y1] = [c.x + box.x * c.k, c.y + box.y * c.k];
      const [x2, y2] = [x1 + box.w * c.k, y1 + box.h * c.k];
      if (x1 >= 0 && y1 >= 0 && x2 <= el.clientWidth && y2 <= el.clientHeight) return c;
      return { ...c, x: el.clientWidth / 2 - (box.x + box.w / 2) * c.k, y: el.clientHeight / 3 - box.y * c.k };
    });
  }, []);

  const viewProps = {
    ref: view,
    "data-dragging": dragging || undefined,
    style: cam
      ? ({
          backgroundPosition: `${cam.x}px ${cam.y}px`,
          backgroundSize: `${18 * cam.k}px ${18 * cam.k}px`,
        } satisfies CSSProperties)
      : undefined,
    onPointerDown: (e: PointerEvent) => {
      if (e.button !== 0 || !cam || (e.target as HTMLElement).closest("[data-node], button")) return;
      drag.current = { x: e.clientX, y: e.clientY, cam };
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      setDragging(true);
    },
    onPointerMove: (e: PointerEvent) => {
      const d = drag.current;
      if (d) setCam({ ...d.cam, x: d.cam.x + e.clientX - d.x, y: d.cam.y + e.clientY - d.y });
    },
    onPointerUp: () => {
      drag.current = null;
      setDragging(false);
    },
    onPointerCancel: () => {
      drag.current = null;
      setDragging(false);
    },
  };

  const canvasStyle = (s: Size): CSSProperties | undefined =>
    cam ? { width: s.w, height: s.h, transform: `translate(${cam.x}px, ${cam.y}px) scale(${cam.k})` } : undefined;

  const tools = size && (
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
      <button type="button" onClick={() => view.current && setCam(fit(view.current, size, true))}>
        Fit
      </button>
    </div>
  );

  return { cam, viewProps, canvasStyle, reveal, tools };
}
