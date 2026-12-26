import { expect, test } from "@playwright/test"

test("opens exact build logs from deployment history and the shared URL", async ({
  page,
}) => {
  await page.goto("/deployments?status=failed")
  await expect(page.getByRole("heading", { name: "Deployments" })).toBeVisible()
  await page.getByRole("button", { name: "Storefront" }).click()
  const panel = page.getByRole("dialog", { name: "Deployment details" })
  await expect(panel.getByText("Build failed for release-failed")).toBeVisible()
  await panel.getByRole("link", { name: "Open full page" }).click()
  await expect(page).toHaveURL(/\/deployments\/release-failed$/)
  await page.reload()
  await expect(page.getByText("Build failed for release-failed")).toBeVisible()
})

test("keeps the application created when the next deploy request fails", async ({
  page,
}) => {
  let createRequests = 0
  page.on("request", (request) => {
    if (
      request.method() === "POST" &&
      request.url().endsWith("/api/upberth/applications")
    )
      createRequests++
  })
  await page.goto("/applications/new?project=catalog")
  await page.getByRole("tab", { name: "Docker Image" }).click()
  await page.getByRole("button", { name: "Continue", exact: true }).click()
  await page.getByLabel("Name", { exact: true }).fill("Review fixture")
  await page
    .getByLabel("Docker Image", { exact: true })
    .fill("example/app:latest")
  await page.getByRole("button", { name: "Review application" }).click()
  await expect(page.getByText("Production", { exact: true })).toBeVisible()
  await page.getByRole("button", { name: "Create and deploy" }).click()
  await expect(page.getByText("Target node no longer available")).toBeVisible()
  await page.getByRole("button", { name: "Open application" }).click()
  await expect(page).toHaveURL(/\/applications\/catalog\/new-app$/)
  expect(createRequests).toBe(1)
})
