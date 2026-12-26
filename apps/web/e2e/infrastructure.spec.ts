import { expect, test } from "@playwright/test"

test("shows the catalog logos across managed service views", async ({
  page,
  context,
  baseURL,
}) => {
  await context.addCookies([
    { name: "e2e-scenario", value: "empty", url: baseURL },
  ])
  await page.goto("/services")
  const engine = page.getByRole("button", { name: /^SeaweedFS S3/ })
  const seaweedLogo = 'img[src$="/template-logos/seaweedfs.webp"]'
  await expect(engine.locator(seaweedLogo)).toBeVisible()
  await expect(page.locator('main img[src*="/template-logos/"]')).toHaveCount(8)

  await engine.click()
  const dialog = page.getByRole("dialog", { name: "New Managed Service" })
  await expect(dialog.locator('img[src*="/template-logos/"]')).toHaveCount(8)
  await expect
    .poll(() =>
      dialog
        .locator(seaweedLogo)
        .evaluate((logo: HTMLImageElement) => logo.naturalWidth)
    )
    .toBeGreaterThan(0)

  await context.clearCookies({ name: "e2e-scenario" })
  await page.goto("/services")
  const service = page.getByRole("row", { name: /Catalog database/ })
  const postgresLogo = 'img[src$="/template-logos/postgres.webp"]'
  await expect(service.locator(postgresLogo)).toBeVisible()
  await service.getByRole("button", { name: "Catalog database" }).click()
  await expect(
    page.getByRole("heading", { name: "Catalog database", exact: true })
  ).toBeVisible()
  await expect(page.locator(postgresLogo)).toBeVisible()
})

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

test("groups multi-container stacks, filters containers, and opens inspect sheet", async ({
  page,
}) => {
  await page.goto("/nodes/edge-1/containers")
  await expect(
    page.getByRole("heading", { name: "Unmanaged / Orphaned (3)" })
  ).toBeVisible()
  await expect(
    page.getByRole("heading", { name: "Managed (1)" })
  ).toBeVisible()

  // Multi-container Compose stack shows group header with stack actions;
  // single-container project ("solo-db") does not render a stack header.
  await expect(page.getByText("2 containers")).toBeVisible()
  await expect(page.getByRole("button", { name: "Stop all" })).toHaveCount(1)
  await expect(page.getByRole("button", { name: "Remove stack" })).toHaveCount(
    1
  )

  // Wildcard IPv4/IPv6 ports collapse into a single compact port chip.
  const pgRow = page.getByRole("row", { name: /upberth-dev-postgres/ })
  await expect(pgRow).toContainText(":5434")
  await expect(pgRow).toContainText("1 vol")
  await expect(pgRow).toContainText("External")

  // Core containers stay collapsed under All and show when expanded or filtered.
  await expect(
    page.getByRole("row", { name: /upberth-proxy/ })
  ).toHaveCount(0)
  await page
    .getByRole("group", { name: "Container categories" })
    .getByRole("button", { name: /Core/ })
    .click()
  await expect(page.getByRole("row", { name: /upberth-proxy/ })).toBeVisible()

  // Search filters across all categories.
  await page
    .getByRole("group", { name: "Container categories" })
    .getByRole("button", { name: /^All/ })
    .click()
  await page
    .getByRole("textbox", { name: "Search containers" })
    .fill("legacy-web")
  await expect(page.getByRole("row", { name: /legacy-web/ })).toBeVisible()
  await expect(
    page.getByRole("row", { name: /upberth-dev-postgres/ })
  ).toHaveCount(0)
  await expect(page.getByRole("heading", { name: /Managed/ })).toHaveCount(0)

  // Clicking container name opens right-side detail Sheet with full mounts/ports/conflict.
  await page.getByRole("button", { name: "legacy-web", exact: true }).click()
  const sheet = page.getByRole("dialog")
  await expect(sheet).toContainText("c-legacy-web-1234567890")
  await expect(sheet).toContainText("8081 → 80/tcp")
  await expect(sheet).toContainText("/srv/shared-data")
  await expect(sheet).toContainText("bind · ro")
  await expect(sheet).toContainText("shared with legacy-worker")
})

