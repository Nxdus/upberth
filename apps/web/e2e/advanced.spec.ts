import { expect, test } from "@playwright/test"

test("search supports keyboard navigation, dismissal and a resource link", async ({
  page,
}) => {
  await page.goto("/")
  const trigger = page.getByRole("button", { name: "Search workspace" })
  await trigger.focus()
  await page.keyboard.press("Control+k")
  const palette = page.getByRole("dialog", { name: "Search workspace" })
  const input = palette.getByRole("combobox")
  await expect(input).toBeFocused()
  await input.fill("store")
  await expect(
    palette.getByRole("option", { name: /Storefront/ })
  ).toBeVisible()
  await page.keyboard.press("Escape")
  await expect(palette).toBeHidden()
  await expect(trigger).toBeFocused()
  await trigger.click()
  await input.fill("catalog database")
  await input.press("ArrowDown")
  await input.press("Enter")
  await expect(page).toHaveURL(/\/services\/catalog-db$/)
})

test("clears search results after switching workspaces", async ({ page }) => {
  await page.goto("/")
  await page.getByRole("button", { name: /Studio Upberth/ }).click()
  await page.getByRole("menuitem", { name: /Lab viewer/ }).click()
  await expect(page.getByRole("button", { name: /Lab Upberth/ })).toBeVisible()
  await page.getByRole("button", { name: "Search workspace" }).click()
  await page
    .getByRole("combobox", { name: "Search pages and resources" })
    .fill("storefront")
  await expect(
    page.getByText("No matches. Try another name or resource type.")
  ).toBeVisible()
  await expect(page.getByRole("option", { name: /Storefront/ })).toHaveCount(0)
})

test("project displays applications with linked service badges and sort controls", async ({
  page,
}, testInfo) => {
  await page.goto("/applications")
  await expect(
    page.getByRole("heading", { name: "Projects", exact: true })
  ).toBeVisible()
  await page.getByRole("link", { name: "Catalog" }).click()
  await expect(page).toHaveURL(/\/applications\/catalog$/)
  await expect(
    page.getByRole("heading", { name: "Catalog", exact: true })
  ).toBeVisible()
  await expect(
    page.getByRole("combobox", { name: "Sort resources" })
  ).toContainText("Name A–Z")
  const linkedService = page
    .getByRole("row", { name: /Storefront/ })
    .getByRole("link", { name: /Catalog database/ })
  await expect(linkedService).toBeVisible()
  await page.screenshot({
    path: testInfo.outputPath("project-detail.png"),
    animations: "disabled",
    fullPage: true,
  })
  await linkedService.click()
  await expect(page).toHaveURL(/\/services\/catalog-db$/)
})

test("keeps main views within the page width at 320 pixels with reduced motion", async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 700 })
  await page.emulateMedia({ colorScheme: "dark", reducedMotion: "reduce" })
  for (const [url, title] of [
    ["/", "Workspace Overview"],
    ["/applications", "Projects"],
    ["/applications/catalog", "Catalog"],
    ["/applications/catalog/storefront", "Storefront"],
    ["/deployments", "Deployments"],
    ["/alerts", "Alerts"],
    ["/settings", "Workspace Settings"],
  ]) {
    await page.goto(url)
    await expect(
      page.getByRole("heading", { name: title, exact: true })
    ).toBeVisible()
    const fits = await page.evaluate(
      () =>
        document.documentElement.scrollWidth <=
        document.documentElement.clientWidth
    )
    expect(fits, url).toBe(true)
  }
})

test("shows deployment logs without exposing write commands to a viewer", async ({
  page,
  context,
  baseURL,
}) => {
  await context.addCookies([
    { name: "e2e-scenario", value: "viewer", url: baseURL },
  ])
  await page.goto(
    "/applications/catalog/storefront?tab=deployments&deployment=release-failed"
  )
  await expect(page.getByText("Build failed for release-failed")).toBeVisible()
  await expect(
    page.getByRole("button", { name: "Application actions" })
  ).toHaveCount(0)
  await expect(page.getByRole("button", { name: /Rollback to/ })).toHaveCount(0)
  await expect(
    page.getByRole("button", { name: "Terminal", exact: true })
  ).toHaveCount(0)
})
