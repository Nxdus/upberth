import { expect, test } from "@playwright/test"

test("opens a live incident and keeps resolved alerts in their own view", async ({
  page,
}) => {
  await page.goto("/alerts")
  await expect(
    page.getByRole("tab", { name: "Active", exact: true })
  ).toHaveAttribute("aria-selected", "true")
  await expect(page.getByRole("link", { name: "Edge 1" })).toBeVisible()
  await expect(page.getByRole("link", { name: "Edge 2" })).toHaveCount(0)
  await page.getByRole("link", { name: "Edge 1" }).click()
  await expect(page).toHaveURL(/\/alerts\/alert-memory$/)
  await expect(
    page.getByRole("heading", { name: "Memory usage exceeded 90%" })
  ).toBeVisible()
  await page.goto("/alerts?tab=resolved")
  await expect(page.getByRole("link", { name: "Edge 2" })).toBeVisible()
  await expect(page.getByRole("link", { name: "Edge 1" })).toHaveCount(0)
})

test("keeps the Uptime tab shareable", async ({ page }) => {
  await page.goto("/observability")
  await page.getByRole("tab", { name: "Uptime" }).click()
  await expect(page).toHaveURL(/\?tab=uptime$/)
  await page.reload()
  await expect(page.getByRole("tab", { name: "Uptime" })).toHaveAttribute(
    "aria-selected",
    "true"
  )
})
