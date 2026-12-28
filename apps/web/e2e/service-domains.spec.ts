import { expect, test } from "@playwright/test"

test("shows private connectivity in the Domains tab for PostgreSQL", async ({
  page,
}) => {
  await page.goto("/services/catalog-db")
  await page.getByRole("tab", { name: "Domains" }).click()
  await expect(page).toHaveURL(/\/services\/catalog-db\/domains$/)
  await expect(page.getByText("Private hostname")).toBeVisible()
  await expect(page.getByRole("button", { name: "Save Domain" })).toHaveCount(0)
})

test("saves a SeaweedFS domain for one bucket", async ({ page }) => {
  await page.route("**/api/upberth/services", async (route) => {
    const response = await route.fetch()
    const { services } = await response.json()
    await route.fulfill({
      json: {
        services: services.map((service: { kind: string }) => ({
          ...service,
          kind: "seaweedfs",
        })),
      },
    })
  })
  await page.route(
    "**/api/upberth/services/catalog-db/domain",
    async (route) => {
      const domain =
        route.request().method() === "PUT"
          ? route.request().postDataJSON()
          : null
      await route.fulfill({
        json: { domain, agent_ready: true, apply_error: null },
      })
    }
  )

  await page.goto("/services/catalog-db/domains")
  await page.getByLabel("Domain name").fill("storage.example.com")
  await page.getByLabel("Bucket").fill("public-files")
  await page.getByRole("button", { name: "Save Domain" }).click()
  await expect(
    page.getByText("https://storage.example.com/public-files")
  ).toBeVisible()
})
