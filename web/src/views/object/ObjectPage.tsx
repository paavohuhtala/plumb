// An object's page, as in mockup 03: an overview that reads like the catalog, then views of its interactions,
// code, tuning, strings and files. The view is part of the route, so back and forward step through them.
import { catalogCrumbs } from "../../lib/catalog";
import { useCatalog, useObject } from "../../lib/queries";
import { navigate, type ObjectPart, type Route } from "../../route";
import { LocationBar } from "../../ui/LocationBar";
import { Segmented } from "../../ui/Segmented";
import styles from "./ObjectPage.module.css";
import { QueryState } from "../../ui/Note";
import { Code } from "./ObjectCode";
import { Interactions } from "./ObjectInteractions";
import { Overview } from "./ObjectOverview";
import { Files, Tables } from "./ObjectTables";

type View = ObjectPart | "overview";

const VIEWS = [
  ["overview", "Overview"],
  ["interactions", "Interactions"],
  ["code", "Code"],
  ["tuning", "Tuning"],
  ["strings", "Strings"],
  ["files", "Files"],
] as const;

export function ObjectPage({ tabId, uri, part }: { tabId: string; uri: string; part?: ObjectPart }) {
  const object = useObject(uri);
  const catalog = useCatalog();
  const o = object.data;
  const view: View = part ?? "overview";
  const route: Route = part ? { view: "resource", key: uri, part } : { view: "resource", key: uri };
  const show = (v: View) =>
    navigate(v === "overview" ? { view: "resource", key: uri } : { view: "resource", key: uri, part: v });

  return (
    <div className={styles.view}>
      <LocationBar
        crumbs={[...catalogCrumbs(catalog.data, o?.category ?? ""), { name: o?.name ?? o?.definition ?? "" }]}
      >
        <Segmented label="View" options={VIEWS} value={view} onChange={show} />
      </LocationBar>
      <div className={styles.scroller}>
        <QueryState query={object} className={styles.note} />
        {o && view === "overview" && <Overview o={o} show={show} />}
        {o && view === "interactions" && <Interactions o={o} tabId={tabId} route={route} />}
        {o && view === "code" && <Code o={o} />}
        {o && view === "tuning" && <Tables tables={o.constants} unit="Values" none="No constant tables." />}
        {o && view === "strings" && <Tables tables={o.strings} unit="Strings" none="No string tables." />}
        {o && view === "files" && <Files files={o.files} />}
      </div>
    </div>
  );
}
