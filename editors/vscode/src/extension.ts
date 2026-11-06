// Plumb for VS Code: the language client for `plumb lsp`, and a status bar item that follows
// the daemon (docs/vscode-design.md#the-extension).

import * as vscode from "vscode";
import { LanguageClient, type LanguageClientOptions, type ServerOptions } from "vscode-languageclient/node";

import { find, follow, type State } from "./daemon";

let client: LanguageClient | undefined;

/** The plumb executable the settings name. */
function plumb(): string {
  return vscode.workspace.getConfiguration("plumb").get<string>("path") || "plumb";
}

/** Where plumb runs, so it finds the project's `plumb.local.toml`. */
function folder(): string | undefined {
  return vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;
}

function languageClient(): LanguageClient {
  const server: ServerOptions = { command: plumb(), args: ["lsp"], options: { cwd: folder() } };
  const options: LanguageClientOptions = {
    documentSelector: [
      { scheme: "file", language: "sima" },
      { scheme: "file", language: "sasm" },
      { scheme: "file", pattern: "**/*.toml" },
    ],
  };
  return new LanguageClient("plumb", "Plumb", server, options);
}

function show(item: vscode.StatusBarItem, state: State) {
  if (!state.online) {
    item.text = "$(debug-disconnect) Plumb";
    item.tooltip = "No Plumb daemon";
  } else if (state.indexing) {
    item.text = "$(sync~spin) Plumb";
    item.tooltip = `Indexing the ${state.indexing} layer`;
  } else {
    item.text = "$(plug) Plumb";
    item.tooltip = `Plumb ${state.version}`;
  }
}

export async function activate(context: vscode.ExtensionContext) {
  client = languageClient();
  context.subscriptions.push(
    vscode.commands.registerCommand("plumb.restartServer", async () => {
      await client?.restart();
    }),
  );

  const item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left);
  show(item, { online: false });
  item.show();
  const stop = follow(
    () => find(plumb(), folder()),
    (state) => show(item, state),
  );
  context.subscriptions.push(item, { dispose: stop });

  await client.start();
}

export async function deactivate() {
  await client?.stop();
}
