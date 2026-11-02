#!/bin/sh
# Runs one of the scripts in scripts/ against the analysed program.
# Usage: GHIDRA_HOME=... run.sh [--write] <project dir> <script> [script args...]
# Without --write the run is read-only and the script's changes are discarded; Rename.java
# needs --write. The log goes to <project dir>/run.log.
# Arguments pass through cmd.exe, so avoid characters it interprets, such as | and &.
set -e
mode=-readOnly
if [ "$1" = --write ]; then
	mode=
	shift
fi
here=$(cd "$(dirname "$0")" && pwd -W 2>/dev/null || pwd)
project=$1
shift
cmd //c "$here/headless.cmd" "$project" ts2 -process Sims2EP9.exe -noanalysis $mode \
	-scriptPath "$here/scripts" -postScript "$@" > "$project/run.log" 2>&1 || true
grep -E "SCRIPT ERROR|error:" "$project/run.log" | head -5 || true
