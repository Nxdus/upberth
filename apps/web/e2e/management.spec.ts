import { expect, test } from "@playwright/test"

test("keeps unsaved domain work until the user confirms discarding it", async ({
  page,
}) => {
  await page.goto("/settings/domains")
  const domain = page.getByLabel("Apps domain")
  await expect(domain).toHaveValue("example.test")
  await domain.fill("draft.example.test")
  await page
    .getByRole("navigation", { name: "Settings menu" })
    .getByRole("button", { name: "Team & RBAC" })
    .click()
  const prompt = page.getByRole("alertdialog", {
    name: "Discard unsaved domain changes?",
  })
  await prompt.getByRole("button", { name: "Keep editing" }).click()
  await expect(domain).toHaveValue("draft.example.test")
  await page
    .getByRole("navigation", { name: "Settings menu" })
    .getByRole("button", { name: "Team & RBAC" })
    .click()
  await prompt.getByRole("button", { name: "Discard changes" }).click()
  await expect(page).toHaveURL(/\/settings\/team$/)
  await expect(
    page.getByRole("button", { name: "Invite Member" })
  ).toBeVisible()
})

test("restores onboarding steps through reload and browser history", async ({
  page,
  context,
  baseURL,
}) => {
  await context.addCookies([
    { name: "e2e-scenario", value: "onboarding", url: baseURL },
  ])
  await page.goto("/onboarding?step=github")
  const stepper = page.getByRole("navigation", { name: "Setup steps" })
  await expect(stepper.getByRole("button", { name: /GitHub/ })).toHaveAttribute(
    "aria-current",
    "step"
  )
  await stepper.getByRole("button", { name: /Node/ }).click()
  await expect(page).toHaveURL(/step=node$/)
  await page.goBack()
  await page.reload()
  await expect(stepper.getByRole("button", { name: /GitHub/ })).toHaveAttribute(
    "aria-current",
    "step"
  )
})

test("does not leave domain settings when a sidebar navigation is cancelled", async ({
  page,
}) => {
  await page.goto("/settings/domains")
  const domain = page.getByLabel("Apps domain")
  await expect(domain).toHaveValue("example.test")
  await domain.fill("keep.example.test")
  page.once("dialog", (dialog) => void dialog.dismiss())
  await page.getByRole("link", { name: "Deployments", exact: true }).click()
  await expect(page).toHaveURL(/\/settings\/domains$/)
  await expect(domain).toHaveValue("keep.example.test")
})
