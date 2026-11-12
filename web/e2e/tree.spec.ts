import { expect, test } from "./fixtures";
import type { Source } from "../src/api/Source";
import { ANNOTATION_FILE, OLDER, object, tree } from "./mock";

test("a tree page shows its Sima for all users, its assembly and its calls", async ({
  page,
  visit,
  inspector,
  statusBar,
  bottomPanel,
  resourcePage,
}) => {
  await visit({ view: "resource", key: tree.uri });
  await expect(resourcePage.sima.locator).toContainText("bhav(0x1001)()");
  await expect(statusBar.locator).toContainText("1 hint");
  await resourcePage.button("1 hint").click();
  await expect(bottomPanel.problems).toContainText("The users' trees at 0x1001 differ.");
  await expect(resourcePage.button("Read for: All users")).toBeVisible();
  await expect(inspector.locator).toContainText("2 (channel, timer)");

  await resourcePage.button("Assembly").click();
  await expect(page).toHaveURL(/part=assembly/);
  const assembly = resourcePage.assembly;
  await expect(assembly.locator).toContainText('call global "Idle" () -> true');
  await expect(assembly.locator).not.toContainText("unused(");
  await resourcePage.button("Every byte").click();
  await expect(assembly.locator).toContainText("unused(b2: 0x01)");
  await assembly.text('call global "Idle"').click();

  await resourcePage.button("Graph").click();
  const graph = resourcePage.graph;
  const picked = graph.selected.last();
  await expect(picked).toContainText('call global "Idle" ()');
  await expect(picked).not.toContainText("->");
  await expect(graph.locator).toContainText("false");
  await graph.text('call private "Find Channel"').click();
  await resourcePage.button("Assembly").click();
  await expect(assembly.selected).toContainText('call private "Find Channel"');

  await resourcePage.button("Calls").click();
  const calls = resourcePage.callGraph;
  await expect(calls.getByRole("button", { name: /^Watch/ })).toContainText("action");
  await expect(calls.getByRole("button", { name: /^Idle/ })).toContainText("BHAV 0x118");
  await expect(calls).toContainText("private 0x1001 of the running object");
  await resourcePage.button("List").click();
  await expect(resourcePage.callers).toContainText('"Watch" action');
  await resourcePage.button("Callees").click();
  await expect(resourcePage.callees).toContainText("private 0x1001 of the running object");
  await resourcePage.callees.getByRole("button", { name: "Idle" }).click();
  await expect(page).toHaveURL(/BHAV%2F7FD46CD0%2F118/);
});

test("a shared tree opened from an object is read for it, and can be read for all users", async ({
  page,
  visit,
  titleBar,
  editors,
  statusBar,
  bottomPanel,
  resourcePage,
}) => {
  await visit({ view: "resource", key: object.uri, part: "interactions" });
  await resourcePage.interactions.locator.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(page).toHaveURL(/owner%3D7F2785FB/);
  const sima = resourcePage.sima;
  await expect(sima.locator).toContainText("find_channel()");
  await expect(resourcePage.button(`Read for: ${object.name}`)).toBeVisible();

  await sima.name("idle").hover();
  await expect(page.getByText("Semi-global 2010, TelevisionGlobals")).toBeVisible();
  await page.mouse.move(0, 0);
  await statusBar.button("1 hint").click();
  await bottomPanel.problems.getByRole("button", { name: /printed in more than one place/ }).click();
  await expect(sima.selected).toHaveText("    idle()");

  await sima.text("find_channel").click();
  await page.keyboard.press("ArrowDown");
  await expect(sima.selected).toHaveText("    idle()");
  await page.keyboard.press("ArrowUp");
  await expect(sima.selected).toHaveText("    find_channel()");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/tree%2F7F2785FB%2F1001/);
  await titleBar.back.click();

  await sima.name("idle").dblclick();
  await expect(page).toHaveURL(/tree%2F7FD46CD0%2F118/);
  await titleBar.back.click();
  await expect(sima.locator).toContainText("find_channel()");

  const readFor = await resourcePage.openReadFor();
  await readFor.choose("All users");
  await expect(sima.locator).toContainText("bhav(0x1001)()");
  await expect(page).not.toHaveURL(/owner/);
  await expect(editors.tabs).toHaveCount(1);
});

test("a split shows two views that share the selection, and Space switches assembly and graph", async ({
  page,
  visit,
  resourcePage,
}) => {
  await visit({ view: "resource", key: tree.uri });
  await expect(resourcePage.sima.locator).toBeVisible();
  await resourcePage.button("Split editor").click();
  const assembly = resourcePage.assembly;
  await assembly.text('call private "Find Channel"').click();
  await page.keyboard.press(" ");
  const graph = resourcePage.graph;
  await expect(graph.selected.last()).toContainText('call private "Find Channel"');
  await expect(assembly.locator).toHaveCount(0);
  await graph.locator.click({ position: { x: 5, y: 5 } });
  await page.keyboard.press(" ");
  await expect(assembly.selected).toContainText('call private "Find Channel"');
  await expect(resourcePage.sima.locator).toBeVisible();
  await resourcePage.button("Close this view").click();
  await expect(assembly.locator).toHaveCount(0);
});

test("X lists a name's references, and a call opens its tree at the calling node", async ({
  page,
  visit,
  resourcePage,
}) => {
  await visit({ view: "resource", key: `${tree.key}?owner=7F2785FB` });
  await resourcePage.sima.name("idle").click();
  const asked = page.waitForRequest((r) => r.url().includes("/api/references?"));
  await page.keyboard.press("x");
  expect(new URL((await asked).url()).searchParams.get("key")).toBe("plumb:BHAV/7FD46CD0/118");
  const used = page.getByRole("region", { name: "Used by" });
  await expect(used).toContainText("call at node 1");
  await expect(used).toContainText("action of interaction 0");
  await expect(page.getByRole("region", { name: "Uses" })).toContainText("Idle");

  await used.getByRole("button", { name: "Interaction - Watch" }).click();
  await expect(page).toHaveURL(/key=plumb%3ABHAV%2F7F92832C%2F2010$/);
  await resourcePage.button("Assembly").click();
  await expect(resourcePage.assembly.selected).toContainText('call global "Idle"');
});

test("the arrow keys step through the graph, and ; comments on the selected node in the inspector", async ({
  page,
  visit,
  inspector,
  resourcePage,
}) => {
  await visit({ view: "resource", key: tree.key, part: "graph" });
  const graph = resourcePage.graph;
  await graph.text('call private "Find Channel"').click();
  await page.keyboard.press("ArrowDown");
  await expect(graph.selectedNode).toContainText('call global "Idle"');
  await page.keyboard.press("ArrowUp");
  await expect(graph.selectedNode).toContainText('call private "Find Channel"');
  await page.keyboard.press(";");
  const comment = inspector.textbox("Comment on node 0");
  await expect(comment).toBeFocused();
  await comment.fill("Pick a channel");
  await comment.press("Enter");
  await expect(graph.locator).toContainText("// Pick a channel");
});

test("the inspector and status bar show the selected node, and the code strip counts its callers", async ({
  page,
  visit,
  inspector,
  statusBar,
  bottomPanel,
  resourcePage,
}) => {
  await visit({ view: "resource", key: tree.key, part: "graph" });
  await resourcePage.graph.text('call private "Find Channel"').click();
  const node = inspector.region("Node 0");
  await expect(node).toContainText("Runsexpr");
  await expect(node).toContainText("Opcode0x0002");
  await expect(node).toContainText("expressionparam[0] == 0");
  await expect(node.getByLabel("Operand bytes")).toContainText("00 00 05 00 00 00 00 00");
  await expect(statusBar.locator).toContainText("Node 0, expr");
  // An exit to another node selects it.
  await node.getByRole("button", { name: "n1" }).click();
  await expect(statusBar.locator).toContainText("Node 1, Function - Channel Get");

  await resourcePage.button("Sima").click();
  await page.getByRole("button", { name: "1 caller" }).click();
  await expect(bottomPanel.tab("References", true)).toBeVisible();
});

test("Overrides compares the copy in use with the one beneath it", async ({ visit, resourcePage }) => {
  await visit({ view: "resource", key: tree.key, part: "overrides" });
  const view = resourcePage.locator;
  await expect(view.getByRole("combobox", { name: "Older version" })).toHaveValue(OLDER);
  const diff = resourcePage.region("Differences");
  await expect(diff).toContainText('call private "Find Channel" ()      -> n1 else true');
  await expect(diff).toContainText('call private "Find Channel" ()      -> n1 else false');
  await resourcePage.button("Every byte").click();
  await expect(diff).toContainText("unused(b2: 0x01)");
  await resourcePage.button("Sima", true).last().click();
  await expect(view.getByText("No differences in this syntax.")).toBeVisible();
});

test("a copy beneath the one in use opens with its own code and graph", async ({ page, visit, resourcePage }) => {
  await visit({ view: "resource", key: tree.key, part: "overrides" });
  await resourcePage.button("Open this copy").click();
  await expect(page).toHaveURL(new RegExp(`copy=${OLDER}`));
  await expect(resourcePage.locator).toContainText("not the one the game uses");

  const asked = page.waitForRequest((r) => r.url().includes("/api/graph") && r.url().includes(`copy=${OLDER}`));
  await resourcePage.show("Graph");
  await asked;
  await expect(page).toHaveURL(new RegExp(`part=graph&copy=${OLDER}`));
  // The older copy's call returns true where the one in use fails: no exit leaves false.
  const graph = resourcePage.graph;
  await expect(graph.text("true", true)).toHaveCount(2);
  await expect(graph.text("false", true)).toHaveCount(0);

  await resourcePage.button("Show the copy in use").click();
  await expect(page).not.toHaveURL(/copy=/);
  await expect(graph.text("false", true)).toHaveCount(1);
});

test("a version from the pack history opens as code of its own", async ({ page, visit, resourcePage }) => {
  const EARLIER = "9".repeat(32);
  await page.route("**/api/history?*", (route) =>
    route.fulfill({
      json: {
        key: tree.key,
        files: [
          {
            rel: "Res/Objects/objects.package",
            resource: 0,
            versions: [
              { packs: ["Base", "EP1"], hash: EARLIER, changes: null },
              { packs: ["EP2", "SP9"], hash: "0".repeat(32), changes: null },
            ],
          },
        ],
      },
    }),
  );
  await visit({ view: "resource", key: tree.key, part: "overrides" });
  await resourcePage.locator.getByRole("combobox", { name: "Older version" }).selectOption({ label: "Base to EP1" });
  await resourcePage.button("Open the older version").click();
  await expect(page).toHaveURL(new RegExp(`copy=${EARLIER}`));
  await expect(resourcePage.locator).toContainText("An earlier copy, not the one the game uses.");
});

test("comments and variable names are written as annotations, from the code and the inspector", async ({
  page,
  visit,
  inspector,
  resourcePage,
}) => {
  await visit({ view: "resource", key: `${tree.key}?owner=7F2785FB` });
  const sima = resourcePage.sima;

  await sima.text("find_channel").click();
  await page.keyboard.press(";");
  const comment = sima.textbox("Comment on node 0");
  await comment.fill("Pick the channel with the most fun");
  await comment.press("Enter");
  await expect(comment).toHaveCount(0);
  await expect(inspector.textbox("Comment on node 0")).toHaveValue("Pick the channel with the most fun");

  const local = sima.name("local[0]");
  await local.click();
  await page.keyboard.press("n");
  const name = sima.textbox("Name of local[0]");
  await name.fill("channel");
  await name.press("Enter");
  await expect(inspector.textbox("Name of local[0]")).toHaveValue("channel");
  const type = inspector.textbox("Type of local[0]");
  await type.fill("Channel");
  await type.press("Enter");
  await expect(local).toHaveAttribute("title", "Channel");

  await resourcePage.button("Graph").click();
  await expect(resourcePage.graph.locator).toContainText("// Pick the channel with the most fun");
});

test("annotations written against another copy are a problem that names their file", async ({
  page,
  visit,
  inspector,
  statusBar,
  bottomPanel,
}) => {
  const path = ANNOTATION_FILE;
  const stale: Source = {
    key: tree.key,
    syntax: "sima",
    origin: "decompiled",
    path: null,
    owner: null,
    partial: null,
    text: "fn interaction_watch() -> bool {\n}\n",
    tokens: [],
    map: [],
    diagnostics: [
      {
        severity: "warning",
        code: "stale_annotations",
        message: "The annotations were written against another copy of this tree.",
        range: null,
        nodes: [],
      },
    ],
    annotations: { path, stale: true, variables: [], comments: [{ node: 0, text: "Old note" }] },
    declarations: [],
    version: "0000000000000004",
  };
  await page.route("**/api/source?*", (route) => route.fulfill({ json: stale }));
  await visit({ view: "resource", key: tree.uri });
  await statusBar.button("1 problem").click();
  const problems = bottomPanel.problems;
  await expect(problems).toContainText("written against another copy");
  await expect(problems).toContainText(path);
  await expect(problems.getByRole("button", { name: "Copy path" })).toBeVisible();
  const opened = page.waitForRequest((r) => r.url().endsWith("/api/open") && r.postDataJSON().path === path);
  await problems.getByRole("button", { name: "Open" }).click();
  await opened;
  await expect(problems.getByRole("alert")).toHaveCount(0);
  await expect(inspector.locator).toContainText("so not applied");
});

test("a tree the decompiler can't structure shows as assembly, and says so", async ({ page, visit, resourcePage }) => {
  const failed: Source = {
    key: tree.key,
    syntax: "sasm_exact",
    origin: "disassembled",
    path: null,
    owner: null,
    partial: null,
    text: 'bhav 0x2010 "Interaction - Watch" {\n}\n',
    tokens: [],
    map: [],
    diagnostics: [
      { severity: "error", code: "decompile_failed", message: "node 4 jumps out of its loop", range: null, nodes: [] },
    ],
    version: "0000000000000003",
    annotations: null,
    declarations: [],
  };
  await page.route("**/api/source?*", (route) => route.fulfill({ json: failed }));
  await visit({ view: "resource", key: tree.uri });
  await expect(
    resourcePage.locator.getByText("The decompiler couldn't structure this tree, so it shows as assembly."),
  ).toBeVisible();
  await expect(resourcePage.assembly.locator).toContainText('bhav 0x2010 "Interaction - Watch"');
  await expect(resourcePage.button(/hint/)).toHaveCount(0);
});
