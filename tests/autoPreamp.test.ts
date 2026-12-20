import assert from "node:assert/strict";
import { test } from "node:test";

import {
  autoPreampGain,
  withAutoPreamp,
} from "../src/features/eq/lib/graphMath.ts";
import type { DeviceCapabilities, Filter, PEQData } from "../src/types.ts";

type Caps = Pick<
  DeviceCapabilities,
  "global_gain_range" | "integer_preamp" | "dsp_sample_rate" | "response_model"
>;

const CAPS: Caps = {
  global_gain_range: [-16, 6],
  integer_preamp: false,
  dsp_sample_rate: 96000,
  response_model: "CanonicalQ",
};

function peak(gain: number, overrides: Partial<Filter> = {}): Filter {
  return {
    index: 0,
    enabled: true,
    filter_type: "Peak",
    freq: 1000,
    gain,
    q: 1,
    ...overrides,
  };
}

function peq(filters: Filter[], global_gain = 0): PEQData {
  return { filters, global_gain };
}

function assertGain(actual: number, expected: number) {
  assert.ok(
    Math.abs(actual - expected) <= 0.1,
    `expected auto preamp near ${expected}, got ${actual}`,
  );
}

test("flat and cuts-only EQs keep a 0 dB preamp", () => {
  assert.equal(autoPreampGain(peq([]), CAPS), 0);
  assert.equal(autoPreampGain(peq([peak(0)]), CAPS), 0);
  assert.equal(autoPreampGain(peq([peak(-6)]), CAPS), 0);
});

test("a single boost is offset by its own gain", () => {
  assertGain(autoPreampGain(peq([peak(6)]), CAPS), -6);
});

test("overlapping boosts stack in the measured peak", () => {
  assertGain(
    autoPreampGain(peq([peak(4), peak(4, { index: 1 })]), CAPS),
    -8,
  );
});

test("a shelf boost peaks where its response overshoots the plateau", () => {
  // A +5 dB low shelf at Q=1 crests near +5.4 dB in its transition band;
  // measuring the response catches that, summing band gains would not.
  assertGain(
    autoPreampGain(
      peq([peak(5, { filter_type: "LowShelf", freq: 100 })]),
      CAPS,
    ),
    -5.4,
  );
});

test("disabled filters do not raise the peak", () => {
  assert.equal(
    autoPreampGain(peq([peak(8, { enabled: false })]), CAPS),
    0,
  );
});

test("the device range clamps the computed preamp", () => {
  assert.equal(
    autoPreampGain(peq([peak(10)]), {
      ...CAPS,
      global_gain_range: [-4, 6],
    }),
    -4,
  );
});

test("integer preamps snap to the next whole dB of attenuation", () => {
  assert.equal(
    autoPreampGain(peq([peak(6.2)]), { ...CAPS, integer_preamp: true }),
    -7,
  );
});

test("withAutoPreamp replaces only the global gain", () => {
  const source = peq([peak(6)], 3);
  const next = withAutoPreamp(source, CAPS);
  assertGain(next.global_gain, -6);
  assert.equal(next.filters, source.filters);
});
