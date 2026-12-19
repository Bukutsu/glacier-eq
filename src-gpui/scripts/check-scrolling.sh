#!/bin/sh
# Scroll-region guard for the GPUI app.
#
# Rule: every scrolling area must go through design::v_scroll(...), which
# provides a visible scrollbar, stable keyed scroll state, and requires a
# bounded height (flex_1 + min_h(0), h_full in a bounded parent, fixed h, or
# max_h). An auto-height container silently clips overflowing content
# instead of scrolling — that is how the Tuning panel lost its Generate
# button at short window heights.
#
# This script enforces the rule two ways:
#   1. Static: raw GPUI overflow-scroll calls are banned anywhere in src/.
#   2. Headless: cargo test runs src/headless_tests.rs in GPUI's test
#      platform (no display, no real window) and asserts the Tuning panel
#      scrolls at short heights in compact and non-compact layouts, the
#      graph legend stays above the plot, and the draft popover anchors
#      under its chip.
set -eu

ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)

fail=0

# 1. Static guard: no raw overflow scrolling outside the helper. The helper
# itself uses overflow_y_scrollbar(), which this pattern does not match.
if grep -RInE '\.(overflow_y_scroll|overflow_x_scroll|overflow_scroll)\(' "$ROOT/src"; then
    echo "check-scrolling: raw GPUI overflow scrolling found (see above)." >&2
    echo "check-scrolling: use design::v_scroll(...) with a bounded height instead." >&2
    fail=1
fi

# 2. Headless UI regression (display-free; no window is opened).
if ! cargo test --manifest-path "$ROOT/Cargo.toml" --locked headless_scroll_and_overlay_layout; then
    echo "check-scrolling: headless scroll/overlay test failed" >&2
    fail=1
fi

exit "$fail"
