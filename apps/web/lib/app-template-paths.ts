export const APP_TEMPLATES_PATH = "/applications/templates"

export function appTemplatesHref(projectId?: string | null) {
  return projectId
    ? `${APP_TEMPLATES_PATH}?project=${encodeURIComponent(projectId)}`
    : APP_TEMPLATES_PATH
}
