import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Input";
import { Icon } from "@/components/ui/Icon";
import { ColorPickerDialog } from "./ColorPickerDialog";
import {
  customThemeColors,
  customThemeStyle,
  normalizeThemeHex,
  QUICK_THEME_PALETTES,
  recentThemeColors,
} from "@/features/settings/lib/customTheme";
import type { AppSettings, ThemeColors } from "@/types";

type CustomTheme = NonNullable<AppSettings["custom_theme"]>;
type ColorRole = keyof ThemeColors;

function ColorField({
  title,
  role,
  description,
  color,
  recent,
  onChange,
}: {
  title: string;
  role: ColorRole;
  description: string;
  color: string;
  recent: string[];
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation("settings");
  const id = useId();
  const [draft, setDraft] = useState<{ color: string; text: string; invalid?: boolean }>();
  const [pickerColor, setPickerColor] = useState<string>();
  const activeDraft = draft?.color === color ? draft : undefined;

  function commit() {
    if (!activeDraft) return;
    const hex = normalizeThemeHex(activeDraft.text);
    if (!hex) {
      setDraft({ ...activeDraft, invalid: true });
      return;
    }
    setDraft(undefined);
    onChange(hex);
  }

  return (
    <div className="stack-pref-row custom-theme-row">
      <div className="stack-pref-info">
        <label className="stack-pref-title" htmlFor={id}>{title}</label>
        <span className="stack-pref-desc" id={`${id}-description`}>{description}</span>
      </div>
      <div className="custom-theme-fields">
        <div className="custom-theme-color">
          <button
            type="button"
            className="custom-theme-picker"
            style={{ backgroundColor: color }}
            aria-label={t("customTheme.chooseColor", { role: title })}
            aria-haspopup="dialog"
            onClick={() => setPickerColor(color)}
          />
          <Input
            id={id}
            value={activeDraft?.text ?? color.toUpperCase()}
            onChange={(event) => setDraft({ color, text: event.currentTarget.value })}
            onBlur={commit}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                event.currentTarget.blur();
              } else if (event.key === "Escape" && activeDraft) {
                event.stopPropagation();
                setDraft(undefined);
              }
            }}
            maxLength={7}
            autoComplete="off"
            autoCapitalize="characters"
            spellCheck={false}
            enterKeyHint="done"
            aria-invalid={activeDraft?.invalid || undefined}
            aria-describedby={activeDraft?.invalid ? `${id}-error` : `${id}-description`}
          />
        </div>
        {activeDraft?.invalid && (
          <span id={`${id}-error`} className="custom-theme-error" role="alert">
            {t("customTheme.invalidHex")}
          </span>
        )}
      </div>
      {pickerColor && (
        <ColorPickerDialog
          role={role}
          title={title}
          color={pickerColor}
          recent={recent}
          onClose={() => setPickerColor(undefined)}
          onApply={(hex) => {
            setDraft(undefined);
            onChange(hex);
            setPickerColor(undefined);
          }}
        />
      )}
    </div>
  );
}

export function CustomThemeSettings({
  value,
  onChange,
}: {
  value: AppSettings["custom_theme"];
  onChange: (colors: CustomTheme) => void;
}) {
  const { t } = useTranslation("settings");
  const colors = customThemeColors(value);
  const recent = recentThemeColors(value?.recent);
  const palettes = [
    { title: t("customTheme.palettes.mauve"), colors: QUICK_THEME_PALETTES.mauve },
    { title: t("customTheme.palettes.violet"), colors: QUICK_THEME_PALETTES.violet },
    { title: t("customTheme.palettes.midnight"), colors: QUICK_THEME_PALETTES.midnight },
    { title: t("customTheme.palettes.plum"), colors: QUICK_THEME_PALETTES.plum },
  ];
  const roles = {
    accent: { title: t("customTheme.accent"), desc: t("customTheme.accentDescription") },
    background: { title: t("customTheme.background"), desc: t("customTheme.backgroundDescription") },
    foreground: { title: t("customTheme.foreground"), desc: t("customTheme.foregroundDescription") },
  };

  function selectColor(role: ColorRole, color: string) {
    if (color === colors[role]) return;
    onChange({
      ...value,
      ...colors,
      [role]: color,
      recent: recentThemeColors([color, ...recent]),
    });
  }

  return (
    <div className="custom-theme-editor">
      <div className="custom-theme-preview-actions">
        <Button variant="ghost" onClick={() => onChange({ ...value, ...customThemeColors(value?.base) })}>
          <Icon name="refresh" />
          {t("customTheme.reset")}
        </Button>
      </div>
      <div className="custom-theme-preview">
        <div>
          <strong>{t("customTheme.previewTitle")}</strong>
          <p>{t("customTheme.previewDescription")}</p>
        </div>
        <span aria-hidden="true">{t("customTheme.previewAction")}</span>
      </div>
      <fieldset className="custom-theme-palettes">
        <legend className="stack-pref-title">{t("customTheme.quickPalettes")}</legend>
        <div className="custom-theme-palette-grid">
          {palettes.map(({ title, colors: palette }) => {
            const selected = palette.accent === colors.accent &&
              palette.background === colors.background &&
              palette.foreground === colors.foreground;
            return (
              <button
                key={palette.background}
                type="button"
                aria-pressed={selected}
                onClick={() => onChange({ ...value, ...palette })}
              >
                <span className="custom-theme-palette-swatch" aria-hidden="true" style={{
                  backgroundColor: palette.background,
                  color: palette.foreground,
                }}>
                  <span style={{ backgroundColor: palette.accent }} />
                </span>
                {title}
              </button>
            );
          })}
        </div>
      </fieldset>
      {(Object.keys(roles) as ColorRole[]).map((role) => (
        <ColorField
          key={role}
          role={role}
          title={roles[role].title}
          description={roles[role].desc}
          color={colors[role]}
          recent={recent}
          onChange={(color) => selectColor(role, color)}
        />
      ))}
      <div role="status" className="custom-theme-contrast">
        {customThemeStyle(value).textAdjusted ? t("customTheme.lowContrast") : null}
      </div>
    </div>
  );
}
