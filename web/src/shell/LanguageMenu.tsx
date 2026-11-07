// The status bar's game language picker: the game's language and English first, then every other language the
// install has. Search covers only the indexed ones, so the rest are grouped apart.
import { Menu } from "@base-ui/react/menu";
import { setLanguage } from "../lib/language";
import { useLanguageMenu } from "../lib/queries";
import type { Language } from "../api/Language";
import { Icon } from "../ui/Icon";
import styles from "../ui/Menu.module.css";

function Item({ language }: { language: Language }) {
  return (
    <Menu.RadioItem value={language.code} className={styles.item} closeOnClick>
      <Menu.RadioItemIndicator className={styles.mark} keepMounted>
        <Icon name="check" size={13} />
      </Menu.RadioItemIndicator>
      <span>{language.native}</span>
      {language.native !== language.name && <span className={styles.en}>{language.name}</span>}
    </Menu.RadioItem>
  );
}

export function LanguageMenu() {
  const { current, languages } = useLanguageMenu();
  if (!current) return null;
  const searchable = languages.filter((l) => l.indexed);
  const others = languages.filter((l) => !l.indexed);
  return (
    <Menu.Root>
      <Menu.Trigger className={styles.trigger} aria-label={`Game language: ${current.native}`}>
        <Icon name="lang" size={13} />
        {current.native}
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="top" align="end" sideOffset={4} className={styles.positioner}>
          <Menu.Popup className={styles.popup}>
            <Menu.RadioGroup value={current.code} onValueChange={(code: string) => setLanguage(code)}>
              <Menu.Group>
                <Menu.GroupLabel className={styles.label}>Game language</Menu.GroupLabel>
                {searchable.map((l) => (
                  <Item key={l.code} language={l} />
                ))}
              </Menu.Group>
              {others.length > 0 && (
                <Menu.Group>
                  <Menu.Separator className={styles.sep} />
                  <Menu.GroupLabel className={styles.label}>Search stays in English</Menu.GroupLabel>
                  {others.map((l) => (
                    <Item key={l.code} language={l} />
                  ))}
                </Menu.Group>
              )}
            </Menu.RadioGroup>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
