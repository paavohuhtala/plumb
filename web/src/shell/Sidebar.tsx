import { useLayout } from "../lib/layout";
import { num } from "../lib/format";
import { useCatalog, useLua, useMods, useStatus } from "../lib/queries";
import { Section } from "../ui/Section";
import { SidePanel } from "../ui/SidePanel";
import { CatalogTree } from "./CatalogTree";
import { DocsTree } from "./DocsTree";
import { LuaTree } from "./LuaTree";
import { ModsRow } from "./ModsRow";
import { PackageBrowser } from "./PackageBrowser";

const titles = {
  browser: "Browser",
  docs: "Documentation",
  search: "Search",
  project: "Project",
  agents: "Agents",
} as const;

function Browser() {
  const catalog = useCatalog();
  // The package list loads when the section opens; the indexes count its packages.
  const status = useStatus().data;
  const packages = status && status.game_index.packages + (status.user_index?.packages ?? 0);
  const objects = catalog.data?.reduce((n, c) => n + c.count, 0);
  const mods = useMods();
  return (
    <>
      <Section title="Catalog" count={objects === undefined ? undefined : num(objects)}>
        <CatalogTree />
      </Section>
      <Section title="Packages" count={packages === undefined ? undefined : num(packages)} defaultOpen={false}>
        <PackageBrowser />
      </Section>
      <Section title="Mods" count={mods.data && num(mods.data.packages.length)}>
        <ModsRow />
      </Section>
    </>
  );
}

/** References that hold for every install; loaded only when the view is shown. */
function Docs() {
  const lua = useLua();
  const functions = lua.data?.owners.reduce((n, o) => n + o.functions.length, 0);
  return (
    <>
      <Section title="Language">
        <DocsTree prefix="sima-reference" />
      </Section>
      <Section title="Guides">
        <DocsTree prefix="mod-conflicts" />
      </Section>
      <Section title="Formats">
        <DocsTree prefix="formats" />
      </Section>
      <Section title="Lua API" count={functions === undefined ? undefined : num(functions)}>
        <LuaTree />
      </Section>
    </>
  );
}

export function Sidebar() {
  const view = useLayout((s) => s.sidebar);
  return (
    <SidePanel title={titles[view]} side="left">
      {view === "browser" && <Browser />}
      {view === "docs" && <Docs />}
    </SidePanel>
  );
}
