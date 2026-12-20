import { useTranslation } from "react-i18next";
import type { DeviceCapabilities, PEQData } from "@/types";
import { Switch } from "@/components/ui/Switch";
import type { EqEditor } from "../hooks/useEqEditor";
import { formatDb } from "../lib/peq";
import { Bands } from "./Bands";
import { Preamp } from "./Preamp";

export function EqEditorControls({
  editor,
  capabilities,
  committedPeq,
  disabled,
  mobile,
  snapToIso,
  autoPreamp,
  onAutoPreampChange,
}: {
  editor: EqEditor;
  capabilities: DeviceCapabilities;
  committedPeq: PEQData | null;
  disabled: boolean;
  mobile: boolean;
  snapToIso: boolean;
  autoPreamp: boolean;
  onAutoPreampChange: (checked: boolean) => void;
}) {
  const { t } = useTranslation("editor");
  // A DAC without a preamp declares a fixed 0 dB range; a slider would do nothing.
  const [preampMin, preampMax] = capabilities.global_gain_range;
  const bands = (
    <Bands
      peq={editor.peq}
      committedPeq={committedPeq}
      capabilities={capabilities}
      onFilterChange={editor.updateFilter}
      onStartChange={editor.handleStartChange}
      onEndChange={editor.handleEndChange}
      activeBandIndex={editor.activeBandIndex}
      onActiveBandChange={editor.setActiveBandIndex}
      snapToIso={snapToIso}
      disabled={disabled}
      isMobile={mobile}
    />
  );
  if (preampMin === preampMax) return bands;

  const slider = (
    <Preamp
      value={editor.peq.global_gain}
      resetValue={committedPeq?.global_gain}
      range={capabilities.global_gain_range}
      integerMode={capabilities.integer_preamp}
      onStartChange={editor.handlePreampStartChange}
      onEndChange={editor.handleEndChange}
      onChange={editor.handlePreampChange}
      disabled={disabled}
    />
  );
  // Auto is the default: the gain follows the filters' peak gain and the
  // slider stays hidden. Turning auto off reveals the slider at the current
  // value so the preamp can be trimmed by hand.
  const preampBlock = (
    <>
      <section
        className={
          "preamp-card leg:flex leg:items-center leg:gap-[var(--space-3)] leg:min-h-[56px] leg:p-[var(--space-2)_var(--space-4)] leg:shrink-0 leg:compact:p-[0_var(--space-4)] leg:compact:[background:var(--panel)] leg:compact:[border:1px_solid_var(--line-soft)] leg:compact:rounded-[var(--radius-surface)] leg:compact:overflow-hidden leg:compact:w-[100%]" +
          (autoPreamp
            ? " leg:[background:var(--panel)] leg:[border:1px_solid_var(--line-soft)] leg:rounded-[var(--radius-surface)]"
            : "")
        }
      >
        <strong>{t("preamp.title")}</strong>
        <span className="leg:[font-family:var(--font-mono)] leg:text-[color:var(--muted)] leg:text-[length:var(--type-small)]">
          {formatDb(editor.peq.global_gain)}
        </span>
        <span className="leg:ml-auto leg:flex leg:items-center leg:gap-[var(--space-2)]">
          <span>{t("preamp.auto")}</span>
          <Switch
            id="preamp-auto"
            label={t("preamp.autoPreamp")}
            checked={autoPreamp}
            disabled={disabled}
            onCheckedChange={onAutoPreampChange}
          />
        </span>
      </section>
      {autoPreamp ? null : slider}
    </>
  );
  return mobile ? (
    <>
      {bands}
      {preampBlock}
    </>
  ) : (
    <>
      {preampBlock}
      {bands}
    </>
  );
}
