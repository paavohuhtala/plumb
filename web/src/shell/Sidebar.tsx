import { useLayout } from "../lib/layout";
import { useCatalog, useLua, useMods, usePackages } from "../lib/queries";
import { Section } from "../ui/Section";
import { SidePanel } from "../ui/SidePanel";
import { CatalogTree } from "./CatalogTree";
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
  const packages = usePackages();
  const objects = catalog.data?.reduce((n, c) => n + c.count, 0);
  const mods = useMods();
  return (
    <>
      <Section title="Catalog" count={objects?.toLocaleString("en-US")}>
        <CatalogTree />
      </Section>
      <Section title="Packages" count={packages.data?.total.toLocaleString("en-US")} defaultOpen={false}>
        <PackageBrowser />
      </Section>
      <Section title="Mods" count={mods.data?.packages.length.toLocaleString("en-US")}>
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
    <Section title="Lua API" count={functions?.toLocaleString("en-US")}>
      <LuaTree />
    </Section>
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
