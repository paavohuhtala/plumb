// An object's tables (constants or strings) and its other files.
import type { Named } from "../../api/Named";
import type { Table } from "../../api/Table";
import { KeyLink } from "../../ui/KeyLink";
import styles from "./ObjectPage.module.css";
import { instanceHex, typeOf } from "../../lib/keys";
import { Note } from "../../ui/Note";

/** Names for tables the game leaves unnamed, by resource type. */
const TABLE_KINDS: Record<string, string> = { CTSS: "Catalog", TTAs: "Pie menu", "STR#": "Strings", BCON: "Constants" };
export const tableName = (t: Table) => t.name ?? TABLE_KINDS[typeOf(t.key)] ?? typeOf(t.key);

export function Tables({ tables, unit, none }: { tables: Table[]; unit: string; none: string }) {
  if (!tables.length) return <Note className={styles.note}>{none}</Note>;
  return (
    <div className={styles.page}>
      <table className={styles.table}>
        <thead>
          <tr>
            <th>Table</th>
            <th>Instance</th>
            <th className={styles.num}>{unit}</th>
          </tr>
        </thead>
        <tbody>
          {tables.map((t) => (
            <tr key={t.key}>
              <td>
                <KeyLink named={{ key: t.key, name: tableName(t) }} />
              </td>
              <td className={styles.code}>{instanceHex(t.key)}</td>
              <td className={styles.num}>{t.count}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function Files({ files }: { files: Named[] }) {
  if (!files.length) return <Note className={styles.note}>No files.</Note>;
  return (
    <div className={styles.page}>
      <table className={styles.table}>
        <thead>
          <tr>
            <th>Type</th>
            <th>Instance</th>
            <th>Name</th>
          </tr>
        </thead>
        <tbody>
          {files.map((f) => (
            <tr key={f.key}>
              <td>
                <KeyLink named={{ key: f.key, name: typeOf(f.key) }} />
              </td>
              <td className={styles.code}>{instanceHex(f.key)}</td>
              <td>{f.name ?? <span className={styles.dim}>Unnamed</span>}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
