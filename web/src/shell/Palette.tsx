// Go to anything, as in mockup 02: one box for names, string text, GUIDs and keys, plus commands, with scopes to
// narrow it. The daemon matches the text; each result says where it lives.
import { typeOf } from "../lib/keys";
import { ObjectMark } from "../ui/ObjectMark";
import { KeyId } from "../ui/TypeName";
import type { SearchKind } from "../api/SearchKind";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Dialog } from "@base-ui/react/dialog";
import { Command } from "cmdk";
import { takeFocusRequest } from "../lib/editors";
import { ENGLISH, setLanguage } from "../lib/language";
import { setPaletteOpen, usePalette } from "../lib/palette";
import { place } from "../lib/place";
import { SEARCH_LIMIT, useLanguageMenu, useSearch } from "../lib/queries";
import { navigate, type Route } from "../route";
import type { SearchHit } from "../api/SearchHit";
import { Icon, type IconName } from "../ui/Icon";
import styles from "./Palette.module.css";
import { COMMANDS, shortcutText } from "../lib/commands";

type Scope = "all" | "objects" | "trees" | "strings" | "commands";

const SCOPES: [Scope, string][] = [
  ["all", "Everything"],
  ["objects", "Objects"],
  ["trees", "Trees"],
  ["strings", "Strings"],
  ["commands", "Commands"],
];

/** Result groups in the order shown, by the kinds of hit they hold. */
const GROUPS: { name: string; icon: IconName; scope: Scope; kinds: SearchKind[] }[] = [
  { name: "Keys", icon: "file", scope: "all", kinds: ["key"] },
  { name: "Objects", icon: "obj", scope: "objects", kinds: ["guid", "catalog", "object"] },
  { name: "Trees", icon: "code", scope: "trees", kinds: ["tree"] },
  { name: "Libraries", icon: "layers", scope: "all", kinds: ["semiglobal"] },
  { name: "Constants", icon: "list", scope: "all", kinds: ["constants"] },
  { name: "Strings", icon: "text", scope: "strings", kinds: ["string"] },
  { name: "Lua", icon: "cmd", scope: "all", kinds: ["lua"] },
];

type Cmd = { name: string; keys?: string; run: () => void };

const PALETTE_COMMANDS: Cmd[] = COMMANDS.filter((c) => c.listed !== false).map((c) => ({
  name: c.name,
  keys: c.shortcut && shortcutText(c.shortcut),
  run: c.run,
}));

/** Commands that switch the game language: to the game's own or English at any time, to any other language when its
 *  name is typed. */
function useLanguageCommands(typed: string): Cmd[] {
  const { current, languages, game } = useLanguageMenu();
  const needle = typed.toLowerCase();
  return languages
    .filter((l) => l.code !== current?.code)
    .map((l) => ({ l, name: `Game language: ${l.native}` }))
    .filter(({ l, name }) =>
      typed
        ? name.toLowerCase().includes(needle) || l.name.toLowerCase().includes(needle)
        : l.code === game || l.code === ENGLISH,
    )
    .map(({ l, name }) => ({ name, run: () => setLanguage(l.code) }));
}

/** Runs a picked result; `side` is set when it was picked with Ctrl+Enter. */
type Pick = (action: (side: boolean) => void) => void;

/** `text`, with the first match of `query` marked. */
function highlight(text: string, query: string): ReactNode {
  const at = query ? text.toLowerCase().indexOf(query.toLowerCase()) : -1;
  if (at < 0) return text;
  return (
    <>
      {text.slice(0, at)}
      <mark>{text.slice(at, at + query.length)}</mark>
      {text.slice(at + query.length)}
    </>
  );
}

/** `value` once it has stayed the same for `ms`. */
function useSettled(value: string, ms: number): string {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), ms);
    return () => clearTimeout(timer);
  }, [value, ms]);
  return settled;
}

/** Where a hit opens: a Lua function on the Lua API page, anything else as its key. */
const routeOf = (hit: SearchHit): Route =>
  hit.kind === "lua" ? { view: "lua", at: hit.key } : { view: "resource", key: hit.key };

function Results({ query, scope, pick }: { query: string; scope: Scope; pick: Pick }) {
  const typed = query.trim();
  const text = useSettled(typed, 120);
  const searching = scope !== "commands" && typed !== "";
  const search = useSearch(searching ? text : "");
  const hits = searching ? (search.data ?? []) : [];
  const languageCommands = useLanguageCommands(typed);
  const { current, languages } = useLanguageMenu();
  // A string found in another language than the one shown, such as the English of a Finnish name, says so.
  const where = (hit: SearchHit) => {
    const other = hit.language && hit.language !== current?.code;
    const language = other ? languages.find((l) => l.code === hit.language)?.name : undefined;
    return language ? `${language}, ${place(hit)}` : place(hit);
  };
  const commands =
    scope === "all" || scope === "commands"
      ? [...PALETTE_COMMANDS.filter((c) => c.name.toLowerCase().includes(typed.toLowerCase())), ...languageCommands]
      : [];
  const groups = GROUPS.filter((g) => scope === "all" || g.scope === scope);

  return (
    <Command.List className={styles.results} label="Results">
      {searching && search.isError && <div className={styles.note}>{search.error.message}</div>}
      {searching && !search.isError && !search.isFetching && (
        <Command.Empty className={styles.note}>Nothing matches “{typed}”.</Command.Empty>
      )}
      {!searching && scope !== "all" && scope !== "commands" && (
        <div className={styles.note}>Type a name, hex instance, GUID or string text.</div>
      )}
      {groups.map((g) => {
        // A GUID's object can also match by name; each key and string shows once per group.
        const found = new Map(
          hits.filter((h) => g.kinds.includes(h.kind)).map((h) => [`${g.name}:${h.key}:${h.index}`, h]),
        );
        if (found.size === 0) return null;
        return (
          <Command.Group key={g.name} heading={g.name} className={styles.group}>
            {[...found].map(([id, hit]) => (
              <Command.Item
                key={id}
                value={id}
                className={styles.item}
                title={hit.key}
                onSelect={() => pick((side) => navigate(routeOf(hit), { side }))}
              >
                {typeOf(hit.key) === "OBJD" ? (
                  <ObjectMark objectKey={hit.key} size={16} fallback={<Icon name={g.icon} />} />
                ) : (
                  <Icon name={g.icon} />
                )}
                <span className={styles.text}>{hit.text ? highlight(hit.text, text) : <KeyId id={hit.key} />}</span>
                {hit.kind !== "lua" && <span className={styles.where}>{where(hit)}</span>}
              </Command.Item>
            ))}
          </Command.Group>
        );
      })}
      {hits.length >= SEARCH_LIMIT && (
        <div className={styles.note}>First {SEARCH_LIMIT} matches. Type more to narrow them.</div>
      )}
      {commands.length > 0 && (
        <Command.Group heading="Commands" className={styles.group}>
          {commands.map((c) => (
            <Command.Item
              key={c.name}
              value={`command:${c.name}`}
              className={styles.item}
              onSelect={() => pick(() => c.run())}
            >
              <Icon name="cmd" />
              <span className={styles.text}>{highlight(c.name, typed)}</span>
              {c.keys && <span className={styles.where}>{c.keys}</span>}
            </Command.Item>
          ))}
        </Command.Group>
      )}
    </Command.List>
  );
}

/** The palette's content, mounted afresh each time it opens. */
function Body() {
  const [query, setQuery] = useState("");
  const [scope, setScope] = useState<Scope>("all");
  // cmdk selects on Enter without telling which keys were held, so the key press notes it first.
  const side = useRef(false);
  const pick: Pick = (action) => {
    const toSide = side.current;
    side.current = false;
    setPaletteOpen(false);
    action(toSide);
  };

  return (
    <Command
      label="Go to anything"
      shouldFilter={false}
      loop
      onKeyDown={(e) => {
        side.current = e.key === "Enter" && (e.ctrlKey || e.metaKey);
      }}
    >
      <div className={styles.field}>
        <Icon name="search" />
        <Command.Input
          value={query}
          onValueChange={setQuery}
          placeholder="Name, hex instance, GUID or string text"
          spellCheck={false}
        />
      </div>
      <fieldset className={styles.scopes} aria-label="Scope">
        {SCOPES.map(([s, name]) => (
          <button key={s} type="button" aria-pressed={scope === s} onClick={() => setScope(s)}>
            {name}
          </button>
        ))}
      </fieldset>
      <Results query={query} scope={scope} pick={pick} />
      <div className={styles.foot}>
        <span>
          <kbd>↑</kbd> <kbd>↓</kbd> move
        </span>
        <span>
          <kbd>Enter</kbd> open
        </span>
        <span>
          <kbd>Ctrl Enter</kbd> open to the side
        </span>
        <span>
          <kbd>Esc</kbd> close
        </span>
      </div>
    </Command>
  );
}

export function Palette() {
  const open = usePalette((s) => s.open);
  return (
    <Dialog.Root open={open} onOpenChange={setPaletteOpen}>
      <Dialog.Portal>
        <Dialog.Backdrop className={styles.scrim} />
        <Dialog.Popup
          className={styles.palette}
          aria-label="Go to anything"
          finalFocus={() => takeFocusRequest() ?? true}
        >
          <Body />
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
