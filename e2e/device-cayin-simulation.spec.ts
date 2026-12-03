import { expect, test } from "@playwright/test";

// The simulated DAC exists to show UI changes for hardware we do not own.
test("simulated Cayin RU3 shows its controls and no preamp", async ({
  page,
}) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  await page.goto("/");
  await page.getByRole("link", { name: "Device" }).first().click();
  await page.getByRole("button", { name: /simulated/i }).click();
  await page.locator("#dev-preview-model").click();
  await page.getByRole("option", { name: "Cayin RU3", exact: true }).click();

  await page.getByText("Controls", { exact: true }).first().click();
  await expect(page.getByText("DAC filter")).toBeVisible();
  await expect(page.getByText("USB audio mode")).toBeVisible();

  await page.getByText("Maintenance", { exact: true }).first().click();
  await expect(page.getByText("Reset device controls")).toBeVisible();
  await expect(page.getByText("Factory reset").first()).toBeVisible();

  await page.getByRole("link", { name: "EQ", exact: true }).first().click();
  await expect(page.locator(".preamp-card:visible")).toHaveCount(0);
  expect(errors).toEqual([]);
});
