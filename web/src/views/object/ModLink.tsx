import { navigate } from "../../route";
import { modName } from "../mods/mods";
import styles from "./ObjectPage.module.css";

/** The mod package a user object comes from, opening its page in the Mods tab. */
export function ModLink({ path }: { path: string }) {
  return (
    <button type="button" className={styles.link} onClick={() => navigate({ view: "mods", path })}>
      {modName(path)}
    </button>
  );
}
