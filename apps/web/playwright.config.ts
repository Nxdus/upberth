import { defineConfig } from "@playwright/test"

const web = "http://localhost:3210"
const api = "http://127.0.0.1:3211"

export default defineConfig({
  testDir: "./e2e",
  workers: process.env.CI ? 2 : 4,
  fullyParallel: true,
  expect: { timeout: 15_000 },
  reporter: "list",
  use: { baseURL: web, trace: "retain-on-failure" },
  webServer: [
    { command: "bun run e2e/control-plane.ts", url: `${api}/health` },
    {
      command: process.env.CI ? "bun run start -p 3210" : "bun run dev -p 3210",
      url: web,
      timeout: 120_000,
      env: { UPBERTH_API_URL: api },
    },
  ],
})
