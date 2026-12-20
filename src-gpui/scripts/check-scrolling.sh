#!/bin/sh
# Scroll-region guard for the GPUI app.
#
# Rule: every scrolling area must go through design::v_scroll(...) (visible
# scrollbar, bounded-height invariant), OR use plain overflow_y_scroll()
# paired with track_scroll + vertical_scrollbar() overlay when a definite
# parent height is required (e.g. percentage-sized graph canvases inside
# the scroll content). An auto-height container silently clips overflowing
# content instead of scrolling — that is how the Tuning panel lost its
# Generate button and the EQ graph canvas collapsed to 0px.
#
# This script enforces the rule two ways:
#   1. Static: every raw overflow-scroll call must be paired with a
#      scrollbar overlay within the same element chain.
#   2. Headless: cargo test runs src/headless_tests.rs in GPUI's test
#      platform (no display, no real window) and asserts the Tuning panel
#      scrolls at short heights in compact and non-compact layouts, graph
#      canvases paint with positive bounds, the graph legend stays above
#      the plot, the curves popover overlaps the graph, the draft popover
#      anchors under its chip, and the owner dropdown opens.
set -eu

ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)

fail=0

# 1. Static guard: raw overflow scrolling must carry a scrollbar overlay.
files=$(grep -RIlF -e 'overflow_y_scroll(' -e 'overflow_x_scroll(' -e 'overflow_scroll(' "$ROOT/src" || true)
if [ -n "$files" ]; then
    if ! awk '
        { lines[NR] = $0 }
        END {
            bad = 0
            for (i = 1; i <= NR; i++) {
                if (index(lines[i], "overflow_y_scroll(") || index(lines[i], "overflow_x_scroll(") || index(lines[i], "overflow_scroll(")) {
                    ok = 0
                    # Window covers containers whose rows are built between
                    # the scroll div and its scrollbar overlay (diagnostics log).
                    for (j = i; j <= i + 100 && j <= NR; j++) {
                        if (lines[j] ~ /vertical_scrollbar|horizontal_scrollbar/) { ok = 1 }
                    }
                    if (!ok) {
                        print FILENAME ":" i ": " lines[i]
                        bad = 1
                    }
                }
            }
            exit bad
        }' $files; then
        echo "check-scrolling: overflow scrolling without a scrollbar overlay found (see above)." >&2
        echo "check-scrolling: use design::v_scroll(...) or pair with track_scroll + vertical_scrollbar()." >&2
        fail=1
    fi
fi

# 2. Headless UI regression (display-free; no window is opened).
if ! cargo test --manifest-path "$ROOT/Cargo.toml" --locked headless_scroll_and_overlay_layout; then
    echo "check-scrolling: headless scroll/overlay test failed" >&2
    fail=1
fi

exit "$fail"
