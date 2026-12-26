import { expect, test } from "@playwright/test"

test("opens an older failed release directly and restores selection on reload", async ({
  page,
  context,
  baseURL,
}) => {
  await context.addCookies([
    { name: "e2e-scenario", value: "older-failure", url: baseURL },
  ])
  await page.goto("/")
  const failed = page.getByRole("row", { name: /Storefront.*failed/i })
  await failed.getByRole("link", { name: /Storefront/ }).click()
  await expect(page).toHaveURL(/deployment=release-failed/)
  await expect(page.getByText("Build failed for release-failed")).toBeVisible()
  await page.reload()
  await expect(page.getByText("Build failed for release-failed")).toBeVisible()
  await page.getByRole("button", { name: /a1b2c3d.*Success/ }).click()
  await expect(
    page.getByText("Build succeeded for release-active")
  ).toBeVisible()
  await page.goBack()
  await expect(page.getByText("Build failed for release-failed")).toBeVisible()
})

test("separates the active release and the latest deployment", async ({
  page,
}) => {
  await page.goto("/applications/catalog/storefront")
  const active = page
    .getByRole("heading", { name: "Active release" })
    .locator("..")
  const latest = page
    .getByRole("heading", { name: "Latest deployment" })
    .locator("..")
  await expect(active).toContainText("a1b2c3d")
  await expect(latest).toContainText("f1e2d3c")
  await expect(latest).toContainText(/failed/i)
  await expect(active).toContainText("Runtime status unknown")
})

test("keeps the old Ops URL and exposes project services and search", async ({
  page,
}) => {
  await page.goto("/applications/catalog/storefront?tab=ops")
  await expect(
    page.getByRole("tab", { name: "Operations", exact: true })
  ).toHaveAttribute("aria-selected", "true")
  await page.goto("/applications/catalog?environment=obsolete")
  await expect(
    page.getByRole("link", { name: "Catalog database" })
  ).toBeVisible()
  await expect(page.getByRole("cell", { name: /Storefront/ })).toBeVisible()
  await page
    .getByRole("textbox", { name: "Search project resources" })
    .fill("does not exist")
  await expect(page.getByRole("cell", { name: /Storefront/ })).toHaveCount(0)
  await page.getByRole("button", { name: "Clear filters" }).click()
  await expect(page.getByRole("cell", { name: /Storefront/ })).toBeVisible()
})
