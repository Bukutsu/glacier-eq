import { expect, test } from "@playwright/test";

test.use({ userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)" });

test("Windows titlebar works without the global Tauri API", async ({ page }) => {
  const calls: string[] = [];
  await page.exposeFunction("recordWindowCommand", (command: string) => {
    calls.push(command);
  });
  await page.addInitScript(() => {
    const browser = window as Window & {
      recordWindowCommand(command: string): Promise<void>;
    };
    let maximized = true;
    let resize: (event: { payload: { width: number; height: number } }) => void;
    Object.assign(window, {
      __TAURI_INTERNALS__: {
        metadata: { currentWindow: { label: "main" } },
        transformCallback(callback: typeof resize) {
          resize = callback;
          return 0;
        },
        async invoke(command: string) {
          switch (command) {
            case "plugin:event|listen": return 0;
            case "plugin:window|is_maximized": return maximized;
            case "plugin:window|toggle_maximize":
              maximized = !maximized;
              resize({ payload: { width: 1280, height: 720 } });
          }
          await browser.recordWindowCommand(command);
        },
      },
    });
  });
  await page.goto("./");

  await page.getByRole("button", { name: "Restore", exact: true }).click();
  const maximize = page.getByRole("button", { name: "Maximize", exact: true });
  await expect(maximize).toBeVisible();
  await page.getByRole("button", { name: "Minimize", exact: true }).click();
  await maximize.hover();
  await expect.poll(() => calls.slice(-2)).toEqual([
    "plugin:window|set_focus",
    "plugin:decorum|show_snap_overlay",
  ]);
  await page.getByRole("button", { name: "Close", exact: true }).click();
  await expect.poll(() => calls).toEqual([
    "plugin:window|toggle_maximize",
    "plugin:window|minimize",
    "plugin:window|set_focus",
    "plugin:decorum|show_snap_overlay",
    "plugin:window|close",
  ]);
});
