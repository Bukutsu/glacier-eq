// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { invokeForDevice } from "@/lib/rpc";
import { confirmDialog } from "@/components/ui/ConfirmDialog";
import { Button } from "@/components/ui/Button";
import { Icon } from "@/components/ui/Icon";
import { Slider } from "@/components/ui/Slider";
import { SegmentedRow, SelectRow } from "@/components/ui/SettingsPrimitives";
import type { StatusReporter } from "@/stores/toastStore";

// Register semantics and ranges live in the Rust codec
// (glacier-core/src/device/families/cayin/controls.rs).
type Key =
  | "eq_mode"
  | "volume"
  | "work_mode"
  | "output_mode"
  | "gain"
  | "balance"
  | "filter"
  | "brightness"
  | "auto_off"
  | "theme"
  | "uac";

/** Work mode is write-only on firmware V1.0.3, so it is never read. */
const READABLE: Key[] = [
  "eq_mode",
  "volume",
  "output_mode",
  "gain",
  "balance",
  "filter",
  "brightness",
  "auto_off",
  "theme",
  "uac",
];

type Field = {
  value: number | null;
  draft: number | null;
  error: string | null;
};
const EMPTY: Field = { value: null, draft: null, error: null };

export function CayinControls({
  path,
  isBusy,
  setStatus,
  onExpectedDisconnect,
  onReadFailure,
}: {
  path: string;
  isBusy: boolean;
  setStatus: StatusReporter;
  onExpectedDisconnect?: (restart?: boolean) => void | Promise<void>;
  onReadFailure?: (path: string, error: unknown) => Promise<boolean>;
}) {
  const { t } = useTranslation("device");
  const [fields, setFields] = useState<Partial<Record<Key, Field>>>({});
  const [working, setWorking] = useState(false);
  const generation = useRef(0);
  const running = useRef(false);
  const blocked = useRef(isBusy);
  blocked.current = isBusy;
  const field = (key: Key) => fields[key] ?? EMPTY;
  const setField = (key: Key, next: Field) =>
    setFields((old) => ({ ...old, [key]: next }));

  const refresh = async (token = generation.current) => {
    if (running.current || blocked.current) return;
    running.current = true;
    setWorking(true);
    try {
      for (const key of READABLE) {
        if (token !== generation.current || blocked.current) return;
        try {
          const value = await invokeForDevice<number>(path, "cayin_control", {
            path,
            control: key,
          });
          if (token !== generation.current) return;
          setField(key, { value, draft: value, error: null });
        } catch (error) {
          if (token !== generation.current) return;
          if (await onReadFailure?.(path, error)) return;
          setField(key, { ...EMPTY, error: String(error) });
        }
      }
    } finally {
      if (token === generation.current) {
        running.current = false;
        setWorking(false);
      }
    }
  };

  useEffect(() => {
    const token = ++generation.current;
    running.current = false;
    setFields({});
    void refresh(token);
    return () => {
      ++generation.current;
    };
  }, [path]);

  // The first load is skipped while the app is busy reading the EQ after connect.
  useEffect(() => {
    if (!isBusy && !running.current && READABLE.every((key) => !fields[key]))
      void refresh();
  }, [isBusy]);

  const apply = async (key: Key, target: number) => {
    const current = field(key);
    if (blocked.current || running.current || target === current.value) return;
    const confirmation =
      key === "volume" && current.value !== null && target > current.value + 10
        ? {
            title: t("cayinControls.volumeConfirmTitle"),
            message: t("cayinControls.volumeConfirm", {
              value: current.value,
              target,
            }),
          }
        : key === "output_mode"
          ? {
              title: t("cayinControls.outputModeConfirmTitle"),
              message: t("cayinControls.outputModeConfirm"),
            }
          : key === "uac"
            ? {
                title: t("cayinControls.uacConfirmTitle"),
                message: t("cayinControls.uacConfirm"),
              }
            : null;
    const token = generation.current;
    if (confirmation) {
      const confirmed = await confirmDialog({
        ...confirmation,
        confirmLabel: t("cayinControls.apply"),
      });
      if (token !== generation.current) return;
      if (!confirmed) {
        setField(key, { ...current, draft: current.value });
        return;
      }
    }
    running.current = true;
    setWorking(true);
    setField(key, { ...current, draft: target, error: null });
    try {
      if (key === "uac") void onExpectedDisconnect?.();
      const actual = await invokeForDevice<number | null>(
        path,
        "cayin_control",
        {
          path,
          control: key,
          value: target,
        },
      );
      if (token !== generation.current) return;
      if (actual !== null) {
        setField(key, { value: actual, draft: actual, error: null });
      } else if (key === "work_mode" || key === "uac") {
        // Sent once; the DAC cannot confirm these.
        setField(key, { value: target, draft: target, error: null });
      } else {
        const message = t("cayinControls.unverified", { target });
        setField(key, { value: null, draft: target, error: message });
        setStatus(message, "error");
      }
    } catch (error) {
      if (token !== generation.current) return;
      if (await onReadFailure?.(path, error)) return;
      const message = t("cayinControls.unknownOutcome", { error });
      setField(key, { value: null, draft: target, error: message });
      setStatus(message, "error");
    } finally {
      if (token === generation.current) {
        running.current = false;
        setWorking(false);
      }
    }
  };

  const disabled = (key: Key) =>
    isBusy || working || (key !== "work_mode" && field(key).value === null);
  const desc = (key: Key, fallback?: string) =>
    field(key).error ??
    (key !== "work_mode" && field(key).value === null
      ? t("cayinControls.notLoaded")
      : fallback);
  const segmented = (
    key: Key,
    title: string,
    labels: { value: number; label: string }[],
    note?: string,
  ) => (
    <SegmentedRow
      title={title}
      desc={desc(key, note)}
      value={field(key).draft === null ? "" : String(field(key).draft)}
      disabled={disabled(key)}
      options={labels.map(({ value, label }) => ({
        value: String(value),
        label,
      }))}
      onChange={(value) => void apply(key, Number(value))}
    />
  );
  const select = (key: Key, title: string, labels: string[], note?: string) => (
    <SelectRow
      id={`cayin-${key}`}
      title={title}
      desc={desc(key, note)}
      value={field(key).draft ?? -1}
      disabled={disabled(key)}
      options={[
        { value: -1, label: t("cayinControls.notLoaded"), disabled: true },
        ...labels.map((label, value) => ({ value, label })),
      ]}
      onChange={(value) => void apply(key, value)}
    />
  );
  const slider = (
    key: Key,
    title: string,
    min: number,
    max: number,
    format: (value: number) => string,
  ) => {
    const current = field(key);
    return (
      <div className="stack-pref-row select-row">
        <div className="stack-pref-info">
          <label className="stack-pref-title" htmlFor={`cayin-${key}`}>
            {title}
          </label>
          <span className="stack-pref-desc">{desc(key)}</span>
        </div>
        <div
          className="stack-pref-control flex items-center gap-3"
          style={{ minWidth: "min(220px, 40vw)" }}
        >
          <Slider
            id={`cayin-${key}`}
            min={min}
            max={max}
            step={1}
            aria-label={title}
            value={current.draft ?? min}
            disabled={disabled(key)}
            aria-valuetext={
              current.draft === null ? undefined : format(current.draft)
            }
            onChange={(event) =>
              setField(key, { ...current, draft: Number(event.target.value) })
            }
            onEndChange={() => {
              if (current.draft !== null) void apply(key, current.draft);
            }}
            onCancelChange={() =>
              setField(key, { ...current, draft: current.value })
            }
          />
          <output
            htmlFor={`cayin-${key}`}
            className="w-14 text-right text-xs tabular-nums text-muted-foreground"
          >
            {current.draft === null
              ? t("cayinControls.notLoaded")
              : format(current.draft)}
          </output>
        </div>
      </div>
    );
  };

  const balanceLabel = (value: number) =>
    value === 0
      ? "0"
      : value < 0
        ? t("cayinControls.balanceLeft", { value: -value })
        : t("cayinControls.balanceRight", { value });

  return (
    <>
      <div className="flex items-center justify-between gap-2 px-1 text-xs text-muted-foreground">
        <span>{t("cayinControls.changesApplyImmediately")}</span>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          title={t("cayinControls.refresh")}
          aria-label={t("cayinControls.refresh")}
          aria-busy={working}
          disabled={isBusy || working}
          onClick={() => void refresh()}
        >
          <Icon name="refresh" />
        </Button>
      </div>
      <div className="stack-card">
        {select(
          "eq_mode",
          t("cayinControls.eqMode"),
          [
            t("cayinControls.eqModes.off"),
            t("cayinControls.eqModes.jazz"),
            t("cayinControls.eqModes.pop"),
            t("cayinControls.eqModes.rock"),
            t("cayinControls.eqModes.dance"),
            t("cayinControls.eqModes.rnb"),
            t("cayinControls.eqModes.classical"),
            t("cayinControls.eqModes.hiphop"),
            t("cayinControls.eqModes.geq"),
            t("cayinControls.eqModes.peq"),
          ],
          t("cayinControls.eqModeDescription"),
        )}
        {slider("volume", t("cayinControls.volume"), 0, 100, String)}
        {segmented(
          "work_mode",
          t("cayinControls.workMode"),
          [
            { value: 0, label: t("cayinControls.std") },
            { value: 1, label: t("cayinControls.hyp") },
          ],
          t("cayinControls.workModeDescription"),
        )}
        {segmented(
          "output_mode",
          t("cayinControls.outputMode"),
          [
            { value: 0, label: t("cayinControls.po") },
            { value: 1, label: t("cayinControls.lo") },
          ],
          t("cayinControls.outputModeDescription"),
        )}
        {segmented("gain", t("cayinControls.gain"), [
          { value: 0, label: t("cayinControls.gainLow") },
          { value: 1, label: t("cayinControls.gainHigh") },
        ])}
        {slider("balance", t("cayinControls.balance"), -10, 10, balanceLabel)}
        {select("filter", t("cayinControls.filter"), [
          t("cayinControls.filters.minPhase"),
          t("cayinControls.filters.linApodizingFast"),
          t("cayinControls.filters.linFast"),
          t("cayinControls.filters.linFastLowRipple"),
          t("cayinControls.filters.linSlow"),
          t("cayinControls.filters.minFast"),
          t("cayinControls.filters.minSlow"),
          t("cayinControls.filters.minLowDispersion"),
        ])}
        {slider("brightness", t("cayinControls.brightness"), 1, 9, String)}
        {select("auto_off", t("cayinControls.autoOff"), [
          ...[10, 20, 30, 40, 50, 60].map((count) =>
            t("cayinControls.seconds", { seconds: count }),
          ),
          t("cayinControls.never"),
        ])}
        {segmented("theme", t("cayinControls.theme"), [
          { value: 0, label: t("cayinControls.theme1") },
          { value: 2, label: t("cayinControls.theme2") },
        ])}
        {segmented(
          "uac",
          t("cayinControls.usbAudioMode"),
          [
            { value: 0, label: t("cayinControls.uac1") },
            { value: 1, label: t("cayinControls.uac2") },
          ],
          t("cayinControls.usbAudioModeDescription"),
        )}
      </div>
    </>
  );
}
