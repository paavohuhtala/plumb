import { useLayout } from "../lib/layout";
import { num } from "../lib/format";
import { useCatalog, useLua, useMods, useStatus } from "../lib/queries";
import { Section } from "../ui/Section";
import { SidePanel } from "../ui/SidePanel";
import { CatalogTree } from "./CatalogTree";
import { DocsTree } from "./DocsTree";
import { GameDataTree } from "./GameDataTree";
import { LuaTree } from "./LuaTree";
import { PackageBrowser } from "./PackageBrowser";
import { SourcesTree } from "./SourcesTree";

const titles = {
  browser: "Browser",
  sources: "Sources",
  docs: "Documentation",
  search: "Search",
  project: "Project",
  agents: "Agents",
} as const;

function Browser() {
  const catalog = useCatalog();
  const objects = catalog.data?.reduce((n, c) => n + c.count, 0);
  return (
    <>
      <Section title="Catalog" count={objects === undefined ? undefined : num(objects)}>
        <CatalogTree />
      </Section>
    </>
  );
}

/** Where content comes from: the mods by the folders they are in, the game's own data in the user folder, and every
 * package by folder. */
function Sources() {
  const mods = useMods();
  const status = useStatus().data;
  const packages = status && status.game_index.packages + (status.user_index?.packages ?? 0);
  return (
    <>
      <Section title="Mods" count={mods.data && num(mods.data.packages.length)}>
        <SourcesTree />
      </Section>
      <Section title="Game data">
        <GameDataTree />
      </Section>
      <Section title="Packages" count={packages === undefined ? undefined : num(packages)} defaultOpen={false}>
        <PackageBrowser />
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
      {view === "sources" && <Sources />}
      {view === "docs" && <Docs />}
    </SidePanel>
  );
}
