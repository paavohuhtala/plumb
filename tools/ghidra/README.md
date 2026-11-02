# Ghidra headless tooling (R3)

Scripts for analysing the game executable with Ghidra's headless analyzer. The Ghidra project, decompiler output and symbol lists stay outside the repository (by convention in the gitignored `external/ghidra/`); findings go to `docs/research/` as behaviour only.

Requires Ghidra 12 (JDK 21) with `GHIDRA_HOME` pointing at the install. `headless.cmd` runs the analyzer with 16 GB of heap (override with `GHIDRA_MAXMEM`).

## Import and analyse

```bat
set GHIDRA_HOME=<ghidra install>
tools\ghidra\headless.cmd <repo>\external\ghidra ts2 -import "<game>\Fun with Pets\SP9\TSBin\Sims2EP9.exe" ^
  -scriptPath <repo>\tools\ghidra\scripts -preScript RemoveBlocks.java Stext Sitext Srdata Sdata Sidata .securom
```

Removing the SecuROM sections first keeps analysis to about 15 minutes; with them, Ghidra spends hours decompiling their data as code. Paths must be absolute.

The result is an ordinary Ghidra project (`ts2.gpr`) that also opens in the Ghidra GUI. A project can only be open in one process at a time, so close it in the GUI before running scripts.

## Run a script

```sh
GHIDRA_HOME=<ghidra install> tools/ghidra/run.sh [--write] <repo>/external/ghidra <Script>.java <args...>
```

Runs are read-only unless `--write` is given. The log goes to `<project dir>/run.log`.

| Script | Purpose |
|---|---|
| `RemoveBlocks.java` | Pre-script: drop memory blocks by name before analysis |
| `DumpStrings.java` | Every defined string with the code and data that reference it |
| `Decompile.java` | Decompile functions (by address or name), listing callers and callees; creates a function where analysis missed one |
| `Xrefs.java` | References to addresses, with the initial dword at each |
| `FindScalars.java` | Instructions that use given constants |
| `FindSymbols.java` | Symbols matching a regex, e.g. switch case labels |
| `FuncListing.java` | Whole-function disassembly, one `address  instruction` line each, for grepping (e.g. every operand-byte read in a primitive handler) |
| `InsnGrep.java` | Instructions whose listing text matches a regex, with the following few instructions (e.g. every call through a vtable slot, or every access to a field offset). The regex passes through cmd.exe, so it cannot use alternation (the pipe character) |
| `Rename.java` | Apply `address name [comment]` lines (needs `--write`) |
| `VbaseVtables.java` | Vtables stored into virtual-base subobjects, with the entry at a given slot resolved through adjustor thunks (finds interface implementations that Binary Ninja shows no references to) |
