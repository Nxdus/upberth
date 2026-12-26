import {
  ActivityIcon,
  ArchiveIcon,
  BellIcon,
  BoxIcon,
  DatabaseIcon,
  FolderIcon,
  GlobeIcon,
  HardDriveIcon,
  LayersIcon,
  LayoutDashboardIcon,
  RocketIcon,
  ScrollTextIcon,
  ServerIcon,
  SettingsIcon,
  TerminalIcon,
} from "lucide-react"

import type { ManagedServiceKind } from "@/lib/api-types"

/**
 * Canonical 1-to-1 domain icon registry across Sidebar, Breadcrumbs,
 * Command Palette, Tables, Cards, and Empty states.
 */
export const DOMAIN_ICONS = {
  overview: LayoutDashboardIcon,
  projects: FolderIcon,
  applications: BoxIcon,
  deployments: RocketIcon,
  services: DatabaseIcon,
  nodes: ServerIcon,
  backups: ArchiveIcon,
  observability: ActivityIcon,
  alerts: BellIcon,
  settings: SettingsIcon,
  logs: ScrollTextIcon,
  domains: GlobeIcon,
  terminal: TerminalIcon,
} as const

export function getServiceKindIcon(kind: ManagedServiceKind) {
  if (kind === "postgres") return DatabaseIcon
  if (kind === "redis") return LayersIcon
  return HardDriveIcon
}
