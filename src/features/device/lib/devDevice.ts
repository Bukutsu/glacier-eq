import { i18n } from "@/lib/i18n";
// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

import type {
  DeviceCapabilities,
  DeviceInfo,
  PEQData,
  SupportedDeviceInfo,
} from "@/types";
import { MELODY_PRESET_VALUES } from "./melodyPresets";
import { getMelodySlot, getUserEqSlot } from "./melodySlot";
import {
  DEFAULT_FREQS_10_BAND,
  normalizePeqForDevice,
} from "@/features/eq/lib/peq";

const DEV_DUMMY_DEVICE_PATH = "glacier-dev://dummy-dac";

export const DEV_DUMMY_DEVICE: DeviceInfo = {
  vendor_id: 0x3302,
  product_id: 0x43e6,
  path: DEV_DUMMY_DEVICE_PATH,
  manufacturer: "Glacier",
  product_string: "Dev Dummy DAC",
  profile_name: "Glacier Dummy DAC",
  hardware_eq: true,
  controls: "walkplay",
  spec: null,
  user_eq_slots: [],
  num_bands: 10,
  global_gain_range: [-16, 16],
  band_gain_range: [-16, 16],
  freq_range: [20, 20000],
  q_range: [0.1, 10],
  supported_filter_types: [
    "Peak",
    "HighShelf",
    "LowShelf",
    "HighPass",
    "LowPass",
  ],
  supports_per_band_enable: false,
  supports_ram_apply: false,
  dsp_sample_rate: 96000,
  response_model: "CanonicalQ",
  integer_preamp: true,
};

export function isDevDummyPath(path: string): boolean {
  return (
    path === DEV_DUMMY_DEVICE_PATH ||
    path.startsWith(DEV_DUMMY_DEVICE_PATH + "/")
  );
}

export function isDevDummyDevice(path: string): boolean {
  return import.meta.env.DEV && isDevDummyPath(path);
}

function buildDevDummyPeq(
  capabilities: DeviceCapabilities = DEV_DUMMY_DEVICE,
): PEQData {
  const gains = [2.5, 1.5, -1.5, -3.5, -2, 0.5, 3, 2, -1, -4];
  const qValues = [0.7, 0.9, 1.1, 1.4, 1, 1.2, 1.5, 1.1, 0.9, 0.7];
  return {
    global_gain: -4,
    filters: Array.from({ length: capabilities.num_bands }, (_, index) => ({
      index,
      enabled: index < 8,
      filter_type:
        index === 0
          ? "LowShelf"
          : index === capabilities.num_bands - 1
            ? "HighShelf"
            : "Peak",
      freq:
        capabilities.num_bands === 10
          ? DEFAULT_FREQS_10_BAND[index]
          : Math.round(
              31 *
                (16000 / 31) **
                  (index / Math.max(1, capabilities.num_bands - 1)),
            ),
      gain: gains[index % gains.length],
      q: qValues[index % qValues.length],
    })),
  };
}

// Preview state is deliberately synthetic, not a HID transport emulator.
// Use the app's registry for model capabilities; never advertise extra hardware
// controls just because this is a dummy device.
type UtilityState = {
  supported: boolean;
  filter_mode: string;
  amp_mode_class_ab: boolean;
  high_gain_mode: boolean;
  mic_volume_db: number;
  channel_balance: number;
};
type DawnState = {
  filter: number;
  high_gain: boolean;
  led: number;
  volume_step: number;
  volume_raw: number;
};
type Ja11State = { microphone: number; uac: number; volume: number };
// Register ranges mirror glacier-core/src/device/families/cayin/controls.rs.
const CAYIN_RANGES = {
  eq_mode: [0, 9],
  volume: [0, 100],
  work_mode: [0, 1],
  output_mode: [0, 1],
  gain: [0, 1],
  balance: [-10, 10],
  filter: [0, 7],
  brightness: [1, 9],
  auto_off: [0, 6],
  theme: [0, 2],
  uac: [0, 1],
} as const;
type CayinState = Record<keyof typeof CAYIN_RANGES, number>;
const CAYIN_DEFAULTS: CayinState = {
  eq_mode: 9,
  volume: 50,
  work_mode: 0,
  output_mode: 0,
  gain: 0,
  balance: 0,
  filter: 0,
  brightness: 5,
  auto_off: 2,
  theme: 0,
  uac: 1,
};
type Preview = {
  ja11: Ja11State;
  cayin: CayinState;
  melody: {
    preset: number;
    names: Record<number, string>;
    banks: Record<number, PEQData>;
  };
  device: DeviceInfo;
  peq: PEQData;
  savedPeq: PEQData;
  utility: UtilityState;
  dawn: DawnState;
};

// Original-Dawn volume codes credited in families/dawn_pro/mod.rs, from Abdul Mateen:
// https://github.com/RetR0-hex/moondrop-dawn-pro-gui/blob/69f95f669377646da1e9ba931bec9a5dc9b5d40c/moondrop/protocol.py
const DAWN_VOLUME_CODES = [
  255, 200, 180, 170, 160, 150, 140, 130, 122, 116, 110, 106, 102, 98, 94, 90,
  88, 86, 84, 82, 80, 78, 76, 74, 72, 70, 68, 66, 64, 62, 60, 58, 56, 54, 52,
  50, 48, 46, 44, 42, 40, 38, 36, 34, 32, 30, 28, 26, 24, 22, 20, 18, 16, 14,
  12, 10, 8, 6, 4, 2, 0,
];

function newPreview(device: DeviceInfo): Preview {
  const peq = normalizePeqForDevice(buildDevDummyPeq(device), device);
  return {
    device,
    peq,
    savedPeq: structuredClone(peq),
    utility: {
      supported: device.controls === "walkplay",
      filter_mode: "FAST-LL",
      amp_mode_class_ab: false,
      high_gain_mode: false,
      mic_volume_db: 0,
      channel_balance: 0,
    },
    // Synthetic preview defaults, not values read from hardware.
    ja11: { microphone: 1, uac: 1, volume: 30 },
    cayin: { ...CAYIN_DEFAULTS },
    melody: {
      preset: device.user_eq_slots[0] ?? 160,
      names: { 160: "USER1", 161: "USER2", 162: "USER3" },
      banks: Object.fromEntries(
        device.user_eq_slots.map((slot) => [slot, structuredClone(peq)]),
      ),
    },
    dawn: {
      filter: 2,
      high_gain: false,
      led: 0,
      volume_step: 45,
      volume_raw: 30,
    },
  };
}

const previews = new Map<string, Preview>();

export function buildDevPreviewDevice(
  profile: SupportedDeviceInfo,
): DeviceInfo {
  if (!import.meta.env.DEV)
    throw new Error(i18n.t("device:devDevice.developmentOnly"));
  const path =
    DEV_DUMMY_DEVICE_PATH +
    "/" +
    encodeURIComponent(profile.name) +
    "/" +
    profile.vendor_id.toString(16) +
    ":" +
    (profile.product_id?.toString(16) ?? "*");
  const existing = previews.get(path);
  if (existing) return existing.device;
  const {
    name,
    protocol: _protocol,
    product_id,
    status: _status,
    family: _family,
    ...capabilities
  } = profile;
  const device: DeviceInfo = {
    ...capabilities,
    product_id: product_id ?? 0,
    path,
    manufacturer: "Glacier preview",
    product_string: name,
    profile_name: name,
  };
  previews.set(path, newPreview(device));
  return device;
}

function previewFor(path: string): Preview {
  if (!isDevDummyDevice(path))
    throw new Error(i18n.t("device:devDevice.invalidPreview"));
  if (path === DEV_DUMMY_DEVICE_PATH && !previews.has(path)) {
    previews.set(path, newPreview(DEV_DUMMY_DEVICE));
  }
  const preview = previews.get(path);
  if (!preview) throw new Error(i18n.t("device:devDevice.unknownDacPreview"));
  return preview;
}

export function reconnectDevDummyDevice(path: string): void {
  const preview = previewFor(path);
  preview.peq = structuredClone(preview.savedPeq);
  // JA11 control writes last only for this simulated connection.
  preview.ja11 = newPreview(preview.device).ja11;
  if (preview.device.user_eq_slots.length) {
    const slot = preview.device.user_eq_slots[0];
    preview.melody.preset = slot;
    preview.peq = structuredClone(preview.melody.banks[slot]);
  }
}

function eqPreviewFor(path: string): Preview {
  const preview = previewFor(path);
  if (!preview.device.hardware_eq)
    throw new Error(
      i18n.t("device:devDevice.noHardwareEq", {
        profile_name: preview.device.profile_name,
      }),
    );
  return preview;
}

export function readDevDummyPeq(path: string): PEQData {
  return structuredClone(eqPreviewFor(path).peq);
}

export function writeDevDummyPeq(
  path: string,
  peq: PEQData,
  save = true,
  destinationSlot?: number,
): PEQData {
  const preview = eqPreviewFor(path);
  if (preview.device.user_eq_slots.length && save) {
    const slot =
      destinationSlot ?? getUserEqSlot(path) ?? preview.device.user_eq_slots[0];
    if (!preview.device.user_eq_slots.includes(slot))
      throw new Error("Invalid user EQ bank for this preview");
    preview.melody.preset = slot;
  }
  const incoming = structuredClone(peq);
  incoming.filters = incoming.filters.slice(0, preview.device.num_bands);
  preview.peq = normalizePeqForDevice(incoming, preview.device);
  if (save) {
    preview.savedPeq = structuredClone(preview.peq);
    if (preview.device.user_eq_slots.length)
      preview.melody.banks[preview.melody.preset] = structuredClone(
        preview.peq,
      );
  }
  return readDevDummyPeq(path);
}

function integer(value: unknown, min: number, max: number): number {
  if (
    typeof value !== "number" ||
    !Number.isInteger(value) ||
    value < min ||
    value > max
  ) {
    throw new Error(
      i18n.t("device:devDevice.integerRequired", {
        min: min,
        max: max,
      }),
    );
  }
  return value;
}
function boolean(value: unknown): boolean {
  if (typeof value !== "boolean")
    throw new Error(i18n.t("device:devDevice.booleanRequired"));
  return value;
}

// Called only by invokeForDevice's explicit virtual-path branch. Unknown
// commands fail here rather than falling through to a real device backend.
export function invokeDevDummy<T>(
  path: string,
  command: string,
  args: Record<string, unknown> = {},
): T {
  const preview = previewFor(path);
  const requireWalkplay = () => {
    if (!preview.utility.supported)
      throw new Error(i18n.t("device:devDevice.walkplayControlsRequired"));
  };
  switch (command) {
    case "ja11_control": {
      if (preview.device.controls !== "ja11")
        throw new Error(i18n.t("device:devDevice.ja11Required"));
      const control = args.control;
      if (
        control !== "microphone" &&
        control !== "uac" &&
        control !== "volume"
      ) {
        throw new Error(i18n.t("device:devDevice.unknownJa11Control"));
      }
      if (args.value !== undefined)
        preview.ja11[control] = integer(
          args.value,
          0,
          control === "volume" ? 60 : 1,
        );
      return preview.ja11[control] as T;
    }
    case "cayin_control": {
      if (preview.device.controls !== "cayin")
        throw new Error("These controls require a Cayin RU3 preview");
      const control = args.control as keyof typeof CAYIN_RANGES;
      const range = CAYIN_RANGES[control];
      if (!range) throw new Error("Unknown Cayin control");
      if (args.value === undefined) {
        // The real DAC cannot report its amp mode.
        if (control === "work_mode")
          throw new Error("Cayin RU3 work_mode cannot be read back");
        return preview.cayin[control] as T;
      }
      const value = integer(args.value, range[0], range[1]);
      if (control === "theme" && value === 1)
        throw new Error("Cayin RU3 theme must be 0 or 2");
      preview.cayin[control] = value;
      // Like the real DAC, amp mode and UAC writes cannot be confirmed.
      return (control === "work_mode" || control === "uac" ? null : value) as T;
    }
    case "cayin_reset": {
      if (preview.device.controls !== "cayin")
        throw new Error("These resets require a Cayin RU3 preview");
      if (boolean(args.factory)) {
        invokeDevDummy(path, "execute_factory_reset");
      } else {
        invokeDevDummy(path, "reset_device_controls");
      }
      break;
    }
    case "melody_control": {
      if (preview.device.controls !== "melody")
        throw new Error(i18n.t("device:devDevice.melodyRequired"));
      if (args.value !== undefined) {
        const preset = integer(args.value, 0, 240);
        if (!MELODY_PRESET_VALUES.includes(preset))
          throw new Error(i18n.t("device:devDevice.melodyRequired"));
        preview.melody.banks[preview.melody.preset] = structuredClone(
          preview.peq,
        );
        preview.melody.preset = preset;
        preview.peq = structuredClone(
          preview.melody.banks[preset] ?? buildDevDummyPeq(preview.device),
        );
      }
      return preview.melody.preset as T;
    }
    case "set_user_eq_bank": {
      const slot = integer(args.slot, 0, 255);
      if (
        preview.device.controls === "melody" ||
        !preview.device.user_eq_slots.includes(slot)
      )
        throw new Error("Invalid user EQ bank for this preview");
      preview.melody.preset = slot;
      preview.peq = structuredClone(preview.melody.banks[slot]);
      return slot as T;
    }
    case "melody_name": {
      if (preview.device.controls !== "melody")
        throw new Error(i18n.t("device:devDevice.melodyRequired"));
      const slot = integer(args.slot, 160, 162);
      if (args.name !== undefined) {
        if (
          typeof args.name !== "string" ||
          !/^[a-z0-9]{1,8}$/i.test(args.name)
        )
          throw new Error("Melody names need 1–8 ASCII letters or digits");
        preview.melody.names[slot] = args.name.toUpperCase();
      }
      return preview.melody.names[slot] as T;
    }
    case "get_dac_utility_state":
      return structuredClone(preview.utility) as T;
    case "get_dawn_pro_state":
    case "set_dawn_pro_control": {
      if (preview.device.controls !== "dawn_pro")
        throw new Error(i18n.t("device:devDevice.dawnRequired"));
      if (command === "set_dawn_pro_control") {
        switch (args.control) {
          case "filter":
            preview.dawn.filter = integer(args.value, 0, 4);
            break;
          case "gain":
            preview.dawn.high_gain = integer(args.value, 0, 1) === 1;
            break;
          case "led":
            preview.dawn.led = integer(args.value, 0, 2);
            break;
          case "volume": {
            const step = integer(args.value, 0, 60);
            preview.dawn.volume_step = step;
            preview.dawn.volume_raw = DAWN_VOLUME_CODES[step];
            break;
          }
          default:
            throw new Error(i18n.t("device:devDevice.unknownDawnProControl"));
        }
      }
      return structuredClone(preview.dawn) as T;
    }
    case "set_dac_filter_mode": {
      requireWalkplay();
      if (
        !["FAST-LL", "FAST-PC", "Slow-LL", "Slow-PC", "NON-OS"].includes(
          String(args.mode),
        )
      ) {
        throw new Error(i18n.t("device:devDevice.unknownReconstructionFilter"));
      }
      preview.utility.filter_mode = String(args.mode);
      return structuredClone(preview.utility) as T;
    }
    case "set_dac_work_mode":
      requireWalkplay();
      preview.utility.amp_mode_class_ab = boolean(args.isClassAb);
      return structuredClone(preview.utility) as T;
    case "set_dac_output_gain":
      requireWalkplay();
      preview.utility.high_gain_mode = boolean(args.isHighGain);
      return structuredClone(preview.utility) as T;
    case "set_mic_volume":
      requireWalkplay();
      preview.utility.mic_volume_db = integer(args.volumeDb, -15, 15);
      return structuredClone(preview.utility) as T;
    case "set_dac_balance":
      requireWalkplay();
      preview.utility.channel_balance = integer(args.balance, -15, 15);
      return structuredClone(preview.utility) as T;
    case "reset_device_eq": {
      if (preview.device.controls === "melody") {
        const slot =
          args.melody_slot === undefined
            ? getMelodySlot(path)
            : integer(args.melody_slot, 160, 162);
        invokeDevDummy(path, "melody_control", { value: slot });
      }
      if (args.fiio_slot !== undefined) {
        const slot = integer(args.fiio_slot, 0, 255);
        if (!preview.device.user_eq_slots.includes(slot))
          throw new Error("Invalid user EQ bank for this preview");
        preview.melody.preset = slot;
        preview.peq = structuredClone(preview.melody.banks[slot]);
      }
      const flat = readDevDummyPeq(path);
      flat.global_gain = 0;
      flat.filters.forEach((filter) => {
        filter.gain = 0;
      });
      writeDevDummyPeq(path, flat);
      break;
    }
    case "reset_device_controls": {
      if (preview.device.controls === "cayin") {
        // Volume, screen, theme and UAC are untouched by the DAC's restore.
        Object.assign(preview.cayin, {
          filter: 0,
          work_mode: 0,
          gain: 0,
          balance: 0,
        });
      } else {
        const defaults = newPreview(preview.device);
        preview.utility = defaults.utility;
        preview.dawn = defaults.dawn;
        preview.ja11 = defaults.ja11;
        preview.melody = defaults.melody;
      }
      break;
    }
    case "execute_factory_reset": {
      invokeDevDummy(path, "reset_device_eq");
      invokeDevDummy(path, "reset_device_controls");
      break;
    }
    default:
      throw new Error(
        i18n.t("device:devDevice.unsupportedCommand", {
          command: command,
        }),
      );
  }
  return undefined as T;
}
