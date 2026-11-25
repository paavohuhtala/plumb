# CLI design

The `plumb` binary is one client of the shared core ([toolchain plan](toolchain-plan.md#architecture)). It serves three audiences. Modders run the project loop. Agents and scripts run queries whose output matches the MCP tools. Toolchain developers run corpus surveys. The command tree keeps the modder loop short, groups everything else by the thing it acts on, and names commands the same way the MCP tools and HTTP routes are named.

## Command tree

```
plumb [--config <file>] [--db <file>] <command>

  unpack <package> -o <dir>          package → source tree (--sima: trees as Sima where they build back)
  build [<dir>] [-o <package>]       source tree → package
  check <dir>                        a source tree's problems, building nothing
  convert <dir> [<path>…]            a tree's .sasm files → .sima where they build back
  fmt <dir> [<path>…]                a tree's .sima files formatted, comments kept (--check)
  set <file> <key> [<value>]         one value in a tree's TOML file (--remove)
  extract <query> -o <dir>           a game object as an overriding source tree
  clone <object> -o <dir> --name <n> a game object as a new object that inherits from it (--deep, --dry-run)
  fork <folder> <resource>…          inherited parts into files of a clone or override (--all, --dry-run); in a tree's root, game resources by full key, as overrides
  revert <file>…                     a forked file deleted, so the part is inherited again or the override goes (--folder, --dry-run)
  new, deploy, test                  to come, with mod.toml

  resource (res) [--json]            one resource in the effective view; --json: the plumb-api type
    read <key>                       its text form (--package <file>: from that file; --copy; --syntax, --owner for trees); a Lua script (OLUA, GLUA) as decompiled source, or with --syntax disasm as its instruction listing
    decompile <key>                  a BHAV as Sima (--package <file>, --level <n>)
    lineage <folder>                 what a clone or override inherits, forks and adds, and where its base moved
    references (refs) <key>          what it refers to and what refers to it
    overrides <key>                  its live copies, the winner first (--fields)
    history <key>                    its versions across the packs (--fields)
    search <text>                    keys, GUIDs, names and strings (--kind, --offset: one kind, paged)
    resolve <key>                    an object, tree, library or resource as a summary (--owner for trees)
    callers <key>, callees <key>     a tree's or Lua script's call tree (--depth)
    catalog                          Buy and Build mode categories with object counts
    objects [category]               a category's objects (--library, --sort, --desc, --offset, --limit)
    patterns [text]                  Build mode's floor and wall patterns with material and texture (--kind, --subsort, --hidden)
    patterns [text]                  Build mode's floor and wall patterns with material and texture (--kind, --subsort, --hidden)
    libraries                        the semi-global libraries with tree and object counts
    game-mods                        the mods in the game folder: non-Maxis game packages by mod
    annotate <address> <field> [v]   a comment on a node or a variable's name or type
    lua <query>                      the game's Lua engine API by function, namespace or class
    image <key> -o <file.png>        a texture as PNG (--mip)
    hoods                            the user's neighbourhoods and the templates (--no-templates)
    hood <hood>                      families, lots, sub-hoods, counts
    sims <hood>, sim <sim>           a neighbourhood's sims (--family, --lot); a sim sheet
    relationships (rels) <sim>       both directions, with family ties
    memories <sim>                   memories and gossip, then tokens and inventory
    lots <hood>, lot <lot>
    save-check <hood>                a neighbourhood's invariants, read-only; a copy's edits too
    save-copies, save-diff <copy>    working copies; a copy's edits as field diffs
    diff                             to come

  package (pkg)                      package files on disk, no install needed
    ls <file>                        header and entries
    disasm <file>                    BHAVs to .sasm (--group, --instance, -o)
    asm <source> --group <g> -o <f>  .sasm to a package of BHAVs (--context)
    diff <a> <b>                     to come

  index
    update                           build or update the game and user-content indexes
    status                           index files, size, last update, counts
    sql <query>                      to come: read-only SQL over the index

  daemon
    run                              the daemon in the foreground (--port)
    stop
    status                           port, pid, log file; --json for clients

  ide                                open the web UI (--dev, --no-open)
  mcp, lsp                           stdio proxies to the daemon
  dap                                to come

  mods                               installs, profiles and their mods: Plumb Launcher's commands (--json on reads)
    installs, profiles               this machine's installs; profiles with their install
    list                             the packages a profile loads, in load order, with digests and duplicates
    groups                           a profile's mods and the groups suggested among them
    launch                           start the game on a profile
    to come: place, install, uninstall, disable, enable, loading, dev, status, conflicts

  save [--json]                      working copies of neighbourhoods
    copy <hood>                      a new copy (--template <pack>)
    ls                               copies, with edit counts and freshness (--hood)
    set <address> <field> <value>    one edit (--copy, or ?copy= in the address)
    diff <copy>                      the edits as field diffs
    check <copy>                     the invariants over every package of the copy
    rebase <copy>                    onto the neighbourhood as it is now
    discard <copy>
    to come: verify, apply, backups, restore

  live                               to come: the in-game debugger plugin
    install, uninstall, status

  game                               the running game, through the debugger plugin
    run, test, state, cheat, mode, speed, screenshot, stop
    errors [--since --limit --history --process --json]
                                     the game's VM errors with each stack placed in the index (resource, node, line, name), values, temps and the nodes run before; the MCP tool game_errors

  survey <kind>                      corpus-wide checks and statistics (--out)
    bhav, resources, sasm, flow, packages, unpack, clone, inventory, decompile, saves, lua
    lua [--oracle <luac>]            also decompiles every distinct chunk; with an oracle (a Lua 5.0 luac), compiles each result with -s and compares the bytes; fails when a chunk of the newest pack's ObjectScripts.package differs or can't be decompiled

  stdlib dump                        to come
  lua stubs                          LuaLS definitions for the engine API (--state vm|ui, -o)
  lua decompile <script>             a script as Lua 5.0 source that luac -s compiles back to the same bytes (--disasm: the listing, -o); <script> is a .luac, .objLua or .globalObjLua file, a key URI, or a name in the newest pack's ObjectScripts.package; exits non-zero where the decompiler gives up
```

- **Project verbs stay at the top**, as in cargo: they are what a modder types most, and the IDE's commands and MCP write tools use the same names (extract, clone, fork, revert, build, deploy).
- **Groups are nouns, their commands verbs**: `resource`, `package`, `index`, `daemon`, `mods`, `live`, `survey`. Nesting stops at two levels.
- **The stdio proxies stay at the top level** (`mcp`, `lsp`, `dap`). Editors and agents store these command lines in their own configuration, so they never move.
- **`survey` is for toolchain developers.** It holds every corpus pass, `inventory` included. Browsing objects is the IDE's job (`plumb ide`), not a command's.
- **Help lists commands in declaration order**, and that order is the grouping, since clap puts all subcommands under one heading.
- **`serve` and `stop` are hidden aliases** of `daemon run` and `daemon stop`: an MCP proxy still running from an older build restarts the daemon with `serve`.

## Conventions

- **One way to name a resource**: a key, `TYPE/GROUP/INSTANCE[/RESOURCE]` in hex (`STR#/7F03B3AF/81`, `BHAV/7FD46CD0/105`), optionally with the `plumb:` prefix the MCP tools use. A Lua script is also `plumb:lua/<script name>`, the name the game's Lua state knows it by (`plumb resource callers plumb:lua/Shop2Tuning`); read, references, resolve, callers and callees take it, and a name is looked up among the newest pack's scripts only. A key reads from the effective view (game, user content, and the project when there is one); `--package <file>` reads that file instead, with names from the package alone. `resource read --package` covers string tables, so there is no separate `str` command. `package disasm` filters by `--group` and `--instance` because it writes many trees at once.
- **Names match MCP tools and HTTP routes.** `plumb resource <tool>` exists for every read tool and prints the same text from the same renderer (`plumb_server::text`). Short forms are aliases (`refs`). A test in `main.rs` walks `plumb_server::mcp_tool_names()` and checks that each tool has its subcommand, so a new MCP read tool needs its command in the same change. Tools that change a working copy are `plumb save` verbs instead; `plumb_server::saves::WRITE_TOOLS` maps each (`save_edit` to `set`) and the same test checks the verb exists. The tools that write source trees (`clone`, `fork`, `revert`) are the top-level commands of those names, listed in `plumb_server::cloning::WRITE_TOOLS`; they and their MCP tools and HTTP routes plan the files first (`--dry-run`, `dry_run`) and share `plumb_server::cloning`.
- **Arguments are the tool's.** Each tool's arguments are one `plumb-api` request type (`ReferencesRequest`, …): the MCP server derives its input schema from it and deserializes into it, the HTTP route extracts it from the query string, and the command derives its clap arguments from it through plumb-api's `clap` feature, which keeps clap out of plumb-api for other users. Defaults and ranges live on the fields; counts are `Bounded<MIN, DEFAULT, MAX>` and a value out of range is refused, not clamped. Tests in `resource.rs` check that the schema, MCP, HTTP and the command agree on every tool's defaults and ranges.
- **Global options are declared once** (`--config`, `--db`, and `-C <project>` when projects arrive) with `global = true`, not per command.
- **No paths relative to the working directory as defaults.** Report output (`survey`) defaults to `docs/local/<name>` next to the config file (`Config::local_dir`), so it lands in the same place from any working directory.
- **Nothing is written to the user's game folder in Documents.** Every command that writes or deletes files passes each output path through `Context::check_output` first, which resolves it (following `..` and links) and refuses it inside the config's `user_dir` or any `EA Games\The Sims 2…` folder in Documents.
- **Surveys are gates.** A survey lists the packages and resources it couldn't read in its report and exits non-zero when it skipped any or found a mismatch, after writing the report.
- **Machine-readable output** comes as `--json` on query commands, writing the `plumb-api` types the web UI reads, when scripts need it. Under `resource` it is one flag for the group (`plumb resource read <key> --json`), and each read prints the type its daemon route returns; `decompile`, `image` and `read --package` have no JSON form. `game state` prints `GameState`, `game test --json` a `GameTestReport` and `game errors --json` the `GameErrors` of `GET /api/game/errors`.
- **Save entities have their own URIs** (`plumb:sim/N001/0x0012`, [save-editing.md](save-editing.md#addresses)). The save reads take them with or without `plumb:` and their kind (`plumb resource sim N001/0x12`), and print from `plumb_server::saves::text`. They read the user's neighbourhoods in place and never write them.

## Code layout

```
crates/plumb-cli/src/
  main.rs             Cli, the top-level Command enum, dispatch
  context.rs          Context: global options, Config and index Setup loaded on first use, check_output
  paths.rs            path checks: plain names, resolving, containment
  process.rs          child processes that outlive the command: standard handles kept private
  commands/
    project.rs        unpack, build, check, convert, set
    workshop.rs       extract; the game the workshop commands load (plumb_source::workshop)
    clone.rs          clone, fork, revert: arguments and printing over plumb_server::cloning
    resource.rs       resource *
    saves.rs          the save reads under resource (hoods, sim, …), flattened into its enum
    save.rs           save * (working copies)
    package.rs        package *, the .sasm commands
    index.rs          index *
    daemon.rs         daemon *, ide, mcp, start_daemon
    survey/           survey * and inventory
    game/             game *: a module per subcommand (run, test, state, control, screenshot, stop),
                      the control channel client, the session that tears a test run down
```

- Each module owns its clap types (`#[derive(Args)]` or `#[derive(Subcommand)]`) and a `run(self, cx: &Context)`. `main.rs` holds one variant per top-level command, such as `Resource(resource::Command)`, so a new subcommand touches only its own module and parallel work on different groups doesn't conflict.
- `Context` loads `Config` and the index `Setup` once, on first use, so commands that work on files alone (`package *`, `set`) never need a config file.
- `start_daemon` spawns `plumb --config <file> daemon run [--db <file>]`.

### Adding a command

- A new subcommand of an existing group is a variant of that group's `Command` enum, in its module. Nothing else changes.
- A new group or top-level command is a module under `commands/` and one variant in `main.rs`'s `Command`, placed where it belongs in the help order above.
- Commands take paths and keys as arguments, read the config and index only through `Context`, and print text from the shared renderers where an MCP tool or HTTP route answers the same question.
