// Loaded on demand: the hosted web build never opens a native window.
const currentWindow = () =>
  import("@tauri-apps/api/window").then((m) => m.getCurrentWindow());

type WindowAction = "minimize" | "toggleMaximize" | "close";

/** Tauri's drag region only reacts to mousedown, so start touch and pen
 *  drags ourselves. Only the bare drag surface counts, never its buttons. */
export function enableTouchDrag(root: Document = document): void {
  root.addEventListener("pointerdown", (event) => {
    if (event.pointerType === "mouse") return;
    const target = event.target;
    if (!(target instanceof Element) || !target.hasAttribute("data-tauri-drag-region")) return;
    void currentWindow().then((win) => win.startDragging());
  });
}

/** Wire the buttons in index.html without relying on window.__TAURI__. */
export async function wireTitlebarControls(windows: boolean): Promise<void> {
  const win = await currentWindow();
  for (const button of document.querySelectorAll<HTMLButtonElement>("[data-window-action]")) {
    const action = button.dataset.windowAction as WindowAction;
    button.addEventListener("click", () => { void win[action](); });
  }
  if (!windows) return;

  const maximize = document.querySelector<HTMLButtonElement>('[data-window-action="toggleMaximize"]');
  if (!maximize) throw new Error("Missing maximize button");
  const updateLabel = async () => {
    maximize.setAttribute("aria-label", (await win.isMaximized()) ? "Restore" : "Maximize");
  };
  await win.onResized(updateLabel);
  await updateLabel();

  const showSnapLayout = async () => {
    const { invoke } = await import("@tauri-apps/api/core");
    await win.setFocus();
    await invoke("plugin:decorum|show_snap_overlay");
  };
  let snapTimer: number;
  const cancelSnap = () => window.clearTimeout(snapTimer);
  maximize.addEventListener("pointerenter", (event) => {
    if (event.pointerType === "mouse") snapTimer = window.setTimeout(showSnapLayout, 620);
  });
  maximize.addEventListener("pointerleave", cancelSnap);
  maximize.addEventListener("pointerdown", cancelSnap);
}
