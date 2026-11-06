// Plumb for VS Code: the language client for `plumb lsp`, and a status bar item that follows
// the daemon (docs/vscode-design.md#the-extension).

import * as vscode from "vscode";
import { LanguageClient, type LanguageClientOptions, type ServerOptions } from "vscode-languageclient/node";

import { find, follow, label, type State } from "./daemon";

let client: LanguageClient | undefined;

/** The plumb executable the settings name. */
function plumb(): string {
  return vscode.workspace.getConfiguration("plumb").get<string>("path") || "plumb";
}

/** Where plumb runs, so it finds the project's `plumb.local.toml`. */
function folder(): string | undefined {
  return vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
}

function languageClient(output: vscode.OutputChannel): LanguageClient {
  const server: ServerOptions = { command: plumb(), args: ["lsp"], options: { cwd: folder() } };
  const options: LanguageClientOptions = {
    documentSelector: [
      { scheme: "file", language: "sima" },
      { scheme: "file", language: "sasm" },
      { scheme: "file", pattern: "**/*.toml" },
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
  client = languageClient(output);
  context.subscriptions.push(
    output,
    vscode.commands.registerCommand("plumb.restartServer", async () => {
      await client?.restart();
    }),
    vscode.commands.registerCommand("plumb.showOutput", () => output.show()),
  );

  const item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left);
  item.command = "plumb.showOutput";
  show(item, { online: false, reason: "Looking for the daemon" });
  item.show();
  let last = "";
  const stop = follow(
    () => find(plumb(), folder()),
    (state) => {
      show(item, state);
      const line = label(state).tooltip;
      if (line !== last) output.appendLine(`[daemon] ${line}`);
      last = line;
    },
  );
  context.subscriptions.push(item, { dispose: stop });

  await client.start();
}

export async function deactivate() {
  await client?.stop();
}
