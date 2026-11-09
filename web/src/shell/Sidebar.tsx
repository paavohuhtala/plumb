import { useLayout } from "../lib/layout";
import { num } from "../lib/format";
import { useCatalog, useLua, useMods, usePacks, useStatus } from "../lib/queries";
import { Section } from "../ui/Section";
import { Segmented } from "../ui/Segmented";
import { SidePanel } from "../ui/SidePanel";
import { CatalogTree } from "./CatalogTree";
import { DocsTree } from "./DocsTree";
import { GameDataTree } from "./GameDataTree";
import { LuaTree } from "./LuaTree";
import { PackageBrowser } from "./PackageBrowser";
import { PacksTree } from "./PacksTree";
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

/** Where content comes from: the Maxis packs, the mods by the folders they are in and the game's own data in the user
 *  folder; or every package by folder. */
function Sources() {
  const mods = useMods();
  const packs = usePacks();
  const files = useLayout((s) => s.sourceFiles);
  const status = useStatus().data;
  const packages = status && status.game_index.packages + (status.user_index?.packages ?? 0);
  const maxis = packs.data?.filter((p) => p.layer === "game").length;
  if (files)
    return (
      <Section title="Packages" count={packages === undefined ? undefined : num(packages)}>
        <PackageBrowser />
      </Section>
    );
  return (
    <>
      <Section title="Maxis" count={maxis === undefined ? undefined : num(maxis)}>
        <PacksTree />
      </Section>
      <Section title="Mods" count={mods.data && num(mods.data.packages.length)}>
        <SourcesTree />
      </Section>
      <Section title="Game data">
        <GameDataTree />
      </Section>
    </>
  );
}

const SOURCE_MODES = [
  ["sources", "Sources"],
  ["files", "Files"],
] as const;

/** Whether the Sources view shows packs and mods or files. */
function SourceMode() {
  const files = useLayout((s) => s.sourceFiles);
  const setFiles = useLayout((s) => s.setSourceFiles);
  return (
    <Segmented
      label="Show"
      options={SOURCE_MODES}
      value={files ? "files" : "sources"}
      onChange={(v) => setFiles(v === "files")}
    />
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
    <SidePanel title={titles[view]} side="left" actions={view === "sources" ? <SourceMode /> : undefined}>
      {view === "browser" && <Browser />}
      {view === "sources" && <Sources />}
      {view === "docs" && <Docs />}
    </SidePanel>
  );
}
