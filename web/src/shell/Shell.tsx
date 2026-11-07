// The shell, as in VS Code: title bar, activity bar, sidebar, editor area, bottom panel, inspector and status bar.
// The sidebar, bottom panel and inspector collapse; their sizes and what is open are kept across reloads.
import { useCallback, useEffect, useRef } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Group, Panel, Separator, useDefaultLayout, usePanelRef, type PanelSize } from "react-resizable-panels";
import { SESSION_ENDED, token, useEvents } from "../client";
import { useSession } from "../lib/session";
import { refetchSources } from "../lib/annotations";
import { useDaemonEvents, type DaemonEvent } from "../lib/events";
import { staleAfter } from "../lib/refresh";
import { useLayout, type Region } from "../lib/layout";
import { ActivityBar } from "./ActivityBar";
import { BottomPanel } from "./BottomPanel";
import { EditorArea } from "./EditorArea";
import { InspectorPanel } from "./InspectorPanel";
import { Palette } from "./Palette";
import { Sidebar } from "./Sidebar";
import { StatusBar } from "./StatusBar";
import { TitleBar } from "./TitleBar";
import styles from "./Shell.module.css";
import { commandFor } from "../lib/commands";
import { TypeTooltip } from "../ui/TypeName";
import { ErrorBoundary } from "../ui/ErrorBoundary";
import { href } from "../route";
import { useEditors } from "../lib/editors";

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
      const command = commandFor(e);
      if (!command) return;
      e.preventDefault();
      command.run();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const hellos = useRef(0);
  const onEvent = useCallback(
    (event: DaemonEvent) => {
      useDaemonEvents.getState().add(event);
      // Every hello after the first follows a reconnect, and the daemon may have changed meanwhile.
      const reconnected = event.type === "hello" && hellos.current++ > 0;
      const stale = staleAfter(event, reconnected);
      if (stale) void client.invalidateQueries({ predicate: (q) => stale(q.queryKey) });
      // The status says whether an index is being updated, whatever the update changed.
      if (event.type === "indexing" || event.type === "indexed" || event.type === "index_failed")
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
  const lost = useSession((s) => s.lost);
  // The inspector follows the focused tab, so what it failed on is behind it once another tab is focused.
  const inspecting = useEditors((s) => (s.focused ? `${s.focused.tabId} ${href(s.focused.route)}` : ""));

  return (
    <div className={styles.app} data-lost={lost || undefined}>
      <TypeTooltip />
      <Palette />
      <TitleBar />
      {lost && (
        <p className={styles.lost} role="alert">
          {SESSION_ENDED}
        </p>
      )}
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
            <ErrorBoundary name="The sidebar">
              <Sidebar />
            </ErrorBoundary>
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
                <ErrorBoundary name="The panel">
                  <BottomPanel />
                </ErrorBoundary>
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
            <ErrorBoundary name="The inspector" resetKey={inspecting}>
              <InspectorPanel />
            </ErrorBoundary>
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
