import { useEffect, useState } from "react";
import { clearMaterialYouVars } from "@/features/settings/lib/materialYou";
import { isAndroidDevice } from "@/lib/platform";
import { systemThemeName } from "@/features/settings/lib/theme";
import { writeLocalStorage } from "@/lib/safeStorage";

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

export function useThemeSync(theme: string, _appearanceReady = true): string {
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
      writeLocalStorage(
        "glacier-boot-theme",
        JSON.stringify({
          preference: theme,
          theme: root.getAttribute("data-theme"),
          background:
            style.getPropertyValue("--background").trim() ||
            style.getPropertyValue("--bg").trim(),
          colorScheme: style.colorScheme,
        }),
      );
      root.style.removeProperty("--boot-background");
    };

    const applyTheme = async () => {
      let resolved = theme;
      document.documentElement.style.removeProperty("color-scheme");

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
        // The browser cannot read the Android system palette, so fall back to auto.
        clearMaterialYouVars();
        const prefersDark = window.matchMedia(
          "(prefers-color-scheme: dark)",
        ).matches;
        resolved = systemThemeName(prefersDark);
        if (!active) return;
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

    return () => {
      active = false;
      cleanups.forEach((cleanup) => cleanup());
    };
  }, [theme]);

  return resolvedTheme;
}
