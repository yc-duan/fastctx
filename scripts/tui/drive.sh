#!/bin/bash
# Plays a TUI script against this computer's World with the script driver
# (crates/fastctx-tui/examples/drive.rs) and draws the screens it kept:
#   drive.sh <script> <out-dir> [WIDTHxHEIGHT] [zh|en] [theme] [depth]
# FASTCTX_HOME names the World, a development one; CARGO_TARGET_DIR is
# where cargo builds.
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
: "${FASTCTX_HOME:?FASTCTX_HOME names the development World to play against}"
: "${CARGO_TARGET_DIR:?CARGO_TARGET_DIR is where cargo builds}"
script=$(realpath "$1")
out=$(realpath -m "$2")
shift 2
(cd "$root" && CARGO_INCREMENTAL=0 cargo build -q --locked -p fastctx-tui --features preview --example drive) || exit 1
drive="$CARGO_TARGET_DIR/debug/examples/drive"
[ -e "$drive.exe" ] && drive="$drive.exe"
# Run by itself, not under cargo, and not as a command of a session's job.
env -u FASTCTX_JOB -u FASTCTX_JOB_TEMP -u FASTCTX_MACHINE -u FASTCTX_RESIDENT -u FASTCTX_SCRATCH -u FASTCTX_TOWN \
  "$drive" "$script" "$out" "$@"
code=$?
python "$here/render_cells.py" "$out" > /dev/null 2>&1
exit $code
