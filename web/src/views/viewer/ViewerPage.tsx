// An object in 3D: orbit, pan and zoom a scene lit like the game, with a light rig, the object's colour options and
// its drop-shadow groups to switch. The scene itself (three.js) is in ObjectViewer, loaded when this first shows.
import { useEffect, useRef, useState } from "react";
import { errorMessage, getBinaryAt } from "../../client";
import { useLayout, effectiveTheme } from "../../lib/layout";
import { useColours, useModel, useObject } from "../../lib/queries";
import { navigate } from "../../route";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { LocationBar } from "../../ui/LocationBar";
import { Note } from "../../ui/Note";
import { Segmented } from "../../ui/Segmented";
import { Select } from "../../ui/Select";
import { bySubset, shortNames } from "../object/Colours";
import type { ObjectViewer, RigId } from "./ObjectViewer";
import styles from "./ViewerPage.module.css";

const RIGS = [
  ["thumbnail", "Thumbnail light"],
  ["daylight", "Daylight"],
] as const;

export function ViewerPage({ uri }: { uri: string }) {
  const object = useObject(uri);
  const o = object.data;
  const colours = useColours(o?.key ?? "");
  const [colour, setColour] = useState<string>();
  const [rig, setRig] = useState<RigId>("thumbnail");
  const [shadows, setShadows] = useState(false);
  const [helpers, setHelpers] = useState(false);
  const model = useModel(o?.key ?? "", colour, !!o);
  const theme = useLayout((s) => effectiveTheme(s.theme));

  const stage = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [viewer, setViewer] = useState<ObjectViewer>();
  const [failure, setFailure] = useState<string>();
  const [shown, setShown] = useState<ArrayBuffer>();

  // The scene's chunk loads here, so the rest of the app never pays for three.js.
  useEffect(() => {
    const el = canvas.current;
    const box = stage.current;
    if (!el || !box) return undefined;
    let made: ObjectViewer | undefined;
    let observer: ResizeObserver | undefined;
    let gone = false;
    void import("./ObjectViewer")
      .then(({ ObjectViewer }) => {
        if (gone) return;
        made = new ObjectViewer(el, getBinaryAt);
        const fit = () => made?.resize(box.clientWidth, box.clientHeight, window.devicePixelRatio);
        observer = new ResizeObserver(fit);
        observer.observe(box);
        fit();
        setViewer(made);
      })
      .catch((e: unknown) => setFailure(`The 3D view could not start: ${errorMessage(e)}`));
    return () => {
      gone = true;
      observer?.disconnect();
      made?.dispose();
      setViewer(undefined);
    };
  }, []);

  useEffect(() => {
    const bytes = model.data;
    if (!viewer || !bytes) return undefined;
    let stale = false;
    setFailure(undefined);
    viewer.setRig(rig);
    viewer.setShadows(shadows);
    viewer.setHelpers(helpers);
    viewer
      .show(bytes)
      .then(() => {
        if (!stale) setShown(bytes);
      })
      .catch((e: unknown) => {
        if (!stale) setFailure(`The model could not be shown: ${errorMessage(e)}`);
      });
    return () => {
      stale = true;
    };
    // The rig and shadows are applied by their own effects; a model loads once per file.
    // oxlint-disable-next-line react/exhaustive-deps
  }, [viewer, model.data]);

  useEffect(() => viewer?.setRig(rig), [viewer, rig]);
  useEffect(() => viewer?.setShadows(shadows), [viewer, shadows]);
  useEffect(() => viewer?.setHelpers(helpers), [viewer, helpers]);
  useEffect(() => viewer?.restyle(), [viewer, theme]);

  const groups = bySubset(colours.data?.swatches ?? []);
  const loading = !failure && (object.isPending || model.isPending || (!!model.data && shown !== model.data));
  const error = failure ?? (model.error ? errorMessage(model.error) : undefined);
  const name = o?.name ?? o?.definition ?? "";

  return (
    <div className={styles.view}>
      <LocationBar crumbs={[{ name, onClick: () => navigate({ view: "resource", key: uri }) }, { name: "3D" }]}>
        {groups.length > 0 && (
          <Select aria-label="Colour" value={colour ?? ""} onChange={(e) => setColour(e.target.value || undefined)}>
            <option value="">Default colours</option>
            {groups.map(([subsets, list]) => {
              const names = shortNames(list.flatMap((s) => s.materials.map((m) => m.material)));
              let i = 0;
              return (
                <optgroup key={subsets} label={subsets || "Model"}>
                  {list.map((s) => (
                    <option key={s.family} value={s.family}>
                      {names.slice(i, (i += s.materials.length)).join(", ") || s.family}
                    </option>
                  ))}
                </optgroup>
              );
            })}
          </Select>
        )}
        <Button className={styles.toggle} aria-pressed={shadows} onClick={() => setShadows(!shadows)}>
          Shadows
        </Button>
        <Button className={styles.toggle} aria-pressed={helpers} onClick={() => setHelpers(!helpers)}>
          Hidden parts
        </Button>
        <Segmented label="Light" options={RIGS} value={rig} onChange={setRig} />
        <IconButton icon="undo" label="Reset camera" onClick={() => viewer?.resetCamera()} />
      </LocationBar>
      <div ref={stage} className={styles.stage}>
        {/* A canvas has no role of its own; the picture is the scene. */}
        {/* oxlint-disable-next-line jsx-a11y/prefer-tag-over-role */}
        <canvas ref={canvas} className={styles.canvas} role="img" aria-label={name ? `${name} in 3D` : "3D view"} />
        {error && (
          <Note kind="error" className={styles.note}>
            {error}
          </Note>
        )}
        {loading && (
          <Note kind="loading" className={styles.note}>
            Loading
          </Note>
        )}
      </div>
    </div>
  );
}
