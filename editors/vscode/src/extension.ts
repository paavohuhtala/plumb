// Plumb for VS Code: the language client for `plumb lsp`, and a status bar item that follows
// the daemon (docs/vscode-design.md#the-extension).

import * as fs from "node:fs";
import * as path from "node:path";

import * as vscode from "vscode";
import { LanguageClient, type LanguageClientOptions, type ServerOptions } from "vscode-languageclient/node";

import { find, follow, label, type State } from "./daemon";
import { type Machine, resolveExecutable, workingFolder } from "./locate";

let client: LanguageClient | undefined;

const machine: Machine = {
  platform: process.platform,
  env: process.env,
  isFile: (p) => {
    try {
      return fs.statSync(p).isFile();
    } catch {
      return false;
    }
  },
};

/** The plumb executable the settings name, as an absolute path, if it exists. */
function plumb(): string | undefined {
  const command = vscode.workspace.getConfiguration("plumb").get<string>("path") || "plumb";
  return resolveExecutable(command, machine);
}

/** The mod source trees in the workspace: the folders holding a `package.toml`. */
async function sourceRoots(): Promise<string[]> {
  const found = await vscode.workspace.findFiles("**/package.toml", "**/{node_modules,target,.git}/**");
  return [...new Set(found.map((u) => path.dirname(u.fsPath)))].toSorted();
}

/** Where plumb runs for the source tree at `root`, so it finds the project's `plumb.local.toml`. */
function folderFor(root: string): string {
  const top = vscode.workspace.getWorkspaceFolder(vscode.Uri.file(root))?.uri.fsPath ?? root;
  return workingFolder(root, top, machine);
}

function languageClient(command: string, roots: string[], output: vscode.OutputChannel): LanguageClient {
  const server: ServerOptions = { command, args: ["lsp"], options: { cwd: folderFor(roots[0]) } };
  const options: LanguageClientOptions = {
    documentSelector: [
      { scheme: "file", language: "sima" },
      { scheme: "file", language: "sasm" },
      // TOML forms, only inside source trees.
      ...roots.map((root) => ({ scheme: "file", pattern: `${root.replaceAll("\\", "/")}/**/*.toml` })),
    ],
    outputChannel: output,
  };
  return new LanguageClient("plumb", "Plumb", server, options);
}

function show(item: vscode.StatusBarItem, state: State) {
  const { text, tooltip } = label(state);
  item.text = text;
  item.tooltip = tooltip;
  item.backgroundColor = state.online ? undefined : new vscode.ThemeColor("statusBarItem.warningBackground");
}

export async function activate(context: vscode.ExtensionContext) {
  const output = vscode.window.createOutputChannel("Plumb");
  context.subscriptions.push(
    output,
    vscode.commands.registerCommand("plumb.restartServer", async () => {
      await client?.restart();
    }),
    vscode.commands.registerCommand("plumb.showOutput", () => output.show()),
  );

  const item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left);
  item.command = "plumb.showOutput";
  item.show();
  context.subscriptions.push(item);

  const roots = await sourceRoots();
  const command = plumb();
  if (!command) {
    const reason = "plumb isn't on PATH; set plumb.path to the executable";
    show(item, { online: false, reason });
    output.appendLine(`[daemon] ${reason}`);
    return;
  }
  show(item, { online: false, reason: "Looking for the daemon" });
  let last = "";
  const cwd = roots.length > 0 ? folderFor(roots[0]) : undefined;
  const stop = follow(
    () => find(command, cwd),
    (state) => {
      show(item, state);
      const line = label(state).tooltip;
      if (line !== last) output.appendLine(`[daemon] ${line}`);
      last = line;
    },
  );
  context.subscriptions.push({ dispose: stop });

  if (roots.length === 0) return;
  client = languageClient(command, roots, output);
  await client.start();
}

export async function deactivate() {
  await client?.stop();
}
