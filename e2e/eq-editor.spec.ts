import { expect, test } from "@playwright/test";

test("adding a band updates the band count", async ({ page }) => {
  await page.goto("./");

  const bandsHeader = page.getByRole("button", { name: /Filter bands/ });
  await expect(bandsHeader).toContainText("0/10");

  await page.getByRole("button", { name: "Add band" }).click();

  await expect(bandsHeader).toContainText("1/10");
  await expect(page.getByText("No bands yet. The EQ is flat.")).toBeHidden();
});

test("preamp slider stays hidden under auto preamp until toggled", async ({
  page,
}) => {
  await page.goto("./");

  const autoSwitch = page.getByRole("switch", { name: "Auto preamp" });
  // Both layouts stay mounted; only the visible one's controls count.
  const preampGain = page.locator('[aria-label="Preamp gain"]:visible');
  await expect(autoSwitch).toBeChecked();
  await expect(preampGain).toHaveCount(0);

  await autoSwitch.click();
  await expect(autoSwitch).not.toBeChecked();
  await expect(preampGain).toHaveCount(2);

  await autoSwitch.click();
  await expect(autoSwitch).toBeChecked();
  await expect(preampGain).toHaveCount(0);
});
