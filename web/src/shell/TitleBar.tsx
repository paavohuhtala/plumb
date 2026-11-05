import { goBack, goForward, useEditors } from "../lib/editors";
import { effectiveTheme, useLayout } from "../lib/layout";
import { setPaletteOpen } from "../lib/palette";
import { navigate } from "../route";
import { Icon } from "../ui/Icon";
import { IconButton } from "../ui/IconButton";
import styles from "./TitleBar.module.css";

function GoTo() {
  return (
    <button type="button" className={styles.command} onClick={() => setPaletteOpen(true)}>
      <Icon name="search" />
      <span className={styles.commandText}>Go to object, tree, string or GUID</span>
      <kbd>Ctrl P</kbd>
    </button>
  );
}

export function TitleBar() {
  const canBack = useEditors((s) => s.canBack);
  const canForward = useEditors((s) => s.canForward);
  const left = useLayout((s) => s.left);
  const right = useLayout((s) => s.right);
  const bottom = useLayout((s) => s.bottom);
  const theme = useLayout((s) => s.theme);
  const toggle = useLayout((s) => s.toggle);
  const setTheme = useLayout((s) => s.setTheme);
  return (
    <header className={styles.titlebar}>
      <div className={styles.left}>
        <IconButton icon="back" label="Back (Alt+Left)" disabled={!canBack} onClick={goBack} />
        <IconButton icon="fwd" label="Forward (Alt+Right)" disabled={!canForward} onClick={goForward} />
        <button type="button" className={styles.picker} onClick={() => navigate({ view: "home" })}>
          <Icon name="folder" />
          <span>Your game</span>
        </button>
      </div>
      <GoTo />
      <div className={styles.right}>
        <IconButton icon="pl" label="Toggle sidebar (Ctrl+B)" aria-pressed={left} onClick={() => toggle("left")} />
        <IconButton
          icon="pb"
          label="Toggle bottom panel (Ctrl+J)"
          aria-pressed={bottom}
          onClick={() => toggle("bottom")}
        />
        <IconButton icon="pr" label="Toggle inspector" aria-pressed={right} onClick={() => toggle("right")} />
        <span className={styles.vsep} aria-hidden="true" />
        <IconButton
          icon="sun"
          label="Switch light and dark"
          onClick={() => setTheme(effectiveTheme(theme) === "dark" ? "light" : "dark")}
        />
      </div>
    </header>
  );
}
