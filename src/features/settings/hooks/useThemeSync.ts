import { useEffect, useState } from "react";
import {
  applyMaterialYouVars,
  clearMaterialYouVars,
  getMaterialYouColors,
  materialYouToCssVars,
  notifyThemeVarsChanged,
} from "@/features/settings/lib/materialYou";
import { isAndroidDevice, isTauri } from "@/lib/platform";
import { systemThemeName } from "@/features/settings/lib/theme";
import { writeLocalStorage } from "@/lib/safeStorage";
import { customThemeStyle } from "@/features/settings/lib/customTheme";
import type { AppSettings } from "@/types";

const THEME_BG_COLORS: Record<string, string> = {
  "material-you": "#181920",
  "tokyo-night": "#20212b",
  "tokyo-night-storm": "#282b35",
  "tokyo-night-day": "#e6e7ed",
  nord: "#2e3440",
  dracula: "#191a21",
  gruvbox: "#282828",
  "catppuccin-mocha": "#1e1e2e",
  "catppuccin-latte": "#e6e9ef",
};

function updateThemeColorMeta(themeName: string, overrideColor?: string) {
  if (typeof document === "undefined") return;
  const color = overrideColor ?? THEME_BG_COLORS[themeName] ?? "#20212b";
  let meta = document.querySelector('meta[name="theme-color"]');
  if (!meta) {
    meta = document.createElement("meta");
    meta.setAttribute("name", "theme-color");
    document.head.appendChild(meta);
  }
  meta.setAttribute("content", color);
}

function getInitialTheme(theme: string): string {
  if (theme !== "auto") return theme;
  if (typeof window !== "undefined" && window.matchMedia) {
    return systemThemeName(
      window.matchMedia("(prefers-color-scheme: dark)").matches,
    );
  }
  return "tokyo-night";
}

export function useThemeSync(
  theme: string,
  appearanceReady = true,
  customTheme?: AppSettings["custom_theme"],
): string {
  const [resolvedTheme, setResolvedTheme] = useState(() =>
    getInitialTheme(theme),
  );

  useEffect(() => {
    let active = true;

    const isAndroid = isAndroidDevice();

    const syncSystemBars = () => {
      if (!active) return;
      const root = document.documentElement;
      const style = getComputedStyle(root);
      const colorScheme = style.colorScheme;
      writeLocalStorage(
        "glacier-boot-theme",
        JSON.stringify({
          preference: theme,
          theme: root.getAttribute("data-theme"),
          background:
            style.getPropertyValue("--background").trim() ||
            style.getPropertyValue("--bg").trim(),
          colorScheme,
        }),
      );
      root.style.removeProperty("--boot-background");
      if (!isAndroid || !isTauri()) return;
      const dark = colorScheme === "dark";
      void import("@/lib/rpc")
        .then(async ({ invoke }) => {
          try {
            await invoke("plugin:material-you|set_system_bar_appearance", {
              dark,
            });
          } finally {
            // React has committed the editor and essential preferences are ready.
            // Release even if system-bar sync fails; the native deadline also fails open.
            if (active && appearanceReady)
              await invoke("plugin:material-you|release_startup_splash");
          }
        })
        .catch((error) =>
          console.error("Failed to sync Android system bars:", error),
        );
    };

    // Try Material You; returns true when dynamic colors were applied.
    const applyMaterialYou = async (): Promise<boolean> => {
      if (!isTauri()) return false;
      try {
        const colors = await getMaterialYouColors();
        if (!active || !colors) return false;
        const vars = materialYouToCssVars(colors);
        applyMaterialYouVars(vars);
        document.documentElement.style.colorScheme = colors.dark
          ? "dark"
          : "light";
        syncSystemBars();
        updateThemeColorMeta("material-you", vars["--bg"]);
        console.info(
          `[theme] Material You applied (dark=${colors.dark} primary=${vars["--cyan"]})`,
        );
        return true;
      } catch (e) {
        console.error("Failed to read Material You colors:", e);
        return false;
      }
    };

    const applyTheme = async () => {
      const root = document.documentElement;
      let resolved = theme;
      root.style.removeProperty("color-scheme");

      if (theme === "custom") {
        clearMaterialYouVars(false);
        const { colorScheme, variables } = customThemeStyle(customTheme);
        root.dataset.theme = "custom";
        root.dataset.customScheme = colorScheme;
        root.style.colorScheme = colorScheme;
        for (const [name, value] of Object.entries(variables)) {
          root.style.setProperty(name, value);
        }
        setResolvedTheme("custom");
        updateThemeColorMeta("custom", variables["--custom-background"]);
        notifyThemeVarsChanged();
        syncSystemBars();
        return;
      }
      delete root.dataset.customScheme;

      // Material You reads the Android system palette. Gate it on Android as
      // well as on the setting: a saved value written by an Android build (the
      // default there) or edited by hand must not put an Android theme on a
      // desktop or web build.
      const wantsMaterialYou =
        isAndroid && (theme === "material-you" || theme === "auto");
      if (wantsMaterialYou) {
        if (!active) return;
        setResolvedTheme("material-you");
        document.documentElement.setAttribute("data-theme", "material-you");
        if (await applyMaterialYou()) return;
        if (!active) return;
        // Unavailable (desktop, web, or pre-Android-12): fall back to auto.
        clearMaterialYouVars();
        const prefersDark = window.matchMedia(
          "(prefers-color-scheme: dark)",
        ).matches;
        resolved = systemThemeName(prefersDark);
        setResolvedTheme(resolved);
        document.documentElement.setAttribute("data-theme", resolved);
        updateThemeColorMeta(resolved);
        syncSystemBars();
        return;
      }

      clearMaterialYouVars();

      if (theme === "auto") {
        let prefersDark = window.matchMedia(
          "(prefers-color-scheme: dark)",
        ).matches;

        if (!isAndroid && isTauri()) {
          try {
            const { getCurrentWindow } = await import("@tauri-apps/api/window");
            const appWindow = getCurrentWindow();
            const tauriTheme = await appWindow.theme();
            if (tauriTheme === "dark") {
              prefersDark = true;
            } else if (tauriTheme === "light") {
              prefersDark = false;
            }
          } catch (e) {
            console.error("Failed to query Tauri window theme:", e);
          }
        }
        resolved = systemThemeName(prefersDark);
      }

      if (!active) return;
      setResolvedTheme(resolved);
      document.documentElement.setAttribute("data-theme", resolved);
      updateThemeColorMeta(resolved);
      syncSystemBars();
    };

    applyTheme();

    const cleanups: (() => void)[] = [];

    const mediaQuery = window.matchMedia("(prefers-color-scheme: dark)");
    const handleMediaChange = () => {
      applyTheme();
    };
    mediaQuery.addEventListener("change", handleMediaChange);
    cleanups.push(() =>
      mediaQuery.removeEventListener("change", handleMediaChange),
    );

    // Tauri window theme change listener (for instant system theme events)
    if (theme === "auto" && isTauri()) {
      let listenerActive = true;
      let tauriUnlisten: (() => void) | null = null;

      (async () => {
        try {
          const { getCurrentWindow } = await import("@tauri-apps/api/window");
          const appWindow = getCurrentWindow();
          if (!listenerActive) return;
          const unlisten = await appWindow.onThemeChanged(() => {
            applyTheme();
          });
          if (!listenerActive) {
            unlisten();
          } else {
            tauriUnlisten = unlisten;
          }
        } catch (e) {
          console.error("Failed to listen to Tauri theme change:", e);
        }
      })();

      cleanups.push(() => {
        listenerActive = false;
        if (tauriUnlisten) {
          tauriUnlisten();
        }
      });
    }

    return () => {
      active = false;
      cleanups.forEach((cleanup) => cleanup());
    };
  }, [theme, appearanceReady, customTheme]);

  return resolvedTheme;
}
