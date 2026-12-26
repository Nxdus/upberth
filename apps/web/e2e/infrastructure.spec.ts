import { expect, test } from "@playwright/test"

test("shares backup history and names the target before restoring", async ({
  page,
}) => {
  await page.goto("/backups?tab=history")
  await page.getByRole("button", { name: "Restore", exact: true }).click()
  const review = page.getByRole("alertdialog")
  await expect(review).toContainText("Catalog database")
  await expect(review).toContainText("catalog/backup.sql.gz")
  await review.getByRole("button", { name: "Cancel" }).click()
  await expect(review).toBeHidden()
  await page.reload()
  await expect(page.getByRole("tab", { name: "History" })).toHaveAttribute(
    "aria-selected",
    "true"
  )
})

test("requires explicit reveal before loading service credentials", async ({
  page,
}) => {
  let credentialRequests = 0
  page.on("request", (request) => {
    if (request.url().endsWith("/services/catalog-db/connection"))
      credentialRequests++
  })
  await page.goto("/services/catalog-db/credentials")
  await expect(
    page.getByRole("button", { name: "Copy Password" })
  ).toBeDisabled()
  expect(credentialRequests).toBe(0)
  await page.getByRole("button", { name: "Reveal Secrets" }).click()
  await expect(page.getByText("fixture-only", { exact: true })).toBeVisible()
  await page.getByRole("button", { name: "Hide Secrets" }).click()
  await expect(page.getByText("fixture-only", { exact: true })).toHaveCount(0)
})

test("keeps infrastructure credentials and restore actions out of the viewer UI", async ({
  page,
  context,
  baseURL,
}) => {
  await context.addCookies([
    { name: "e2e-scenario", value: "viewer", url: baseURL },
  ])
  await page.goto("/services/catalog-db/credentials")
  await expect(page.getByText("Credentials are restricted")).toBeVisible()
  await expect(
    page.getByRole("button", { name: "Reveal Secrets" })
  ).toHaveCount(0)
  await page.goto("/backups?tab=history&restore=backup-01")
  await expect(
    page.getByRole("button", { name: "Restore", exact: true })
  ).toBeDisabled()
  await expect(page.getByRole("alertdialog")).toHaveCount(0)
})
