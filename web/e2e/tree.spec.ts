import { expect, test } from "./fixtures";
import type { Source } from "../src/api/Source";
import { ANNOTATION_FILE, OLDER, object, tree } from "./mock";

test("a tree page shows its Sima for all users, its assembly and its calls", async ({ page, visit }) => {
  await visit({ view: "resource", key: tree.uri });
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("region", { name: "Sima" })).toContainText("bhav(0x1001)()");
  await expect(page.getByRole("contentinfo")).toContainText("1 hint");
  await editors.getByRole("button", { name: "1 hint" }).click();
  await expect(page.getByRole("list", { name: "Problems" })).toContainText("The users' trees at 0x1001 differ.");
  await expect(editors.getByRole("button", { name: "Read for: All users" })).toBeVisible();
  await expect(page.getByRole("complementary", { name: "Inspector" })).toContainText("2 (channel, timer)");

  await editors.getByRole("button", { name: "Assembly" }).click();
  await expect(page).toHaveURL(/part=assembly/);
  const assembly = editors.getByRole("region", { name: "Assembly" });
  await expect(assembly).toContainText('call global "Idle" () -> true');
  await expect(assembly).not.toContainText("unused(");
  await editors.getByRole("button", { name: "Every byte" }).click();
  await expect(assembly).toContainText("unused(b2: 0x01)");
  await assembly.getByText('call global "Idle"').click();

  await editors.getByRole("button", { name: "Graph" }).click();
  const graph = editors.getByRole("region", { name: "Graph" });
  const picked = graph.locator("[data-selected]").last();
  await expect(picked).toContainText('call global "Idle" ()');
  await expect(picked).not.toContainText("->");
  await expect(graph).toContainText("false");
  await graph.getByText('call private "Find Channel"').click();
  await editors.getByRole("button", { name: "Assembly" }).click();
  await expect(assembly.locator("[data-selected]")).toContainText('call private "Find Channel"');

  await editors.getByRole("button", { name: "Calls" }).click();
  const calls = editors.getByRole("region", { name: "Call graph" });
  await expect(calls.getByRole("button", { name: /^Watch/ })).toContainText("action");
  await expect(calls.getByRole("button", { name: /^Idle/ })).toContainText("BHAV 0x118");
  await expect(calls).toContainText("private 0x1001 of the running object");
  await editors.getByRole("button", { name: "List" }).click();
  await expect(editors.getByRole("list", { name: "Callers" })).toContainText('"Watch" action');
  await editors.getByRole("button", { name: "Callees" }).click();
  const callees = editors.getByRole("list", { name: "Callees" });
  await expect(callees).toContainText("private 0x1001 of the running object");
  await callees.getByRole("button", { name: "Idle" }).click();
  await expect(page).toHaveURL(/BHAV%2F7FD46CD0%2F118/);
});

test("a shared tree opened from an object is read for it, and can be read for all users", async ({ page, visit }) => {
  await visit({ view: "resource", key: object.uri, part: "interactions" });
  const grid = page.getByRole("grid", { name: "Interactions" });
  await grid.getByRole("button", { name: "Interaction - Watch", exact: true }).click();
  await expect(page).toHaveURL(/owner%3D7F2785FB/);
  const editors = page.getByRole("region", { name: "Editors" });
  const sima = editors.getByRole("region", { name: "Sima" });
  await expect(sima).toContainText("find_channel()");
  await expect(editors.getByRole("button", { name: `Read for: ${object.name}` })).toBeVisible();

  await sima.getByRole("button", { name: "idle" }).hover();
  await expect(page.getByText("Semi-global 2010, TelevisionGlobals")).toBeVisible();
  await page.mouse.move(0, 0);
  await page.getByRole("contentinfo").getByRole("button", { name: "1 hint" }).click();
  await page
    .getByRole("list", { name: "Problems" })
    .getByRole("button", { name: /printed in more than one place/ })
    .click();
  await expect(sima.locator("[data-selected]")).toHaveText("    idle()");

  await sima.getByText("find_channel").click();
  await page.keyboard.press("ArrowDown");
  await expect(sima.locator("[data-selected]")).toHaveText("    idle()");
  await page.keyboard.press("ArrowUp");
  await expect(sima.locator("[data-selected]")).toHaveText("    find_channel()");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/tree%2F7F2785FB%2F1001/);
  await page.getByRole("button", { name: "Back (Alt+Left)" }).click();

  await sima.getByRole("button", { name: "idle" }).dblclick();
  await expect(page).toHaveURL(/tree%2F7FD46CD0%2F118/);
  await page.getByRole("button", { name: "Back (Alt+Left)" }).click();
  await expect(sima).toContainText("find_channel()");

  await editors.getByRole("button", { name: /^Read for:/ }).click();
  await page.getByRole("menuitemradio", { name: "All users" }).click();
  await expect(sima).toContainText("bhav(0x1001)()");
  await expect(page).not.toHaveURL(/owner/);
  await expect(editors.getByRole("tab")).toHaveCount(1);
});

test("a split shows two views that share the selection, and Space switches assembly and graph", async ({
  page,
  visit,
}) => {
  await visit({ view: "resource", key: tree.uri });
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("region", { name: "Sima" })).toBeVisible();
  await editors.getByRole("button", { name: "Split editor" }).click();
  const assembly = editors.getByRole("region", { name: "Assembly" });
  await assembly.getByText('call private "Find Channel"').click();
  await page.keyboard.press(" ");
  const graph = editors.getByRole("region", { name: "Graph" });
  await expect(graph.locator("[data-selected]").last()).toContainText('call private "Find Channel"');
  await expect(assembly).toHaveCount(0);
  await graph.click({ position: { x: 5, y: 5 } });
  await page.keyboard.press(" ");
  await expect(assembly.locator("[data-selected]")).toContainText('call private "Find Channel"');
  await expect(editors.getByRole("region", { name: "Sima" })).toBeVisible();
  await editors.getByRole("button", { name: "Close this view" }).click();
  await expect(assembly).toHaveCount(0);
});

test("X lists a name's references, and a call opens its tree at the calling node", async ({ page, visit }) => {
  await visit({ view: "resource", key: `${tree.key}?owner=7F2785FB` });
  const editors = page.getByRole("region", { name: "Editors" });
  const sima = editors.getByRole("region", { name: "Sima" });
  await sima.getByRole("button", { name: "idle" }).click();
  const asked = page.waitForRequest((r) => r.url().includes("/api/references?"));
  await page.keyboard.press("x");
  expect(new URL((await asked).url()).searchParams.get("key")).toBe("plumb:BHAV/7FD46CD0/118");
  const used = page.getByRole("region", { name: "Used by" });
  await expect(used).toContainText("call at node 1");
  await expect(used).toContainText("action of interaction 0");
  await expect(page.getByRole("region", { name: "Uses" })).toContainText("Idle");

  await used.getByRole("button", { name: "Interaction - Watch" }).click();
  await expect(page).toHaveURL(/key=plumb%3ABHAV%2F7F92832C%2F2010$/);
  await editors.getByRole("button", { name: "Assembly" }).click();
  await expect(editors.getByRole("region", { name: "Assembly" }).locator("[data-selected]")).toContainText(
    'call global "Idle"',
  );
});

test("the arrow keys step through the graph, and ; comments on the selected node in the inspector", async ({
  page,
  visit,
}) => {
  await visit({ view: "resource", key: tree.key, part: "graph" });
  const graph = page.getByRole("region", { name: "Graph" });
  await graph.getByText('call private "Find Channel"').click();
  await page.keyboard.press("ArrowDown");
  await expect(graph.locator("[data-node][data-selected]")).toContainText('call global "Idle"');
  await page.keyboard.press("ArrowUp");
  await expect(graph.locator("[data-node][data-selected]")).toContainText('call private "Find Channel"');
  await page.keyboard.press(";");
  const comment = page
    .getByRole("complementary", { name: "Inspector" })
    .getByRole("textbox", { name: "Comment on node 0" });
  await expect(comment).toBeFocused();
  await comment.fill("Pick a channel");
  await comment.press("Enter");
  await expect(graph).toContainText("// Pick a channel");
});

test("the inspector and status bar show the selected node, and the code strip counts its callers", async ({
  page,
  visit,
}) => {
  await visit({ view: "resource", key: tree.key, part: "graph" });
  const graph = page.getByRole("region", { name: "Graph" });
  await graph.getByText('call private "Find Channel"').click();
  const node = page.getByRole("complementary", { name: "Inspector" }).getByRole("region", { name: "Node 0" });
  await expect(node).toContainText("Runsexpr");
  await expect(node).toContainText("Opcode0x0002");
  await expect(node).toContainText("expressionparam[0] == 0");
  await expect(node.getByLabel("Operand bytes")).toContainText("00 00 05 00 00 00 00 00");
  await expect(page.getByRole("contentinfo")).toContainText("Node 0, expr");
  // An exit to another node selects it.
  await node.getByRole("button", { name: "n1" }).click();
  await expect(page.getByRole("contentinfo")).toContainText("Node 1, Function - Channel Get");

  await page.getByRole("region", { name: "Editors" }).getByRole("button", { name: "Sima" }).click();
  await page.getByRole("button", { name: "1 caller" }).click();
  await expect(page.getByRole("tab", { name: "References", selected: true })).toBeVisible();
});

test("Overrides compares the copy in use with the one beneath it", async ({ page, visit }) => {
  await visit({ view: "resource", key: tree.key, part: "overrides" });
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(editors.getByRole("combobox", { name: "Older version" })).toHaveValue(OLDER);
  const diff = editors.getByRole("region", { name: "Differences" });
  await expect(diff).toContainText('call private "Find Channel" ()      -> n1 else true');
  await expect(diff).toContainText('call private "Find Channel" ()      -> n1 else false');
  await editors.getByRole("button", { name: "Every byte" }).click();
  await expect(diff).toContainText("unused(b2: 0x01)");
  await editors.getByRole("button", { name: "Sima", exact: true }).last().click();
  await expect(editors.getByText("No differences in this syntax.")).toBeVisible();
});

test("a copy beneath the one in use opens with its own code and graph", async ({ page, visit }) => {
  await visit({ view: "resource", key: tree.key, part: "overrides" });
  const editors = page.getByRole("region", { name: "Editors" });
  await editors.getByRole("button", { name: "Open this copy" }).click();
  await expect(page).toHaveURL(new RegExp(`copy=${OLDER}`));
  await expect(editors).toContainText("not the one the game uses");

  const asked = page.waitForRequest((r) => r.url().includes("/api/graph") && r.url().includes(`copy=${OLDER}`));
  await editors.getByRole("button", { name: "Graph", exact: true }).click();
  await asked;
  await expect(page).toHaveURL(new RegExp(`part=graph&copy=${OLDER}`));
  // The older copy's call returns true where the one in use fails: no exit leaves false.
  const graph = editors.getByRole("region", { name: "Graph" });
  await expect(graph.getByText("true", { exact: true })).toHaveCount(2);
  await expect(graph.getByText("false", { exact: true })).toHaveCount(0);

  await editors.getByRole("button", { name: "Show the copy in use" }).click();
  await expect(page).not.toHaveURL(/copy=/);
  await expect(graph.getByText("false", { exact: true })).toHaveCount(1);
});

test("a version from the pack history opens as code of its own", async ({ page, visit }) => {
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
  const editors = page.getByRole("region", { name: "Editors" });
  await editors.getByRole("combobox", { name: "Older version" }).selectOption({ label: "Base to EP1" });
  await editors.getByRole("button", { name: "Open the older version" }).click();
  await expect(page).toHaveURL(new RegExp(`copy=${EARLIER}`));
  await expect(editors).toContainText("An earlier copy, not the one the game uses.");
});

test("comments and variable names are written as annotations, from the code and the inspector", async ({
  page,
  visit,
}) => {
  await visit({ view: "resource", key: `${tree.key}?owner=7F2785FB` });
  const sima = page.getByRole("region", { name: "Editors" }).getByRole("region", { name: "Sima" });
  const inspector = page.getByRole("complementary", { name: "Inspector" });

  await sima.getByText("find_channel").click();
  await page.keyboard.press(";");
  const comment = sima.getByRole("textbox", { name: "Comment on node 0" });
  await comment.fill("Pick the channel with the most fun");
  await comment.press("Enter");
  await expect(comment).toHaveCount(0);
  await expect(inspector.getByRole("textbox", { name: "Comment on node 0" })).toHaveValue(
    "Pick the channel with the most fun",
  );

  const local = sima.getByRole("button", { name: "local[0]" });
  await local.click();
  await page.keyboard.press("n");
  const name = sima.getByRole("textbox", { name: "Name of local[0]" });
  await name.fill("channel");
  await name.press("Enter");
  await expect(inspector.getByRole("textbox", { name: "Name of local[0]" })).toHaveValue("channel");
  const type = inspector.getByRole("textbox", { name: "Type of local[0]" });
  await type.fill("Channel");
  await type.press("Enter");
  await expect(local).toHaveAttribute("title", "Channel");

  await page.getByRole("region", { name: "Editors" }).getByRole("button", { name: "Graph" }).click();
  await expect(page.getByRole("region", { name: "Graph" })).toContainText("// Pick the channel with the most fun");
});

test("annotations written against another copy are a problem that names their file", async ({ page, visit }) => {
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
  await page.getByRole("contentinfo").getByRole("button", { name: "1 problem" }).click();
  const problems = page.getByRole("list", { name: "Problems" });
  await expect(problems).toContainText("written against another copy");
  await expect(problems).toContainText(path);
  await expect(problems.getByRole("button", { name: "Copy path" })).toBeVisible();
  const opened = page.waitForRequest((r) => r.url().endsWith("/api/open") && r.postDataJSON().path === path);
  await problems.getByRole("button", { name: "Open" }).click();
  await opened;
  await expect(problems.getByRole("alert")).toHaveCount(0);
  await expect(page.getByRole("complementary", { name: "Inspector" })).toContainText("so not applied");
});

test("a tree the decompiler can't structure shows as assembly, and says so", async ({ page, visit }) => {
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
  const editors = page.getByRole("region", { name: "Editors" });
  await expect(
    editors.getByText("The decompiler couldn't structure this tree, so it shows as assembly."),
  ).toBeVisible();
  await expect(editors.getByRole("region", { name: "Assembly" })).toContainText('bhav 0x2010 "Interaction - Watch"');
  await expect(editors.getByRole("button", { name: /hint/ })).toHaveCount(0);
});
