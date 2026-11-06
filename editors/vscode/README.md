# Plumb for VS Code

Sima and SimAntics assembly (`.sasm`) for The Sims 2 mod source trees: syntax highlighting, and the problems, formatting, hover and go to definition that `plumb lsp` serves from the Plumb daemon. The status bar shows whether the daemon is running and indexing.

The extension runs `plumb` from `PATH`, or the executable the `plumb.path` setting names, in the first workspace folder.

## Building

```
pnpm install
pnpm check
pnpm package    # writes plumb.vsix
code --install-extension plumb.vsix
```
