import { expect, test } from "@playwright/test"

test("opens Projects from the mobile menu with the keyboard", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto("/")
  const menu = page.getByRole("button", { name: "Toggle Sidebar" })
  await menu.focus()
  await page.keyboard.press("Enter")
  const sidebar = page.getByRole("dialog", { name: "Sidebar" })
  const projects = sidebar.getByRole("link", { name: "Projects" })
  await expect(projects).toBeVisible()
  await projects.focus()
  await page.keyboard.press("Enter")
  await expect(page).toHaveURL(/\/applications$/)
  await expect(page.getByRole("heading", { name: "Projects" })).toBeVisible()
  await expect(sidebar).toBeHidden()
})

test("drops the previous workspace's resources when the new request fails", async ({
  page,
  context,
  baseURL,
}) => {
  await context.addCookies([
    { name: "e2e-scenario", value: "switch-error", url: baseURL },
  ])
  await page.goto("/applications/catalog")
  await expect(page.getByRole("heading", { name: "Catalog" })).toBeVisible()
  await page.getByRole("button", { name: /Studio Upberth/ }).click()
  await page.getByRole("menuitem", { name: /Lab viewer/ }).click()
  await expect(page).toHaveURL(/\/applications$/)
  await expect(page.getByRole("button", { name: /Lab Upberth/ })).toBeVisible()
  await expect(
    page.getByText("Some workspace data could not be loaded")
  ).toBeVisible()
  await expect(page.getByText("Storefront")).toHaveCount(0)
  await expect(page.getByText("Catalog", { exact: true })).toHaveCount(0)
})

test("opens the legacy create application link and keeps unrelated query parameters", async ({
  page,
}) => {
  await page.goto("/applications/catalog?create_app=1&source=legacy")
  await expect(
    page.getByRole("dialog", { name: "Create Application" })
  ).toBeVisible()
  await expect(page).toHaveURL(/\?source=legacy$/)
})
