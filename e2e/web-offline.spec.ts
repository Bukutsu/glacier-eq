import { expect, test } from "@playwright/test";

test("ships an inert first screen before the app loads", async ({ request }) => {
  const response = await request.get("./");
  await expect(response).toBeOK();
  const html = await response.text();
  expect(html).toContain('<div id="prerender" inert aria-hidden="true">');
  expect(html).toContain('class="prerender-desktop"');
  expect(html).toContain('class="prerender-mobile"');
});

test("reloads the editor and saved profiles offline without WebHID", async ({
  context,
  page,
  baseURL,
}) => {
  const url = new URL("./", baseURL);
  // Seed an existing browser profile once, before the first navigation.
  await page.addInitScript(() => {
    Reflect.deleteProperty(Navigator.prototype, "hid");
    if (sessionStorage.getItem("profile-seeded")) return;
    localStorage.setItem("glacier-eq-profiles", JSON.stringify([
      { name: "Saved desktop setup", data: { filters: [], global_gain: 0 }, modified: null },
    ]));
    sessionStorage.setItem("profile-seeded", "yes");
  });
  await page.goto("./");
  await expect(page.getByRole("button", { name: "Add band" })).toBeVisible();
  await expect.poll(() =>
    page.evaluate(() => navigator.serviceWorker?.controller?.scriptURL),
  ).toBe(new URL("sw.js", url).href);

  await context.setOffline(true);
  const response = await page.reload();
  expect(response?.fromServiceWorker()).toBe(true);
  await expect(page.locator("#prerender")).toHaveCount(0);
  await page.getByRole("button", { name: "Add band" }).click();
  await expect(page.getByRole("button", { name: /Filter bands/ })).toContainText("1/10");

  await page.getByRole("link", { name: "Profiles", exact: true }).click();
  await expect(page.getByText("Saved desktop setup", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Connect DAC" }).click();
  await expect(page.getByText("WebHID requires a Chromium-based browser over HTTPS or localhost."))
    .toBeVisible();
});
