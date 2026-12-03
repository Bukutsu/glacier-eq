import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

// The dev simulator is how UI for hardware nobody here owns gets reviewed.
// A new control set or device command that it does not know fails this test.
const read = (path: string) =>
  readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const simulator = read("src/features/device/lib/devDevice.ts");

const controls = [
  ...read("glacier-core/src/device/profile.rs")
    .match(/pub enum Controls \{([^}]*)\}/)![1]
    .matchAll(/^\s*([A-Z][A-Za-z0-9]*),/gm),
].map(([, name]) => name.replace(/(?!^)([A-Z])/g, "_$1").toLowerCase());

// Commands the simulator does not answer on purpose: the editor handles EQ
// reads and writes itself, and the Dawn Pro and Walkplay-only ones are
// covered by their own cases.
const handledElsewhere = new Set([
  "get_eq_state",
  "set_eq_state",
  "apply_eq_state",
  "live_apply_eq_state",
  "get_firmware_version",
]);
const commands = [
  ...read("glacier-core/src/device/session/command.rs").matchAll(
    /#\[serde\(rename = "([a-z_0-9]+)"\)\]/g,
  ),
]
  .map(([, name]) => name)
  .filter((name) => !handledElsewhere.has(name));

test("the simulator and DeviceControls type know every control set", () => {
  assert.ok(controls.length >= 5, "found the Controls enum");
  const types = read("src/types.ts");
  for (const name of controls) {
    assert.ok(simulator.includes(`"${name}"`), `devDevice.ts handles ${name}`);
    assert.ok(types.includes(`"${name}"`), `types.ts lists ${name}`);
  }
});

test("the simulator answers every device command", () => {
  assert.ok(commands.length >= 10, "found the DeviceCommand names");
  for (const name of commands)
    assert.ok(
      simulator.includes(`case "${name}"`),
      `devDevice.ts answers ${name}`,
    );
});
