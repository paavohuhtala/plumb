# CLI design

The `plumb` binary is one client of the shared core ([toolchain plan](toolchain-plan.md#architecture)). It serves three audiences. Modders run the project loop. Agents and scripts run queries whose output matches the MCP tools. Toolchain developers run corpus surveys. The command tree keeps the modder loop short, groups everything else by the thing it acts on, and names commands the same way the MCP tools and HTTP routes are named.

## Command tree

```
plumb [--config <file>] [--db <file>] <command>

  unpack <package> -o <dir>          package → source tree
  build [<dir>] [-o <package>]       source tree → package
  set <file> <key> [<value>]         one value in a tree's TOML file (--remove)
  extract <query> -o <dir>           a game object as an overriding source tree
  clone <tree> -o <dir> --name <n>   a tree as a standalone object
  new, check, deploy, fmt, test      to come, with mod.toml and Sima

  resource (res)                     one resource in the effective view
    read <key>                       its text form (--package <file>: from that file)
    references (refs) <key>          what it refers to and what refers to it
    overrides <key>                  its live copies, the winner first (--fields)
    history <key>                    its versions across the packs (--fields)
    search <text>                    keys, GUIDs, names and strings
    callers, callees, diff, annotate to come

  package (pkg)                      package files on disk, no install needed
    ls <file>                        header and entries
    disasm <file>                    BHAVs to .sasm (--group, --instance, -o)
    asm <source> --group <g> -o <f>  .sasm to a package of BHAVs (--context)
    diff <a> <b>                     to come

  index
    update                           build or update the game and user-content indexes
    status                           index files, last update, packages out of date
    sql <query>                      to come: read-only SQL over the index

  daemon
    run                              the daemon in the foreground (--port)
    stop
    status                           port, pid, log file

  ide                                open the web UI (--dev, --no-open)
  mcp                                stdio proxies to the daemon
  lsp, dap                           to come

  mods                               to come: user content
    conflicts, merge

  live                               to come: the in-game debugger plugin
    install, uninstall, status

  survey <kind>                      corpus-wide checks and statistics (--out)
    bhav, resources, sasm, flow, packages, unpack, inventory, decompile

  stdlib dump                        to come
```

- **Project verbs stay at the top**, as in cargo: they are what a modder types most, and the IDE's commands and MCP write tools use the same names (extract, clone, build, deploy).
- **Groups are nouns, their commands verbs**: `resource`, `package`, `index`, `daemon`, `mods`, `live`, `survey`. Nesting stops at two levels.
- **The stdio proxies stay at the top level** (`mcp`, `lsp`, `dap`). Editors and agents store these command lines in their own configuration, so they never move.
- **`survey` is for toolchain developers.** It holds every corpus pass, `inventory` included. `browse` is hidden from help and retired once the IDE's object view replaces it.
- **Help lists commands in declaration order**, and that order is the grouping, since clap puts all subcommands under one heading.

## Conventions

- **One way to name a resource**: a key, `TYPE/GROUP/INSTANCE[/RESOURCE]` in hex (`STR#/7F03B3AF/0x81`, `BHAV/7FD46CD0/105`). A key reads from the effective view (game, user content, and the project when there is one); `--package <file>` reads that file instead. `resource read --package` covers string tables, so there is no separate `str` command.
- **Names match MCP tools and HTTP routes.** `plumb resource <tool>` exists for every read tool and prints the same text from the same renderer (`plumb_server::text`). Short forms are aliases (`refs`). A test walks the MCP tool list and checks that each tool has its subcommand.
- **Global options are declared once** (`--config`, `--db`, and `-C <project>` when projects arrive) with `global = true`, not per command.
- **No repository paths as defaults** in commands a modder runs. Survey output defaults to `docs/local/survey` next to the config file, so it works from any working directory.
- **Machine-readable output** comes as `--json` on query commands, writing the `plumb-api` types the web UI reads, when scripts need it.

## Code layout

```
crates/plumb-cli/src/
  main.rs             Cli, the top-level Command enum, dispatch
  context.rs          Context: global options, Config and index Setup loaded on first use
  commands/
    project.rs        unpack, build, set
    workshop.rs       extract, clone
    resource.rs       resource *
    package.rs        package *, the .sasm commands
    index.rs          index *
    daemon.rs         daemon *, ide, mcp, start_daemon
    survey/           survey * and inventory
    browse.rs
```

- Each module owns its clap types (`#[derive(Args)]` or `#[derive(Subcommand)]`) and a `run(self, cx: &Context)`. `main.rs` holds one variant per top-level command, such as `Resource(resource::Command)`, so a new subcommand touches only its own module and parallel work on different groups doesn't conflict.
- `Context` loads `Config` and the index `Setup` once, on first use, so commands that work on files alone (`package *`, `set`) never need a config file.
- `start_daemon` spawns `plumb daemon run`. `serve` and `stop` stay as hidden top-level aliases: an MCP proxy still running from an older build restarts the daemon with `serve`, and `tools/install-plumb.ps1` runs `stop`.

## Rollout

1. Move commands into `commands/` with `Context` and a global `--db`, keeping every command's name and behaviour.
2. Regroup into `resource`, `package`, `index` and `daemon`; fold `inventory` into `survey`; hide `browse`; rename `refs` to `references` with the alias; add the MCP parity test; update the command names in `docs/` and `web/vite.config.ts` in the same change.
3. Replace `str` with `resource read --package`; add `index status` and `daemon status`.
4. Add the later groups (`mods`, `live`, `stdlib`, `lsp`, `dap`) and project verbs as their features land.
