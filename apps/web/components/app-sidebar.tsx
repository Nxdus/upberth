"use client"

import * as React from "react"
import Link from "next/link"
import {
  CheckIcon,
  ChevronsUpDownIcon,
  LogOutIcon,
  MoonIcon,
  PlusIcon,
  RocketIcon,
  SettingsIcon,
  SunIcon,
} from "lucide-react"
import { useTheme } from "next-themes"

import { Avatar, AvatarFallback } from "@/components/ui/avatar"
import { Badge } from "@/components/ui/badge"
import { UpberthLogo } from "@/components/upberth-logo"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarRail,
  useSidebar,
} from "@/components/ui/sidebar"
import { DOMAIN_ICONS } from "@/lib/icons"
import type { AuthState, WorkspaceSummary } from "@/lib/api-types"

export type NavSection =
  | "overview"
  | "applications"
  | "deployments"
  | "nodes"
  | "services"
  | "backups"
  | "observability"
  | "alerts"
  | "settings"

export const NAV_SECTION_LABELS: Record<NavSection, string> = {
  overview: "Overview",
  applications: "Projects",
  deployments: "Deployments",
  nodes: "Nodes",
  services: "Services",
  backups: "Backups",
  observability: "Observability",
  alerts: "Alerts",
  settings: "Settings",
}

export const NAV_SECTION_HREFS: Record<NavSection, string> = {
  overview: "/",
  applications: "/applications",
  deployments: "/deployments",
  nodes: "/nodes",
  services: "/services",
  backups: "/backups",
  observability: "/observability",
  alerts: "/alerts",
  settings: "/settings",
}

const NAV_GROUPS: { label?: string; sections: NavSection[] }[] = [
  { sections: ["overview"] },
  { label: "Workspace", sections: ["applications", "deployments", "services"] },
  { label: "Infrastructure", sections: ["nodes", "backups"] },
  { label: "Monitoring", sections: ["observability", "alerts"] },
  { sections: ["settings"] },
]

const NAV_ICONS: Record<NavSection, React.ComponentType> = {
  overview: DOMAIN_ICONS.overview,
  applications: DOMAIN_ICONS.projects,
  deployments: DOMAIN_ICONS.deployments,
  nodes: DOMAIN_ICONS.nodes,
  services: DOMAIN_ICONS.services,
  backups: DOMAIN_ICONS.backups,
  observability: DOMAIN_ICONS.observability,
  alerts: DOMAIN_ICONS.alerts,
  settings: DOMAIN_ICONS.settings,
}

function getInitials(value: string): string {
  const cleaned = value.trim()
  if (!cleaned) return "UB"
  const parts = cleaned.split(/[\s@._-]+/).filter(Boolean)
  if (parts.length >= 2) {
    return `${parts[0][0]}${parts[1][0]}`.toUpperCase()
  }
  return cleaned.slice(0, 2).toUpperCase()
}

export function AppSidebar({
  activeSection,
  onSelectSection,
  auth,
  workspaces,
  onSwitchWorkspace,
  onOpenNewWorkspace,
  onOpenOnboarding,
  onLogout,
  hasUpdate,
}: {
  activeSection: NavSection
  onSelectSection: (section: NavSection) => void
  auth: AuthState
  workspaces: WorkspaceSummary[]
  onSwitchWorkspace: (workspaceId: string) => void
  onOpenNewWorkspace: () => void
  onOpenOnboarding?: () => void
  onLogout: () => void
  hasUpdate?: boolean
}) {
  const { isMobile, setOpenMobile } = useSidebar()
  const { resolvedTheme, setTheme } = useTheme()

  const activeWorkspaceName = auth.workspace?.name ?? "Personal"
  const activeRole = auth.workspace?.role ?? "owner"
  const userEmail = auth.user?.email ?? ""
  const userName = auth.user?.display_name || userEmail

  function closeMobileSidebar() {
    if (isMobile) {
      setOpenMobile(false)
    }
  }

  return (
    <Sidebar collapsible="icon">
      <SidebarHeader>
        <SidebarMenu>
          <SidebarMenuItem>
            <DropdownMenu>
              <DropdownMenuTrigger
                render={
                  <SidebarMenuButton
                    size="lg"
                    tooltip={activeWorkspaceName}
                    className="data-open:bg-sidebar-accent data-open:text-sidebar-accent-foreground"
                  />
                }
              >
                <div className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-sidebar-primary text-sidebar-primary-foreground">
                  <UpberthLogo className="size-4" />
                </div>
                <div className="grid flex-1 text-left text-xs leading-tight">
                  <span className="truncate font-semibold">
                    {activeWorkspaceName}
                  </span>
                  <span className="truncate text-muted-foreground">
                    Upberth ({activeRole})
                  </span>
                </div>
                <ChevronsUpDownIcon className="ml-auto" />
              </DropdownMenuTrigger>
              <DropdownMenuContent
                className="min-w-56"
                align="start"
                side={isMobile ? "bottom" : "right"}
                sideOffset={4}
              >
                <DropdownMenuGroup>
                  <DropdownMenuLabel>Workspaces</DropdownMenuLabel>
                  {workspaces.length > 0 ? (
                    workspaces.map((ws) => (
                      <DropdownMenuItem
                        key={ws.id}
                        onClick={() => {
                          if (ws.id !== auth.workspace?.id) {
                            onSwitchWorkspace(ws.id)
                          }
                        }}
                      >
                        <div className="flex size-5 shrink-0 items-center justify-center rounded-sm border text-xs font-medium">
                          {getInitials(ws.name)}
                        </div>
                        <div className="flex flex-1 flex-col truncate">
                          <span className="truncate font-medium">
                            {ws.name}
                          </span>
                          <span className="text-xs text-muted-foreground">
                            {ws.role}
                          </span>
                        </div>
                        {ws.id === auth.workspace?.id && (
                          <CheckIcon className="ml-auto" />
                        )}
                      </DropdownMenuItem>
                    ))
                  ) : (
                    <DropdownMenuItem disabled>
                      {activeWorkspaceName}
                    </DropdownMenuItem>
                  )}
                </DropdownMenuGroup>
                <DropdownMenuSeparator />
                <DropdownMenuGroup>
                  <DropdownMenuItem onClick={onOpenNewWorkspace}>
                    <PlusIcon />
                    <span>Create Workspace</span>
                  </DropdownMenuItem>
                </DropdownMenuGroup>
              </DropdownMenuContent>
            </DropdownMenu>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarHeader>

      <SidebarContent>
        {NAV_GROUPS.map(({ label, sections }, index) => (
          <SidebarGroup key={label ?? index}>
            {label && <SidebarGroupLabel>{label}</SidebarGroupLabel>}
            <SidebarGroupContent>
              <SidebarMenu>
                {sections.map((section) => {
                  const Icon = NAV_ICONS[section]
                  const title = NAV_SECTION_LABELS[section]
                  const showUpdate = section === "settings" && hasUpdate
                  return (
                    <SidebarMenuItem key={section}>
                      <SidebarMenuButton
                        isActive={activeSection === section}
                        tooltip={
                          showUpdate ? "Settings (Update available)" : title
                        }
                        render={
                          <Link
                            href={NAV_SECTION_HREFS[section]}
                            aria-current={
                              activeSection === section ? "page" : undefined
                            }
                          />
                        }
                        onClick={closeMobileSidebar}
                      >
                        <Icon />
                        <span>{title}</span>
                        {showUpdate && (
                          <Badge
                            variant="secondary"
                            className="ml-auto group-data-[collapsible=icon]:hidden"
                          >
                            Update
                          </Badge>
                        )}
                      </SidebarMenuButton>
                    </SidebarMenuItem>
                  )
                })}
              </SidebarMenu>
            </SidebarGroupContent>
          </SidebarGroup>
        ))}
      </SidebarContent>

      <SidebarFooter>
        <SidebarMenu>
          <SidebarMenuItem>
            <DropdownMenu>
              <DropdownMenuTrigger
                render={
                  <SidebarMenuButton
                    size="lg"
                    tooltip={userEmail}
                    className="data-open:bg-sidebar-accent data-open:text-sidebar-accent-foreground"
                  />
                }
              >
                <Avatar>
                  <AvatarFallback>{getInitials(userName)}</AvatarFallback>
                </Avatar>
                <div className="grid flex-1 text-left text-xs leading-tight">
                  <span className="truncate font-medium">{userName}</span>
                  <span className="truncate text-muted-foreground">
                    {userEmail}
                  </span>
                </div>
                <ChevronsUpDownIcon className="ml-auto" />
              </DropdownMenuTrigger>
              <DropdownMenuContent
                className="min-w-56"
                side={isMobile ? "bottom" : "right"}
                align="end"
                sideOffset={4}
              >
                <DropdownMenuGroup>
                  <DropdownMenuLabel className="font-normal">
                    <div className="flex flex-col gap-0.5">
                      <span className="truncate font-medium text-foreground">
                        {userName}
                      </span>
                      <span className="truncate text-muted-foreground">
                        {userEmail}
                      </span>
                    </div>
                  </DropdownMenuLabel>
                </DropdownMenuGroup>
                <DropdownMenuSeparator />
                <DropdownMenuGroup>
                  <DropdownMenuItem
                    onClick={() =>
                      setTheme(resolvedTheme === "dark" ? "light" : "dark")
                    }
                  >
                    {resolvedTheme === "dark" ? <SunIcon /> : <MoonIcon />}
                    <span>
                      Switch to {resolvedTheme === "dark" ? "Light" : "Dark"}{" "}
                      mode
                    </span>
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    onClick={() => {
                      onSelectSection("settings")
                      closeMobileSidebar()
                    }}
                  >
                    <SettingsIcon />
                    <span>Workspace Settings</span>
                  </DropdownMenuItem>
                  {onOpenOnboarding && (
                    <DropdownMenuItem
                      onClick={() => {
                        onOpenOnboarding()
                        closeMobileSidebar()
                      }}
                    >
                      <RocketIcon />
                      <span>Setup Wizard</span>
                    </DropdownMenuItem>
                  )}
                </DropdownMenuGroup>
                <DropdownMenuSeparator />
                <DropdownMenuGroup>
                  <DropdownMenuItem variant="destructive" onClick={onLogout}>
                    <LogOutIcon />
                    <span>Sign out</span>
                  </DropdownMenuItem>
                </DropdownMenuGroup>
              </DropdownMenuContent>
            </DropdownMenu>
          </SidebarMenuItem>
        </SidebarMenu>
      </SidebarFooter>

      <SidebarRail />
    </Sidebar>
  )
}
