"use client"

import * as React from "react"
import { SearchIcon } from "lucide-react"

import { Button } from "@/components/ui/button"
import {
  Command,
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandSeparator,
} from "@/components/ui/command"
import { Kbd } from "@/components/ui/kbd"
import { DOMAIN_ICONS } from "@/lib/icons"

export interface SearchDestination {
  href: string
  name: string
  category: string
  context?: string
}

export interface CommandAction {
  id: string
  label: string
  keywords?: string
  icon?: React.ComponentType
  onSelect: () => void
}

function getCategoryIcon(category: string): React.ComponentType {
  switch (category) {
    case "Project":
      return DOMAIN_ICONS.projects
    case "Application":
      return DOMAIN_ICONS.applications
    case "Node":
      return DOMAIN_ICONS.nodes
    case "Service":
      return DOMAIN_ICONS.services
    default:
      return DOMAIN_ICONS.overview
  }
}

export function CommandPalette({
  destinations,
  actions = [],
  onNavigate,
}: {
  destinations: SearchDestination[]
  actions?: CommandAction[]
  onNavigate: (href: string) => boolean
}) {
  const [open, setOpen] = React.useState(false)
  const trigger = React.useRef<HTMLButtonElement>(null)

  React.useEffect(() => {
    function showSearch(event: KeyboardEvent) {
      if (
        !(event.ctrlKey || event.metaKey) ||
        event.altKey ||
        event.shiftKey ||
        event.repeat ||
        event.isComposing ||
        event.key.toLowerCase() !== "k"
      )
        return
      const target = event.target
      if (
        target instanceof Element &&
        target.closest(
          "input, textarea, select, [contenteditable]:not([contenteditable=false]), [role=dialog], [role=alertdialog]"
        )
      )
        return
      event.preventDefault()
      setOpen(true)
    }
    window.addEventListener("keydown", showSearch)
    return () => window.removeEventListener("keydown", showSearch)
  }, [])

  const grouped = React.useMemo(() => {
    const map = new Map<string, SearchDestination[]>()
    for (const item of destinations) {
      const list = map.get(item.category) ?? []
      list.push(item)
      map.set(item.category, list)
    }
    return Array.from(map.entries())
  }, [destinations])

  function handleSelectDestination(href: string) {
    if (!onNavigate(href)) return
    setOpen(false)
  }

  return (
    <>
      <Button
        ref={trigger}
        size="sm"
        variant="outline"
        aria-label="Search workspace"
        aria-keyshortcuts="Control+K Meta+K"
        onClick={() => setOpen(true)}
        className="w-8 justify-center px-0 font-normal text-muted-foreground has-data-[icon=inline-start]:pl-0 hover:text-foreground sm:w-56 sm:justify-start sm:gap-2 sm:px-2.5 sm:has-data-[icon=inline-start]:pl-2.5 lg:w-64"
      >
        <SearchIcon data-icon="inline-start" aria-hidden="true" />
        <span className="hidden sm:inline">Search...</span>
        <Kbd className="ml-auto hidden sm:inline-flex">⌘K</Kbd>
      </Button>

      <CommandDialog
        open={open}
        onOpenChange={setOpen}
        title="Search workspace"
        description="Find pages, projects, applications, nodes and services in this workspace."
        finalFocus={trigger}
      >
        <Command>
          <CommandInput
            aria-label="Search pages and resources"
            placeholder="Search pages, resources, or actions..."
          />
          <CommandList>
            <CommandEmpty>
              No matches. Try another name or resource type.
            </CommandEmpty>

            {actions.length > 0 && (
              <>
                <CommandGroup heading="Quick Actions">
                  {actions.map((action) => {
                    const Icon = action.icon
                    return (
                      <CommandItem
                        key={action.id}
                        value={`${action.label} ${action.keywords ?? ""}`}
                        onSelect={() => {
                          setOpen(false)
                          action.onSelect()
                        }}
                      >
                        {Icon && <Icon />}
                        <span>{action.label}</span>
                      </CommandItem>
                    )
                  })}
                </CommandGroup>
                <CommandSeparator />
              </>
            )}

            {grouped.map(([category, items]) => {
              const Icon = getCategoryIcon(category)
              return (
                <CommandGroup key={category} heading={category}>
                  {items.map((item) => (
                    <CommandItem
                      key={item.href}
                      value={`${item.name} ${item.category} ${item.context ?? ""}`}
                      onSelect={() => handleSelectDestination(item.href)}
                    >
                      <Icon />
                      <span className="min-w-0 flex-1 truncate">
                        {item.name}
                      </span>
                      {item.context && (
                        <span className="shrink-0 text-xs text-muted-foreground">
                          {item.context}
                        </span>
                      )}
                    </CommandItem>
                  ))}
                </CommandGroup>
              )
            })}
          </CommandList>
        </Command>
      </CommandDialog>
    </>
  )
}
