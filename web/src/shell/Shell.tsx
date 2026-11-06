// The shell, as in VS Code: title bar, activity bar, sidebar, editor area, bottom panel, inspector and status bar.
// The sidebar, bottom panel and inspector collapse; their sizes and what is open are kept across reloads.
import { useCallback, useEffect, useRef } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Group, Panel, Separator, useDefaultLayout, usePanelRef, type PanelSize } from "react-resizable-panels";
import { token, useEvents } from "../client";
import { refetchSources } from "../lib/annotations";
import { goBack, goForward } from "../lib/editors";
import { useDaemonEvents } from "../lib/events";
import { useLayout, type Region } from "../lib/layout";
import { setPaletteOpen } from "../lib/palette";
import type { Event } from "../api/Event";
import { ActivityBar } from "./ActivityBar";
import { BottomPanel } from "./BottomPanel";
import { EditorArea } from "./EditorArea";
import { InspectorPanel } from "./InspectorPanel";
import { Palette } from "./Palette";
import { Sidebar } from "./Sidebar";
import { StatusBar } from "./StatusBar";
import { TitleBar } from "./TitleBar";
import styles from "./Shell.module.css";

/** A collapsible region's panel, kept in step with the layout store both ways. */
function useRegion(region: Region) {
  const open = useLayout((s) => s[region]);
  const panelRef = usePanelRef();
  useEffect(() => {
    const panel = panelRef.current;
    if (!panel) return;
    if (open && panel.isCollapsed()) panel.expand();
    if (!open && !panel.isCollapsed()) panel.collapse();
  }, [open, panelRef]);
  const onResize = useCallback(
    (size: PanelSize) => {
      const collapsed = size.inPixels < 1;
      if (useLayout.getState()[region] === collapsed) useLayout.getState().setOpen(region, !collapsed);
    },
    [region],
  );
  return { panelRef, onResize };
}

/** Theme, keyboard shortcuts and the event stream: everything the shell does outside its regions. */
function useShellEffects() {
  const client = useQueryClient();
  const theme = useLayout((s) => s.theme);
  useEffect(() => {
    if (theme) document.documentElement.dataset.theme = theme;
    else delete document.documentElement.dataset.theme;
  }, [theme]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const layout = useLayout.getState();
      if (e.altKey && e.key === "ArrowLeft") goBack();
      else if (e.altKey && e.key === "ArrowRight") goForward();
      else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "b") layout.toggle("left");
      else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "j") layout.toggle("bottom");
      else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "p") setPaletteOpen(true);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const hellos = useRef(0);
  const onEvent = useCallback(
    (event: Event) => {
      useDaemonEvents.getState().add(event);
      // Every hello after the first follows a reconnect, and the daemon may have changed meanwhile.
      if (event.type === "hello" && hellos.current++ > 0) void client.invalidateQueries();
      if (event.type === "indexed") void client.invalidateQueries();
      if (event.type === "indexing" || event.type === "index_failed")
        void client.invalidateQueries({ queryKey: ["status"] });
      if (event.type === "annotated") void refetchSources(client, event.tree);
    },
    [client],
  );
  const connected = useEvents(onEvent);
  useEffect(() => useDaemonEvents.getState().setConnected(connected), [connected]);
}

/** The separators' own size for a mouse (see Shell.module.css); touch keeps the library's larger area. */
const HIT_AREA = { fine: 7, coarse: 20 };

export function Shell() {
  useShellEffects();
  const left = useRegion("left");
  const right = useRegion("right");
  const bottom = useRegion("bottom");
  const outer = useDefaultLayout({ id: "plumbed-shell" });
  const inner = useDefaultLayout({ id: "plumbed-center" });

  return (
    <div className={styles.app}>
      <Palette />
      <TitleBar />
      <div className={styles.main}>
        <ActivityBar />
        <Group
          id="shell"
          className={styles.regions}
          defaultLayout={outer.defaultLayout}
          onLayoutChanged={outer.onLayoutChanged}
          resizeTargetMinimumSize={HIT_AREA}
        >
          <Panel
            id="left"
            className={styles.region}
            panelRef={left.panelRef}
            onResize={left.onResize}
            collapsible
            defaultSize={264}
            minSize={180}
            groupResizeBehavior="preserve-pixel-size"
          >
            <Sidebar />
          </Panel>
          <Separator className={styles.separator} />
          <Panel id="center" className={styles.region} minSize={320}>
            <Group
              id="center"
              orientation="vertical"
              defaultLayout={inner.defaultLayout}
              onLayoutChanged={inner.onLayoutChanged}
              resizeTargetMinimumSize={HIT_AREA}
            >
              <Panel id="editors" className={styles.region} minSize={120}>
                <EditorArea />
              </Panel>
              <Separator className={styles.separator} />
              <Panel
                id="bottom"
                className={styles.region}
                panelRef={bottom.panelRef}
                onResize={bottom.onResize}
                collapsible
                defaultSize={210}
                minSize={90}
                groupResizeBehavior="preserve-pixel-size"
              >
                <BottomPanel />
              </Panel>
            </Group>
          </Panel>
          <Separator className={styles.separator} />
          <Panel
            id="right"
            className={styles.region}
            panelRef={right.panelRef}
            onResize={right.onResize}
            collapsible
            defaultSize={284}
            minSize={200}
            groupResizeBehavior="preserve-pixel-size"
          >
            <InspectorPanel />
          </Panel>
        </Group>
      </div>
      <StatusBar />
    </div>
  );
}

/** The shell, or how to open it when the page has no session token. */
export function App() {
  if (!token) return <p className={styles.noToken}>Open this page with plumb ide.</p>;
  return <Shell />;
}
