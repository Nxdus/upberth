"use client"

import * as React from "react"
import { SearchIcon } from "lucide-react"

import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { cn } from "@/lib/utils"

export interface SearchDestination {
  href: string
  name: string
  category: string
  context?: string
}

export function CommandPalette({
  destinations,
  onNavigate,
}: {
  destinations: SearchDestination[]
  onNavigate: (href: string) => boolean
}) {
  const [open, setOpen] = React.useState(false)
  const [query, setQuery] = React.useState("")
  const [active, setActive] = React.useState(0)
  const input = React.useRef<HTMLInputElement>(null)
  const trigger = React.useRef<HTMLButtonElement>(null)
  const listId = React.useId()
  const terms = query.trim().toLowerCase().split(/\s+/).filter(Boolean)
  const matches = destinations
    .filter((item) => {
      const text = [item.name, item.category, item.context]
        .join(" ")
        .toLowerCase()
      return terms.every((term) => text.includes(term))
    })
    .slice(0, 30)
  const activeIndex = Math.min(active, Math.max(0, matches.length - 1))
  const optionId = (index: number) => `${listId}-${index}`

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

  function openDestination(item: SearchDestination) {
    if (!onNavigate(item.href)) return
    setOpen(false)
    setQuery("")
    setActive(0)
  }

  function handleKeys(event: React.KeyboardEvent<HTMLInputElement>) {
    if (event.nativeEvent.isComposing || matches.length === 0) return
    if (event.key === "Enter") {
      event.preventDefault()
      openDestination(matches[activeIndex])
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault()
      const offset = event.key === "ArrowDown" ? 1 : -1
      const next = (activeIndex + offset + matches.length) % matches.length
      setActive(next)
      document
        .getElementById(optionId(next))
        ?.scrollIntoView({ block: "nearest" })
    }
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        setOpen(next)
        if (!next) {
          setQuery("")
          setActive(0)
        }
      }}
    >
      <DialogTrigger
        render={
          <Button
            ref={trigger}
            size="sm"
            variant="outline"
            aria-label="Search workspace"
            aria-keyshortcuts="Control+K Meta+K"
          />
        }
      >
        <SearchIcon data-icon="inline-start" aria-hidden="true" />
        <span className="hidden sm:inline">Search</span>
      </DialogTrigger>
      <DialogContent
        initialFocus={input}
        finalFocus={trigger}
        className="min-w-0 sm:max-w-xl"
      >
        <DialogHeader>
          <DialogTitle>Search workspace</DialogTitle>
          <DialogDescription>
            Find pages, projects, applications, nodes and services in this
            workspace.
          </DialogDescription>
        </DialogHeader>
        <Input
          ref={input}
          aria-label="Search pages and resources"
          role="combobox"
          aria-autocomplete="list"
          aria-expanded={matches.length > 0}
          aria-controls={listId}
          aria-activedescendant={
            matches.length ? optionId(activeIndex) : undefined
          }
          placeholder="Search by name or type"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value)
            setActive(0)
          }}
          onKeyDown={handleKeys}
        />
        <ul
          id={listId}
          role="listbox"
          aria-label="Search results"
          className="max-h-64 overflow-y-auto"
        >
          {matches.map((item, index) => (
            <li key={item.href} role="presentation">
              <button
                type="button"
                role="option"
                id={optionId(index)}
                aria-selected={index === activeIndex}
                tabIndex={-1}
                onMouseEnter={() => setActive(index)}
                onClick={() => openDestination(item)}
                className={cn(
                  "flex min-h-11 w-full items-center justify-between gap-3 px-3 py-2 text-left text-sm focus-visible:outline-2 focus-visible:outline-ring active:bg-muted disabled:opacity-50",
                  index === activeIndex && "bg-accent text-accent-foreground"
                )}
              >
                <span className="min-w-0 truncate">{item.name}</span>
                <span className="min-w-0 truncate text-xs text-muted-foreground">
                  {item.context
                    ? `${item.category} / ${item.context}`
                    : item.category}
                </span>
              </button>
            </li>
          ))}
        </ul>
        {matches.length === 0 && (
          <p role="status" className="text-sm text-muted-foreground">
            No matches. Try another name or resource type.
          </p>
        )}
      </DialogContent>
    </Dialog>
  )
}
