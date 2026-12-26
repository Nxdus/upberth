import { writeFile } from "node:fs/promises"

import { expect, test } from "@playwright/test"

const routes = [
  ["overview", "/", "Workspace Overview"],
  ["projects", "/applications", "Catalog"],
  ["project", "/applications/catalog", "Storefront"],
  ["application", "/applications/catalog/storefront", "Storefront"],
  ["create", "/applications/catalog", "Create Application"],
  ["nodes", "/nodes", "Edge 1"],
  ["services", "/services", "Catalog database"],
  ["backups", "/backups", "Backups"],
  ["observability", "/observability", "Metrics"],
  ["alerts", "/observability", "Alert Events"],
  ["settings", "/settings", "Team"],
] as const

for (const view of [
  { width: 1440, height: 900, colorScheme: "light" },
  { width: 1440, height: 900, colorScheme: "dark" },
  { width: 390, height: 844, colorScheme: "light" },
  { width: 390, height: 844, colorScheme: "dark" },
] as const) {
  const name = `${view.width}-${view.colorScheme}`
  test.describe(name, () => {
    test.use({
      viewport: { width: view.width, height: view.height },
      colorScheme: view.colorScheme,
    })
    for (const [screen, url, label] of routes) {
      test(`capture ${screen}`, async ({ page }, testInfo) => {
        await page.goto(url)
        if (screen === "create") {
          await page.getByRole("button", { name: "New Application" }).click()
        }
        if (screen === "alerts")
          await page.getByRole("tab", { name: "Alert Events" }).click()
        await expect(page.locator("body")).toContainText(label)
        if (screen === "overview")
          await expect(
            page.getByRole("link", { name: /Storefront/ }).first()
          ).toBeVisible()
        await page.evaluate(() => document.fonts.ready)
        await page.screenshot({
          path: testInfo.outputPath(`${screen}.png`),
          animations: "disabled",
          fullPage: true,
        })
      })
    }
  })
}

test("keeps the Environment link on reload", async ({ page }) => {
  await page.goto("/applications/catalog/storefront?tab=env")
  const tab = page.getByRole("tab", { name: "Environment" })
  await expect(tab).toHaveAttribute("aria-selected", "true")
  await page.reload()
  await expect(tab).toHaveAttribute("aria-selected", "true")
})

test("shows the sign-in screen without an authenticated session", async ({
  context,
  page,
  baseURL,
}) => {
  await context.addCookies([
    { name: "e2e-scenario", value: "signed-out", url: baseURL },
  ])
  await page.goto("/")
  await expect(page.getByLabel("Email", { exact: true })).toBeVisible()
  await expect(page.getByText("Workspace Overview")).toHaveCount(0)
})

test("opens the failed deployment build log from the Overview app link", async ({
  page,
}, testInfo) => {
  await page.goto("/")
  const start = Date.now()
  await page
    .getByRole("link", { name: /Storefront/ })
    .first()
    .click()
  await expect(page.getByText("Build failed for release-failed")).toBeVisible()
  await writeFile(
    testInfo.outputPath("baseline-measurement.json"),
    JSON.stringify({ selections: 1, elapsedMs: Date.now() - start })
  )
})
