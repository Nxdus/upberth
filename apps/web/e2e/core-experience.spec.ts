import { expect, test } from "@playwright/test"

test("saves the healthcheck path in application settings without deploying", async ({
  page,
}) => {
  const savedPaths: string[] = []
  let deployRequests = 0
  page.on("request", (request) => {
    if (
      request.method() === "POST" &&
      request.url().endsWith("/applications/storefront/deploy")
    ) {
      deployRequests += 1
    }
  })
  await page.route("**/api/upberth/applications/storefront", async (route) => {
    if (route.request().method() !== "PATCH") {
      await route.continue()
      return
    }
    const { healthcheck_path } = route.request().postDataJSON()
    savedPaths.push(healthcheck_path)
    await route.fulfill({ json: { healthcheck_path } })
  })
  await page.goto("/applications/catalog/storefront?tab=settings")

  const path = page.getByLabel("Healthcheck Path", { exact: true })
  const save = page.getByRole("button", { name: "Save Healthcheck Path" })
  await expect(path).toHaveValue("/health")
  await expect(save).toBeDisabled()

  await path.fill("health")
  await expect(save).toBeDisabled()
  await expect(page.getByText("Enter a path starting with /.")).toBeVisible()

  await path.fill("/")
  await save.click()
  await expect(page.getByText("Healthcheck path saved")).toBeVisible()
  await expect(save).toBeDisabled()

  await path.fill("")
  await save.click()
  await expect.poll(() => savedPaths).toEqual(["/", ""])
  await expect(save).toBeDisabled()
  expect(deployRequests).toBe(0)
})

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
  const active = page.getByRole("button", { name: /a1b2c3d/ })
  const latest = page.getByRole("button", { name: /f1e2d3c/ })
  await expect(active).toContainText("Active")
  await expect(latest).toContainText(/failed/i)
  await expect(latest).not.toContainText("Active")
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
    page.getByRole("link", { name: "Catalog database" }).first()
  ).toBeVisible()
  await expect(page.getByRole("cell", { name: /Storefront/ })).toBeVisible()
  await page
    .getByRole("textbox", { name: "Search project resources" })
    .fill("does not exist")
  await expect(page.getByRole("cell", { name: /Storefront/ })).toHaveCount(0)
  await page.getByRole("button", { name: "Clear filters" }).click()
  await expect(page.getByRole("cell", { name: /Storefront/ })).toBeVisible()
})
