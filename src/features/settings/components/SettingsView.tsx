// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

import type { StatusReporter } from "@/stores/toastStore";
import { memo } from "react";
import { useTranslation } from "react-i18next";
import { LanguageSetting } from "./LanguageSetting";
import { ConfigurationLayout } from "@/components/layout/ConfigurationLayout";
import { SETTINGS_SECTIONS } from "@/lib/tabs";
import {
  ActionRow,
  ExternalLinkRow,
  SegmentedRow,
  SelectRow,
  StackHeader,
  ToggleRow,
} from "@/components/ui/SettingsPrimitives";
import { isAndroidDevice, isLinux } from "@/lib/platform";
import { themeOptions } from "@/features/settings/lib/theme";
import { ThemePicker } from "./ThemePicker";
import { useIsMobile } from "@/hooks/useIsMobile";
import { LinuxUdevGuide } from "@/features/device/components/LinuxUdevGuide";
import type { SettingsSection } from "@/lib/tabs";
import type { AppSettings, GraphViewMode } from "@/types";

// Material You reads the Android system palette, so it is offered only there.
// Elsewhere it was listed, accepted, and then silently ignored: useThemeSync
// matched the value on any platform, failed to get a palette in the
// browser, and fell back to Tokyo Night — so the user picked a theme and got a different
// one with no explanation.


export interface SettingsViewProps {
  settings: AppSettings;
  onSettingChange: <K extends keyof AppSettings>(
    key: K,
    value: AppSettings[K],
  ) => void;
  section?: SettingsSection;
  graphViewMode?: GraphViewMode;
  onGraphViewModeChange?: (mode: GraphViewMode) => void;
  onOpenDiagnostics?: () => void;
  showGraph?: boolean;
  onShowGraphChange?: (show: boolean) => void;
  setStatus?: StatusReporter;
  /** The connected DAC can take temporary EQ writes (live apply). */
  liveApplySupported?: boolean;
}

function UdevSection({
  setStatus,
}: {
  setStatus?: StatusReporter;
}) {
  const { t } = useTranslation("settings");
  // The web build cannot escalate privileges (no polkit), so there is no
  // daemon status to query — the manual guide is the whole flow.
  if (!isLinux()) return null;
  return (
    <section className="settings-plain" aria-label={t("permissions.title")}>
      <h2 className="settings-plain-title">{t("permissions.title")}</h2>
      <LinuxUdevGuide setStatus={setStatus} />
    </section>
  );
}

export const SettingsView = memo(function SettingsView({
  settings,
  onSettingChange,
  section = "root",
  graphViewMode,
  onGraphViewModeChange,
  onOpenDiagnostics,
  showGraph,
  onShowGraphChange,
  setStatus,
  liveApplySupported,
}: SettingsViewProps) {
  const { t } = useTranslation("settings");
  const KEYBOARD_SHORTCUTS: [string, string][] = [
    ["Ctrl/⌘ Z", t("shortcuts.undo")],
    ["Ctrl/⌘ Shift Z", t("shortcuts.redo")],
    ["Ctrl/⌘ Y", t("shortcuts.redo")],
    ["Ctrl/⌘ S", t("shortcuts.saveProfile")],
    ["Ctrl/⌘ R", t("shortcuts.read")],
    ["Ctrl/⌘ Shift R", t("shortcuts.reset")],
    ["Ctrl/⌘ Enter", t("shortcuts.write")],
  ];
  const mobile = useIsMobile();
  const THEME_OPTIONS = themeOptions(isAndroidDevice());
  const activeSection = section === "root" ? "general" : section;
  const sectionTitle =
    activeSection === "general"
      ? t("sections.general")
      : activeSection === "appearance"
        ? t("sections.appearance")
        : activeSection === "diagnostics"
          ? t("sections.diagnostics")
          : t("sections.about");
  const sectionValues = {
    general: t("general.summary", {
      autoRead: settings.auto_pull_on_connect
        ? t("common.on")
        : t("common.off"),
      verification: settings.skip_push_verification
        ? t("common.off")
        : t("common.on"),
    }),
    appearance: THEME_OPTIONS.find((option) => option.value === settings.theme)
      ?.label,
  };
  const sections = SETTINGS_SECTIONS.map((item) => ({
    ...item,
    label:
      item.id === "general"
        ? t("sections.general")
        : item.id === "appearance"
          ? t("sections.appearance")
          : item.id === "diagnostics"
            ? t("sections.diagnostics")
            : item.label,
  }));

  return (
    <ConfigurationLayout
      kind="settings"
      active={activeSection}
      root={section === "root"}
      sections={sections}
      sectionValues={sectionValues}
      sectionTitle={sectionTitle}
    >
      {!mobile && (
        <StackHeader
          title={
            activeSection === "general"
              ? t("sections.generalTitle")
              : activeSection === "appearance"
                ? t("sections.appearanceTitle")
                : activeSection === "diagnostics"
                  ? t("sections.diagnosticsTitle")
                  : t("sections.about")
          }
        />
      )}

      {(activeSection === "general" || activeSection === "appearance") && (
        <p className="cmp:m-[0_0_var(--space-5)] cmp:text-[color:var(--muted-foreground)] cmp:text-[length:var(--type-small)] cmp:leading-[1.5]">{t("savedAutomatically")}</p>
      )}
      <div className="stack-content leg:flex leg:flex-col leg:gap-[14px] leg:p-[16px] leg:w-[100%] leg:box-border leg:compact:[.mobile-workspace_&]:p-[0] leg:compact:[.mobile-workspace_&]:gap-[12px] cmp:[.configuration-layout_&]:p-[0] cmp:[.configuration-layout_&]:gap-[var(--space-5)]">
        {activeSection === "general" && (
          <div className="stack-card">
            <LanguageSetting setStatus={setStatus} />
            <ToggleRow
              title={t("general.autoRead")}
              desc={t("general.autoReadDescription")}
              checked={settings.auto_pull_on_connect}
              onChange={(v) => onSettingChange("auto_pull_on_connect", v)}
            />


            <ToggleRow
              title={t("general.verify")}
              desc={t("general.verifyDescription")}
              checked={!settings.skip_push_verification}
              onChange={(v) => onSettingChange("skip_push_verification", !v)}
            />

            <ToggleRow
              title={t("general.liveApply")}
              desc={
                liveApplySupported
                  ? t("general.liveApplyDescription")
                  : t("general.liveApplyUnavailable")
              }
              checked={settings.live_apply}
              disabled={!liveApplySupported}
              onChange={(v) => onSettingChange("live_apply", v)}
            />

            <ToggleRow
              title={t("general.snapFrequency")}
              desc={t("general.snapFrequencyDescription")}
              checked={settings.snap_to_iso_frequencies}
              onChange={(v) => onSettingChange("snap_to_iso_frequencies", v)}
            />

            <ToggleRow
              title={t("general.floatingGraph")}
              desc={t("general.floatingGraphDescription")}
              checked={settings.floating_graph_preview ?? true}
              onChange={(v) => onSettingChange("floating_graph_preview", v)}
            />

            {onShowGraphChange !== undefined && (
              <ToggleRow
                title={t("general.showGraph")}
                desc={t("general.showGraphDescription")}
                checked={!!showGraph}
                onChange={onShowGraphChange}
              />
            )}
          </div>
        )}

        {activeSection === "appearance" && (
          <div className="stack-card">
            {mobile ? (
              <ThemePicker
                value={settings.theme}
                options={THEME_OPTIONS}
                onChange={(value) => onSettingChange("theme", value)}
              />
            ) : (
              <SelectRow<AppSettings["theme"]>
                id="theme-select"
                title={t("appearance.colorTheme")}
                desc={t("appearance.colorThemeDescription")}
                value={settings.theme}
                options={THEME_OPTIONS}
                onChange={(val) => onSettingChange("theme", val)}
              />
            )}

            {graphViewMode && onGraphViewModeChange && (
              <SegmentedRow<GraphViewMode>
                title={t("appearance.graphMode")}
                desc={t("appearance.graphModeDescription")}
                value={graphViewMode}
                options={[
                  { value: "shape", label: t("appearance.shape") },
                  { value: "level", label: t("appearance.level") },
                ]}
                onChange={onGraphViewModeChange}
              />
            )}
          </div>
        )}

        {activeSection === "diagnostics" && (
          <>
            <UdevSection
              setStatus={setStatus}
            />

            <div className="stack-card">
              {onOpenDiagnostics && (
                <ActionRow
                  title={t("diagnostics.log")}
                  desc={t("diagnostics.logDescription")}
                  actionLabel={t("diagnostics.viewLog")}
                  icon="terminal"
                  onAction={onOpenDiagnostics}
                />
              )}
            </div>

            <section
              className="leg:compact:hidden settings-plain"
              aria-label={t("shortcuts.title")}
            >
              <h2 className="settings-plain-title">{t("shortcuts.title")}</h2>
              <div className="leg:flex leg:flex-col">
                {KEYBOARD_SHORTCUTS.map(([keys, action]) => (
                  <div className="leg:flex leg:items-center leg:justify-between leg:gap-[12px] leg:min-h-[30px] leg:[border-top:1px_solid_var(--line-subtle)] leg:[&:first-child]:[border-top:0] cmp:[.configuration-layout_&]:p-[var(--space-2)_0]" key={keys}>
                    <span className="leg:text-[color:var(--link-foreground)] leg:[font-family:var(--font-mono)] leg:text-[length:var(--type-caption)] leg:whitespace-nowrap">{keys}</span>
                    <span className="leg:text-[color:var(--muted)] leg:text-[length:var(--type-small)] leg:text-right">{action}</span>
                  </div>
                ))}
              </div>
            </section>
          </>
        )}

        {activeSection === "about" && (
          <>
            <section className="settings-plain" aria-label={t("about.title")}>
              <h2 className="settings-plain-title">Glacier EQ</h2>
              <p className="leg:m-[4px_0_0] leg:max-w-[60ch] leg:text-[color:var(--muted)] leg:text-[length:var(--type-small)] leg:leading-[1.5] cmp:[.configuration-layout_&]:text-[length:var(--type-small)] cmp:[.configuration-layout_&]:leading-[1.5] cmp:[.configuration-layout_&]:text-[color:var(--muted-foreground)]">{t("about.description")}</p>
            </section>

            <dl className="device-spec-list leg:m-[0] leg:p-[0_16px] leg:[.stack-content>&]:px-[0]! leg:compact:[.mobile-workspace_&]:p-[0_16px] cmp:[.configuration-layout_&]:p-[0] cmp:[.configuration-layout_&]:gap-[0]">
              <div>
                <dt>{t("about.version")}</dt>
                <dd>
                  v
                  {typeof __APP_VERSION__ !== "undefined"
                    ? __APP_VERSION__
                    : "0.10.1"}
                </dd>
              </div>
              <div>
                <dt>{t("about.platform")}</dt>
                <dd>
                  {t("about.web")}
                </dd>
              </div>
              <div>
                <dt>{t("about.hardware")}</dt>
                <dd>Savitech SA9312L DSP</dd>
              </div>
              <div>
                <dt>{t("about.license")}</dt>
                <dd>GPL-3.0-only</dd>
              </div>
            </dl>

            <section className="settings-plain" aria-label={t("about.links")}>
              <h2 className="settings-plain-title">{t("about.links")}</h2>
              <div className="leg:flex leg:flex-col leg:w-[100%]">
                <ExternalLinkRow
                  href="https://github.com/Bukutsu/glacier-eq"
                  icon="code"
                  title={t("about.source")}
                  desc={t("about.sourceDescription")}
                />
                <ExternalLinkRow
                  href="https://github.com/Bukutsu/glacier-eq/wiki/Supported-Devices"
                  icon="memory"
                  title={t("about.devices")}
                  desc={t("about.devicesDescription")}
                />
                <ExternalLinkRow
                  href="https://github.com/Bukutsu/glacier-eq/wiki/Troubleshooting"
                  icon="build"
                  title={t("about.troubleshooting")}
                  desc={t("about.troubleshootingDescription")}
                />
                <ExternalLinkRow
                  href="https://github.com/Bukutsu/glacier-eq/issues"
                  icon="bug_report"
                  title={t("about.reportIssue")}
                  desc={t("about.reportIssueDescription")}
                />
              </div>
            </section>

            <p className="leg:m-[0] leg:text-[color:var(--muted)] leg:text-[length:var(--type-small)] leg:leading-[1.4] leg:[.settings-plain_&]:p-[8px_0_0] leg:[.stack-content>&]:px-[0]! cmp:[.configuration-layout_&]:text-[length:var(--type-small)] cmp:[.configuration-layout_&]:leading-[1.5] cmp:[.configuration-layout_&]:text-[color:var(--muted-foreground)]">{t("about.howItWorks")}</p>
          </>
        )}
      </div>
    </ConfigurationLayout>
  );
});
