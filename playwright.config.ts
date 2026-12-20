import { defineConfig, devices } from "@playwright/test";

const port = 4173;
const buildPort = 4174;
// Pages supplies the directory it will upload; preview it without rebuilding.
const prebuilt = process.env.PLAYWRIGHT_WEB_DIST;
const buildURL = `http://localhost:${buildPort}${process.env.VITE_BASE_PATH || "/"}`;

export default defineConfig({
  testDir: "./e2e",
  use: {
    trace: "on-first-retry",
  },
  projects: [
    ...(prebuilt ? [] : [{
      name: "chromium",
      testIgnore: /web-offline\.spec\.ts$/,
      use: { ...devices["Desktop Chrome"], baseURL: `http://localhost:${port}/` },
    }]),
    {
      // The hosted build swaps React for Preact, so check the real bundle too.
      // Simulated DAC tests need dev; the Pages gate skips the native titlebar.
      name: "web-build",
      testIgnore: prebuilt ? [/device-/, /titlebar\.spec\.ts$/] : /device-/,
      use: { ...devices["Desktop Chrome"], baseURL: buildURL },
    },
  ],
  webServer: [
    ...(prebuilt ? [] : [{
      command: `npm run dev:web -- --port ${port} --strictPort`,
      url: `http://localhost:${port}`,
      reuseExistingServer: !process.env.CI,
    }]),
    {
      command: prebuilt
        ? `vite preview --mode web --outDir "${prebuilt}" --port ${buildPort} --strictPort`
        : `vite build --mode web --outDir dist-e2e && vite preview --mode web --outDir dist-e2e --port ${buildPort} --strictPort`,
      url: buildURL,
      reuseExistingServer: !prebuilt && !process.env.CI,
    },
  ],
});
