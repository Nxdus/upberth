# Upberth Dashboard Redesign — Pure Shadcn `base-vega` & Minimal UX

**Date:** 2026-12-26
**Scope:** Full `apps/web` dashboard (`Shell`, `Sidebar`, `Topbar`, `Command Palette`, `Overview`, `Projects & Applications`, `App Detail`, `Create Application`, `Deployments`, `Services`, `Nodes`, `Backups`, `Observability`, `Alerts`, `Settings`, `Onboarding`, `Auth`)

## Goals
1. **Pure Shadcn `base-vega` (Neutral):** Switch from `base-lyra` (`rounded-none`, monospace headings) to official Shadcn `base-vega` (clean classic Shadcn, balanced rounding, airy spacing, zero unnecessary custom CSS overrides).
2. **Minimal & Clean Aesthetic:** Sans-serif (`Inter`) across all UI text and headings (remove `JetBrains_Mono` / `font-heading`); reserve `Geist_Mono` (`font-mono`) strictly for code, logs, env vars, commit SHAs, ports, and CLI snippets. Shadcn Neutral palette + subtle semantic status indicators (`--status-success`, `--status-warning`, `--destructive`) for immediate ops scannability.
3. **Strict Component Discipline:** Zero raw `<textarea>`, native checkbox/range `<input>`, raw `<label>`, raw `<details>`, raw `<button>` segmented toggles, hand-rolled listbox Command Palette, or raw `border bg-card` / `bg-muted/40` fake cards. Install and use official Shadcn `command`, `textarea`, `checkbox`, `toggle-group`, `radio-group`, `slider`, `kbd`, `popover`, `collapsible`.
4. **Strict Button Size & Icon Consistency:**
   - **2-tier button scale:** `default` (`h-9` / `size-9`) for PageHeader, Form/Dialog/Sheet footers, Empty states, Auth/Onboarding; `sm` (`h-8` / `size-8`) for Topbar, CardHeader actions, Alert actions, Filter bars, Table row actions (`variant="ghost" size="icon-sm"`). Avoid random `xs`/`lg`.
   - **Icons:** Zero manual `size-*` / `mr-*` on icons inside Shadcn primitives; always use `data-icon="inline-start"` / `data-icon="inline-end"` inside `Button` and `<Spinner data-icon="inline-start" />` for pending states. Canonical 1-to-1 domain icon registry (`lib/icons.ts`): Overview=`LayoutDashboardIcon`, Projects=`FolderIcon`, Applications=`BoxIcon`, Deployments=`RocketIcon`, Services=`DatabaseIcon`, Nodes=`ServerIcon`, Backups=`ArchiveIcon`, Observability=`ActivityIcon`, Alerts=`BellIcon`, Settings=`SettingsIcon`, Logs=`ScrollTextIcon`, Domains=`GlobeIcon`, Terminal=`TerminalIcon`. Keep `TabsTrigger` and secondary form buttons text-only.
5. **Effortless UX & Information Architecture:**
   - Keep 4 clean Sidebar groups with distinct icons + replace custom Command Palette with official Shadcn `CommandDialog` (`⌘K` with `Kbd` hint & Quick Actions).
   - Eliminate Double-Sidebar on Projects, Nodes, and Services (Projects list → Project detail with Breadcrumb/`⌘K` switching; Node & Service detail use horizontal Shadcn `Tabs`). Keep Vercel/GitHub-style left vertical nav on Settings (8 sections) using Shadcn `Button` (`ghost`/`secondary`) + mobile `Select`.
   - Max 1 Primary CTA + 1 Secondary/DropdownMenu per `PageHeader`.
   - Overview: 4 airy clickable KPI `Card`s + non-duplicative alert banner when needed + `Recent Deployments` `Table` with 1-click Deployment `Sheet`.
   - Remove hand-rolled CSS `ProjectCanvas`; surface linked services via `Badge`s / column in Projects and in App Detail. Fix `"asc"` Select label bug.
   - Decompose 4,911-line `app-detail-panel.tsx` into modular components with 6 clean top-level tabs (`Overview`, `Deployments`, `Logs`, `Environment`, `Domains`, `Settings`) — no tabs-inside-tabs.
   - Unified Deployment `Sheet` (live SSE Build Logs, status, quick Rollback/Redeploy, "Open full page" link) accessible in 1 click from Overview, `/deployments`, and App Detail.
   - Strictly separate `Observability` (`Metrics`, `Uptime`) from `Alerts` (`Active`, `Resolved`, `Rules`, `Channels`).
   - Preserve all URL routes, query parameters (`?tab=`, `?deployment=`, `?create_app=1`, `?create_project=1`), and backend API contracts; update Playwright E2E specs to reflect the improved UX.
