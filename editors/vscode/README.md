# Plumb for VS Code

Sima and SimAntics assembly (`.sasm`) for The Sims 2 mod source trees: syntax highlighting, and the problems, formatting, hover and go to definition that `plumb lsp` serves from the Plumb daemon. The status bar shows whether the daemon is running and indexing.

The extension runs `plumb` found on `PATH`, or the executable the `plumb.path` setting names, never one from the workspace folder; in an untrusted workspace `plumb.path` comes from user settings only. It runs in the source tree (the folder with `package.toml`), or the nearest folder above it with `plumb.local.toml`, and sends the language server the `.sima` and `.sasm` files and the TOML files of source trees. It needs VS Code 1.101 or later.

## Building

```
pnpm install
pnpm check
pnpm package    # writes plumb.vsix
code --install-extension plumb.vsix
```
