import { useId, useRef, useState, type PointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Input";
import { Icon } from "@/components/ui/Icon";
import { Modal } from "@/components/ui/Modal";
import {
  formatPickerColor, hexToHsv, hsvToHex, parsePickerColor,
  type ColorFormat, type HsvColor,
} from "@/features/settings/lib/colorPicker";
import type { ThemeColors } from "@/types";

type ColorRole = keyof ThemeColors;
const SWATCHES: Record<ColorRole, readonly string[]> = {
  accent: [
    "#a8bdd4", "#9fc3c1", "#b2c2a4", "#d7c3a1", "#d6a9ba", "#c6b4d9",
    "#7797be", "#73a7a6", "#83a88e", "#c4a96b", "#c181a4", "#a88bc9",
    "#435d80", "#3e696b", "#536b50", "#866746", "#88536c", "#705884",
  ],
  background: [
    "#e7edf5", "#e1eeee", "#e7eddf", "#f0e8d9", "#f1e4e8", "#ebe4f3",
    "#8396af", "#779c9e", "#87967d", "#ab977a", "#a88292", "#9280aa",
    "#172233", "#192a29", "#202a23", "#292523", "#241a29", "#20192d",
  ],
  foreground: [
    "#e3eaf5", "#deefee", "#e6eee9", "#f0e7d8", "#eee2eb", "#eee7f6",
    "#899fbf", "#76a9a8", "#8fa581", "#b39b70", "#b58298", "#a087c0",
    "#27384f", "#23454a", "#354732", "#493a2e", "#4d3241", "#403449",
  ],
};

const FORMATS: readonly ColorFormat[] = ["HEX", "RGB", "HSL"];

export function ColorPickerDialog({
  role,
  title,
  color,
  recent,
  onClose,
  onApply,
}: {
  role: ColorRole;
  title: string;
  color: string;
  recent: string[];
  onClose: () => void;
  onApply: (color: string) => void;
}) {
  const { t } = useTranslation(["settings", "shell"]);
  const id = useId();
  const travel = useRef<HTMLSpanElement>(null);
  const [draft, setDraft] = useState(() => hexToHsv(color));
  const [format, setFormat] = useState(FORMATS[0]);
  const [inputText, setInputText] = useState<string>();
  const validInput = inputText === undefined || !!parsePickerColor(inputText, format, draft.hue);
  const preview = hsvToHex(draft);

  function changeColor(next: HsvColor) {
    setDraft(next);
    setInputText(undefined);
  }

  function pickAtPointer(event: PointerEvent<HTMLButtonElement>) {
    const bounds = travel.current?.getBoundingClientRect();
    if (!bounds?.width || !bounds.height) return;
    const unit = (position: number) => Math.max(0, Math.min(1, position));
    changeColor({
      ...draft,
      saturation: unit((event.clientX - bounds.left) / bounds.width),
      brightness: unit(1 - (event.clientY - bounds.top) / bounds.height),
    });
  }

  function renderSwatches(colors: readonly string[]) {
    return colors.map((swatch) => (
      <button
        key={swatch}
        type="button"
        title={swatch.toUpperCase()}
        aria-label={swatch.toUpperCase()}
        aria-pressed={swatch === preview}
        style={{ backgroundColor: swatch }}
        onClick={() => changeColor(hexToHsv(swatch, draft.hue))}
      >
        {swatch === preview && <Icon name="check" />}
      </button>
    ));
  }

  return (
    <Modal title={title} onClose={onClose} className="theme-color-dialog">
      <form
        className="modal-body theme-color-dialog-body"
        onSubmit={(event) => {
          event.preventDefault();
          if (validInput) onApply(preview);
        }}
      >
        <fieldset className="theme-color-options">
          <legend>{t("customTheme.quickColors")}</legend>
          <div className="theme-color-swatches">{renderSwatches(SWATCHES[role])}</div>
        </fieldset>
        <div className="theme-color-controls">
          <button
            type="button"
            role="slider"
            className="theme-color-plane"
            data-dialog-autofocus=""
            aria-label={t("customTheme.colorPlane")}
            aria-describedby={`${id}-keys`}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(draft.saturation * 100)}
            aria-valuetext={t("customTheme.colorPlaneValues", {
              saturation: Math.round(draft.saturation * 100),
              brightness: Math.round(draft.brightness * 100),
            })}
            style={{ backgroundColor: `hsl(${draft.hue} 100% 50%)` }}
            onPointerDown={(event) => {
              if (!event.isPrimary || event.button !== 0) return;
              event.currentTarget.focus({ preventScroll: true });
              event.currentTarget.setPointerCapture(event.pointerId);
              pickAtPointer(event);
            }}
            onPointerMove={(event) => {
              if (event.currentTarget.hasPointerCapture(event.pointerId)) pickAtPointer(event);
            }}
            onKeyDown={(event) => {
              const step = event.shiftKey ? 0.1 : 0.01;
              const unit = (value: number) => Math.max(0, Math.min(1, value));
              let { saturation, brightness } = draft;
              switch (event.key) {
                case "ArrowLeft": saturation -= step; break;
                case "ArrowRight": saturation += step; break;
                case "ArrowDown": brightness -= step; break;
                case "ArrowUp": brightness += step; break;
                default: return;
              }
              event.preventDefault();
              changeColor({ ...draft, saturation: unit(saturation), brightness: unit(brightness) });
            }}
          >
            <span ref={travel} className="theme-color-plane-travel" aria-hidden="true">
              <span style={{ left: `${draft.saturation * 100}%`, top: `${(1 - draft.brightness) * 100}%` }} />
            </span>
          </button>
          <span id={`${id}-keys`} className="sr-only">{t("customTheme.colorPlaneKeys")}</span>
          <input
            className="theme-color-hue"
            type="range"
            min={0}
            max={360}
            step={1}
            value={Math.round(draft.hue)}
            aria-label={t("customTheme.hue")}
            onChange={(event) => changeColor({ ...draft, hue: Number(event.currentTarget.value) })}
          />
        </div>
        <div className="theme-color-detail">
          <div className="theme-color-comparison">
            <div className="theme-color-comparison-bar" aria-hidden="true">
              <span style={{ backgroundColor: color }} />
              <span style={{ backgroundColor: preview }} />
            </div>
            <div className="theme-color-comparison-labels">
              <small>{t("customTheme.currentColor")}</small>
              <small>{t("customTheme.newColor")}</small>
            </div>
          </div>
          <div className="theme-color-value">
            <select
              aria-label={t("customTheme.colorFormat")}
              value={format}
              onChange={(event) => {
                setFormat(event.currentTarget.value as ColorFormat);
                setInputText(undefined);
              }}
            >
              {FORMATS.map((option) => <option key={option} value={option}>{option}</option>)}
            </select>
            <Input
              aria-label={t("customTheme.colorValue")}
              value={inputText ?? formatPickerColor(draft, format)}
              onChange={(event) => {
                const value = event.currentTarget.value;
                setInputText(value);
                const parsed = parsePickerColor(value, format, draft.hue);
                if (parsed) setDraft(parsed);
              }}
              maxLength={format === "HEX" ? 7 : 40}
              autoComplete="off"
              autoCapitalize="characters"
              spellCheck={false}
              enterKeyHint="done"
              aria-invalid={!validInput || undefined}
              aria-describedby={!validInput ? `${id}-invalid` : undefined}
            />
          </div>
        </div>
        {!validInput && (
          <span id={`${id}-invalid`} className="custom-theme-error">{t("customTheme.invalidColor")}</span>
        )}
        {recent.length > 0 && (
          <fieldset className="theme-color-options">
            <legend>{t("customTheme.recent")}</legend>
            <div className="theme-color-swatches theme-color-recents">{renderSwatches(recent)}</div>
          </fieldset>
        )}
        <div className="theme-color-dialog-actions">
          <Button type="button" onClick={onClose}>{t("common.cancel")}</Button>
          <Button type="submit" variant="primary" disabled={!validInput}>{t("shell:actions.confirm")}</Button>
        </div>
      </form>
    </Modal>
  );
}
