import { invoke } from "@/lib/rpc";
import { readLocalStorage } from "@/lib/safeStorage";
import { EDITOR_DRAFT_KEY } from "@/features/eq/lib/editorDraft";
import { LANGUAGE_STORAGE_KEY } from "@/lib/locale";

/**
 * Transitional hand-off to the native Android app: copy the WebView-owned
 * values (draft, trace library, active targets, language and graph mode)
 * into the app data directory once, before the native app replaces this one.
 * The Rust side owns the allowlist, the file format and the one-time check;
 * this side only reads localStorage. Delete with the rest of Tauri.
 */
export const LEGACY_WEBVIEW_KEYS = [
  EDITOR_DRAFT_KEY,
  "glacier-measurements",
  "glacier-user-targets",
  "glacier-active-targets",
  LANGUAGE_STORAGE_KEY,
  "glacier-graph-view-mode",
  "glacier-boot-theme",
] as const;

export async function exportLegacyWebviewData(): Promise<boolean> {
  try {
    await invoke("export_legacy_webview_data", {
      entries: LEGACY_WEBVIEW_KEYS.map((key) => ({
        key,
        value: readLocalStorage(key),
      })),
    });
    return true;
  } catch (error) {
    // The standalone web build has no such command; that is expected there.
    console.warn("Legacy WebView export skipped:", error);
    return false;
  }
}
