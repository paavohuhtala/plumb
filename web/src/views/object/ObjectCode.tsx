// An object's code: the trees its events run, its private trees and its semi-global library.
import { useState } from "react";
import type { Named } from "../../api/Named";
import type { Object as GameObject } from "../../api/Object";
import { useLibrary } from "../../lib/queries";
import { treeFor } from "../../lib/tree";
import { KeyLink, TreeLinkView } from "../../ui/KeyLink";
import styles from "./ObjectPage.module.css";
import { instanceHex } from "../../lib/keys";
import { count } from "../../lib/format";
import { Note } from "../../ui/Note";
import { Sect } from "./Sect";

/** How many library trees the Code view lists before a button shows the rest. */
const LIBRARY_PREVIEW = 12;

/** Trees by instance; `owner` is the group of the object they are opened for. */
function TreeTable({ trees, owner }: { trees: Named[]; owner?: string }) {
  return (
    <table className={styles.table}>
      <tbody>
        {trees.map((t) => (
          <tr key={t.key}>
            <td className={`${styles.code} ${styles.instance}`}>{instanceHex(t.key)}</td>
            <td>
              <KeyLink named={owner ? { ...t, key: treeFor(t.key, owner) } : t} />
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

export function Code({ o }: { o: GameObject }) {
  const library = useLibrary(o.library?.group ?? "", o.library !== null);
  const [all, setAll] = useState(false);
  const trees = library.data?.trees ?? [];
  const shown = all ? trees : trees.slice(0, LIBRARY_PREVIEW);
  return (
    <div className={styles.page}>
      {o.events.length > 0 && (
        <Sect label="Entry points">
          <table className={styles.table}>
            <thead>
              <tr>
                <th>Event</th>
                <th>Action</th>
                <th>Guard</th>
              </tr>
            </thead>
            <tbody>
              {o.events.map((e) => (
                <tr key={e.index}>
                  <td>{e.event}</td>
                  <td>
                    <TreeLinkView link={e.action} owner={o.group} />
                  </td>
                  <td>
                    {e.guard ? (
                      <TreeLinkView link={e.guard} owner={o.group} />
                    ) : (
                      <span className={styles.dim}>None</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </Sect>
      )}
      <Sect label="Private trees">
        {o.trees.length ? <TreeTable trees={o.trees} /> : <p className={styles.dim}>None</p>}
      </Sect>
      {o.library && (
        <Sect label="Library">
          <div className={styles.bhead}>
            <b>{o.library.name ?? "Unnamed library"}</b>
            <small>
              {count(o.library.trees, "tree")}, shared by {count(o.library.users, "group")}
            </small>
          </div>
          {library.error && (
            <Note kind="error" className={styles.note}>
              {library.error.message}
            </Note>
          )}
          {shown.length > 0 && <TreeTable trees={shown} owner={o.group} />}
          {shown.length < trees.length && (
            <button type="button" className={styles.more} onClick={() => setAll(true)}>
              {trees.length - shown.length} more
            </button>
          )}
        </Sect>
      )}
    </div>
  );
}
