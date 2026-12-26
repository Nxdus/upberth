import { expect, test, type Page } from "@playwright/test"
import type { AppTemplate } from "../lib/api-types"

const grafana: AppTemplate = {
  id: "grafana",
  name: "Grafana",
  category: "Monitoring",
  description: "Visualize dashboards, logs, and alerts.",
  image: "grafana/grafana:latest",
  container_port: 3000,
  docs_url: "https://grafana.com/docs/grafana/latest/",
  healthcheck_path: "/api/health",
  volumes: [],
  env_vars: [
    {
      key: "GF_SECURITY_ADMIN_PASSWORD",
      description: "Initial password for the admin account.",
      default_value: null,
      is_secret: true,
      auto_generate: true,
    },
  ],
}

async function mockTemplateCatalog(page: Page) {
  await page.route("**/api/upberth/templates", (route) =>
    route.fulfill({
      json: {
        templates: [
          grafana,
          {
            id: "excalidraw",
            name: "Excalidraw",
            category: "Productivity",
            description: "Draw diagrams in your browser.",
            image: "excalidraw/excalidraw:latest",
            container_port: 80,
            healthcheck_path: "/",
            docs_url: "https://docs.excalidraw.com/",
            volumes: [],
            env_vars: [],
          },
        ],
      },
    })
  )
}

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

test("shows generated template credentials before opening the application", async ({
  page,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"])
  const response = await page.request.get("/api/upberth/applications")
  expect(response.ok()).toBe(true)
  const {
    applications: [application],
  } = await response.json()
  const appPath = "/applications/catalog/storefront"
  let dismissed = false
  let openedBeforeDismissal = false
  page.on("request", (request) => {
    if (!dismissed && new URL(request.url()).pathname === appPath) {
      openedBeforeDismissal = true
    }
  })

  await mockTemplateCatalog(page)
  await page.route("**/api/upberth/templates/grafana/deploy", async (route) => {
    expect(route.request().postDataJSON()).toMatchObject({
      project_id: "catalog",
      node_id: "edge-1",
      name: "Grafana",
      env_overrides: { GF_SECURITY_ADMIN_PASSWORD: "" },
    })
    await route.fulfill({
      status: 201,
      json: {
        application,
        deployment: null,
        generated_secrets: { GF_SECURITY_ADMIN_PASSWORD: "example-password" },
      },
    })
  })

  await page.goto("/applications/new?project=catalog")
  await page.getByRole("link", { name: /^Template Browse/ }).click()
  await expect(page).toHaveURL(/\/applications\/templates\?project=catalog$/)
  await page.getByRole("link", { name: /^Grafana/ }).click()
  await expect(
    page.getByRole("heading", { name: "Grafana", exact: true })
  ).toBeVisible()
  const advanced = page.getByRole("button", {
    name: "Advanced environment variables",
  })
  await expect(advanced).toHaveAttribute("aria-expanded", "false")
  await advanced.click()
  await expect(page.getByLabel(/GF_SECURITY_ADMIN_PASSWORD/)).toBeVisible()
  await page.getByLabel("Target node").click()
  await expect(
    page.getByRole("option", { name: "Edge 2 (offline)" })
  ).toBeDisabled()
  await page.getByRole("option", { name: "Edge 1", exact: true }).click()
  await page.getByRole("button", { name: "Deploy", exact: true }).click()

  await expect(
    page.getByRole("heading", { name: "Generated credentials" })
  ).toBeFocused()
  await expect(
    page.getByText("example-password", { exact: true })
  ).toBeVisible()
  await page
    .getByRole("button", { name: "Copy GF_SECURITY_ADMIN_PASSWORD" })
    .click()
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toBe("example-password")
  await expect(page).toHaveURL(
    /\/applications\/templates\/grafana\?project=catalog$/
  )
  dismissed = true
  await page.getByRole("button", { name: "Open application" }).click()
  await expect(page).toHaveURL(appPath)
  expect(openedBeforeDismissal).toBe(false)
})

test("restores template filters and can create from a shared link without deploying", async ({
  page,
}) => {
  await mockTemplateCatalog(page)
  const response = await page.request.get("/api/upberth/applications")
  const {
    applications: [application],
  } = await response.json()
  await page.route("**/api/upberth/templates/grafana/deploy", (route) => {
    const body = route.request().postDataJSON()
    expect(body).toMatchObject({ project_id: "catalog", name: "Grafana" })
    expect(body).not.toHaveProperty("node_id")
    return route.fulfill({
      status: 201,
      json: { application, deployment: null, generated_secrets: {} },
    })
  })

  await page.goto("/applications/catalog")
  await page.getByRole("button", { name: "Actions for Catalog" }).click()
  await page.getByRole("menuitem", { name: "Deploy from Template" }).click()
  await expect(page).toHaveURL(/\/applications\/templates\?project=catalog$/)
  const links = page.getByRole("link", { name: /^(Excalidraw|Grafana)/ })
  await expect(
    page
      .getByRole("region", { name: "Monitoring" })
      .getByRole("link", { name: /^Grafana/ })
  ).toBeVisible()
  await expect(
    page
      .getByRole("region", { name: "Productivity" })
      .getByRole("link", { name: /^Excalidraw/ })
  ).toBeVisible()
  await expect(links.first().locator("img")).toHaveJSProperty("complete", true)
  expect(
    await links
      .first()
      .locator("img")
      .evaluate((image: HTMLImageElement) => image.naturalWidth)
  ).toBeGreaterThan(0)

  await page.getByRole("button", { name: "Monitoring 1" }).click()
  await page.getByRole("textbox", { name: "Search templates" }).fill("alerts")
  const grafanaLink = page.getByRole("link", { name: /^Grafana/ })
  await expect(links).toHaveCount(1)
  const detailHref = await grafanaLink.getAttribute("href")
  await grafanaLink.click()
  await expect(
    page.getByRole("heading", { name: "Grafana", exact: true })
  ).toBeVisible()
  await page.getByRole("link", { name: "Back to templates" }).click()
  await expect(
    page.getByRole("textbox", { name: "Search templates" })
  ).toHaveValue("alerts")
  await expect(
    page.getByRole("button", { name: "Monitoring 1" })
  ).toHaveAttribute("aria-pressed", "true")

  expect(detailHref).toBeTruthy()
  await page.goto(detailHref!)
  await expect(page.getByLabel("Project", { exact: true })).toContainText(
    "Catalog"
  )
  await page.getByRole("button", { name: "Create without deploying" }).click()
  await expect(page).toHaveURL("/applications/catalog/storefront")
})

test("opens a managed service with the engine and project from the template catalog", async ({
  page,
}) => {
  await mockTemplateCatalog(page)
  await page.route("**/api/upberth/services", async (route) => {
    if (route.request().method() !== "POST") return route.fallback()
    expect(route.request().postDataJSON()).toMatchObject({
      name: "assets",
      kind: "seaweedfs",
      project_id: "catalog",
      host_port: 18333,
    })
    await route.fulfill({ status: 201, json: { id: "object-storage" } })
  })

  await page.goto("/applications/templates?project=catalog")
  await page.getByRole("button", { name: "Managed Services 8" }).click()
  const serviceCards = page
    .getByRole("region", { name: "Managed Services" })
    .getByRole("link")
  await expect(serviceCards).toHaveCount(8)
  const logos = serviceCards.locator("img")
  await expect
    .poll(() =>
      logos.evaluateAll(
        (images) =>
          images.filter((image) => (image as HTMLImageElement).naturalWidth > 0)
            .length
      )
    )
    .toBe(8)

  await page.getByRole("textbox", { name: "Search templates" }).fill("seaweed")
  await expect(serviceCards).toHaveCount(1)
  await serviceCards.getByRole("heading", { name: "SeaweedFS S3" }).click()
  await expect(page).toHaveURL(/\/services\?project=catalog&engine=seaweedfs$/)
  await page.reload()

  const dialog = page.getByRole("dialog", { name: "New Managed Service" })
  await expect(
    dialog.getByRole("button", { name: /^SeaweedFS S3/ })
  ).toHaveAttribute("aria-pressed", "true")
  await expect(dialog.getByRole("combobox", { name: "Project" })).toContainText(
    "Catalog"
  )
  await expect(dialog.getByLabel("Host Port")).toHaveValue("18333")
  await dialog.getByLabel("Service Name").fill("assets")
  await dialog.getByRole("button", { name: "Provision Service" }).click()
  await expect(page).toHaveURL("/services")
  await expect(dialog).toHaveCount(0)
})

test("shows stack services and requires domain for inline compose templates", async ({
  page,
}) => {
  await page.route("**/api/upberth/templates", (route) =>
    route.fulfill({
      json: {
        templates: [
          {
            id: "outline-stack",
            name: "Outline Stack",
            category: "Documentation",
            description: "Collaborative team wiki backed by Postgres and Redis.",
            kind: "inline_compose",
            image: "",
            container_port: 3000,
            healthcheck_path: "/_health",
            docs_url: "https://docs.getoutline.com/",
            volumes: [],
            env_vars: [],
            tags: ["wiki", "sso", "confluence"],
            requires_domain: true,
            services: ["outline", "postgres", "redis"],
            compose_yaml: "services:\n  outline:\n    image: outlinewiki/outline:latest\n",
          },
        ],
      },
    })
  )

  await page.goto("/applications/templates?project=catalog")
  await page.getByRole("button", { name: "Stack", exact: true }).click()
  await page.getByRole("textbox", { name: "Search templates" }).fill("confluence")
  const card = page
    .getByRole("region", { name: "Documentation" })
    .getByRole("link", { name: /Outline Stack/ })
  await expect(card).toContainText("Stack")
  await card.click()

  await expect(page.getByText("Compose Stack", { exact: true })).toBeVisible()
  await expect(page.getByText("outline", { exact: true })).toBeVisible()
  await expect(page.getByText("postgres", { exact: true })).toBeVisible()
  await expect(page.getByText("redis", { exact: true })).toBeVisible()
  await page.getByRole("button", { name: "Preview Compose YAML" }).click()
  await expect(page.getByText("outlinewiki/outline:latest")).toBeVisible()
  await expect(page.getByLabel("Domain (required)")).toHaveAttribute(
    "required",
    ""
  )
})
