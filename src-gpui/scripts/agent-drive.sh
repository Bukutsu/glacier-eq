#!/bin/sh
# Drive the GPUI desktop UI without taking the user's focus or pointer.
#
# Build:  cargo build -p glacier-eq-gpui --features driver
# Usage:  src-gpui/scripts/agent-drive.sh [commands-file]
#         (commands are read from stdin when no file is given)
#
# GLACIER_AGENT_WINDOW=hidden (default here) | inactive | normal
#   hidden    request an unshown window and never activate the app
#   inactive  show the window without taking focus (driver default)
#   normal    ordinary interactive app; never use it for agent runs
#
# Commands, one per line, each replying with one JSON line:
#   windows
#   find <selector>
#   click <selector>
#   key ctrl-z
#   type hello
#   scroll 0 -200
#   wait 300
#   drag <selector> to <selector>
#   quit
#
# Selectors combine id:foo label:Save role:button within=enclosing nth=1.
# Prefer id: - labels are localized. find reports accessibility state
# (role, label, value, bounds, focus, disabled, path); click/key/type/scroll/
# drag accept the same selectors.
#
# Input is injected in-process: the system pointer and keyboard are never
# touched. Limits: screenshot is unavailable on Linux; verify through
# find output instead.
#
# Real DAC/HID checks use the headless CLI:
#   cargo run -p glacier-cli -- hardware pull --device VID:PID
# UI regression tests belong in src-gpui/src/headless_tests.rs.
set -eu

case "${1:-}" in
  -h | --help)
    sed -n '2,/^set -eu/p' "$0" | sed 's/^# \{0,1\}//' | sed '$d'
    exit 0
    ;;
esac

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
binary="$root/target/debug/glacier-eq-gpui"
if [ ! -x "$binary" ]; then
  echo "agent-drive: build the driver first:" >&2
  echo "  cargo build -p glacier-eq-gpui --features driver" >&2
  exit 1
fi

exec env \
  GLACIER_AGENT_WINDOW="${GLACIER_AGENT_WINDOW:-hidden}" \
  GPUI_KIT_DRIVER="${GPUI_KIT_DRIVER:-stdin}" \
  GPUI_KIT_DRIVER_SIZE="${GPUI_KIT_DRIVER_SIZE:-1340x800}" \
  "$binary" < "${1:-/dev/stdin}"
