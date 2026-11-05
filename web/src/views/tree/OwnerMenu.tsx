// Who a shared tree is read for: all its users, or one object, whose tree table its calls resolve through.
// A semi-global tree offers its library's users; a global tree offers the object it was opened from.
import { Menu } from "@base-ui/react/menu";
import type { Named } from "../../api/Named";
import type { Tree } from "../../api/Tree";
import { useLibrary } from "../../lib/queries";
import { groupOf } from "../../lib/tree";
import { Icon } from "../../ui/Icon";
import menu from "../../ui/Menu.module.css";
import styles from "./TreePage.module.css";

const ALL = "all";

export function OwnerMenu({
  tree,
  owner,
  onChange,
}: {
  tree: Tree;
  owner: string | null;
  onChange: (owner: string | null) => void;
}) {
  const library = useLibrary(tree.library?.group ?? "", tree.library !== null);
  const users: Named[] = library.data?.users ?? [];
  const named = (group: string) => users.find((u) => groupOf(u.key) === group)?.name;
  const current = owner ? (named(owner) ?? `Group ${owner}`) : "All users";
  const others = owner && !users.some((u) => groupOf(u.key) === owner) ? [owner] : [];
  return (
    <Menu.Root>
      <Menu.Trigger className={styles.owner} aria-label={`Read for: ${current}`}>
        <Icon name="obj" size={13} />
        <span>{current}</span>
        <Icon name="chev" size={12} />
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner side="bottom" align="end" sideOffset={4} className={menu.positioner}>
          <Menu.Popup className={menu.popup}>
            <Menu.RadioGroup
              value={owner ?? ALL}
              onValueChange={(value: string) => onChange(value === ALL ? null : value)}
            >
              <Menu.Group>
                <Menu.GroupLabel className={menu.label}>Read for</Menu.GroupLabel>
                <Item value={ALL} name="All users" />
                {others.map((g) => (
                  <Item key={g} value={g} name={`Group ${g}`} />
                ))}
                {users.map((u) => (
                  <Item key={u.key} value={groupOf(u.key)} name={u.name ?? u.key.replace(/^plumb:/, "")} />
                ))}
              </Menu.Group>
            </Menu.RadioGroup>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

function Item({ value, name }: { value: string; name: string }) {
  return (
    <Menu.RadioItem value={value} className={menu.item} closeOnClick>
      <Menu.RadioItemIndicator className={menu.mark} keepMounted>
        <Icon name="check" size={13} />
      </Menu.RadioItemIndicator>
      <span>{name}</span>
    </Menu.RadioItem>
  );
}
