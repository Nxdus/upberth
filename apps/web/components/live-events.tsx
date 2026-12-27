"use client"

import * as React from "react"

export type LiveEventTopic =
  | "all"
  | "nodes"
  | "services"
  | "applications"
  | "deployments"
  | "containers"
  | "backups"
  | "cron_jobs"
  | "alerts"
  | "uptime"
  | "routes"
  | "cleanup"
  | "system_updates"
  | "sidecars"
  | "settings"
  | "overview"

export interface LiveStateEvent {
  topic: LiveEventTopic
  workspace_id?: string
  node_id?: string
  resource_id?: string
  at?: string
}

type ListenerEntry = {
  topics: Set<LiveEventTopic>
  notify: (event: LiveStateEvent) => void
}

interface LiveEventsContextValue {
  subscribe: (
    topics: readonly LiveEventTopic[],
    notify: (event: LiveStateEvent) => void
  ) => () => void
  connected: boolean
}

const LiveEventsContext = React.createContext<LiveEventsContextValue | null>(
  null
)

/**
 * Maintains a single shared SSE connection (`/api/upberth/events/stream`) per
 * browser tab. Pauses while `document.hidden` is true, and emits an `"all"`
 * invalidation whenever the tab returns to the foreground or the stream
 * reconnects after a drop.
 */
export function LiveEventsProvider({
  enabled,
  workspaceId,
  children,
}: {
  enabled: boolean
  workspaceId?: string
  children: React.ReactNode
}) {
  const listenersRef = React.useRef<Set<ListenerEntry>>(new Set())
  const [connected, setConnected] = React.useState(false)

  const dispatch = React.useCallback((event: LiveStateEvent) => {
    for (const entry of listenersRef.current) {
      if (event.topic === "all" || entry.topics.has(event.topic)) {
        entry.notify(event)
      }
    }
  }, [])

  const subscribe = React.useCallback(
    (
      topics: readonly LiveEventTopic[],
      notify: (event: LiveStateEvent) => void
    ) => {
      const entry: ListenerEntry = {
        topics: new Set(topics),
        notify,
      }
      listenersRef.current.add(entry)
      return () => {
        listenersRef.current.delete(entry)
      }
    },
    []
  )

  React.useEffect(() => {
    if (!enabled || typeof window === "undefined") {
      return
    }

    let source: EventSource | null = null
    let closedByVisibility = false
    let hasConnectedOnce = false
    let disposed = false

    const openStream = () => {
      if (disposed || document.hidden || source) return
      const es = new EventSource("/api/upberth/events/stream")
      source = es

      es.onopen = () => {
        if (disposed) {
          es.close()
          return
        }
        setConnected(true)
        if (hasConnectedOnce || closedByVisibility) {
          closedByVisibility = false
          dispatch({
            topic: "all",
            workspace_id: workspaceId,
            at: new Date().toISOString(),
          })
        }
        hasConnectedOnce = true
      }

      es.addEventListener("state_changed", (raw: MessageEvent<string>) => {
        if (disposed || document.hidden) return
        try {
          const parsed = JSON.parse(raw.data) as LiveStateEvent
          if (parsed && typeof parsed.topic === "string") {
            dispatch(parsed)
          }
        } catch {
          // Ignore malformed keep-alive or event payloads
        }
      })

      es.onerror = () => {
        setConnected(false)
        // EventSource automatically reconnects while open; if closed by browser, reopen on next visibility change.
        if (es.readyState === EventSource.CLOSED && source === es) {
          source = null
        }
      }
    }

    const closeStream = () => {
      if (source) {
        source.close()
        source = null
      }
      setConnected(false)
    }

    const handleVisibilityChange = () => {
      if (document.hidden) {
        closedByVisibility = true
        closeStream()
      } else {
        openStream()
        dispatch({
          topic: "all",
          workspace_id: workspaceId,
          at: new Date().toISOString(),
        })
      }
    }

    const handleFocus = () => {
      if (document.hidden) return
      if (!source) openStream()
    }

    openStream()
    document.addEventListener("visibilitychange", handleVisibilityChange)
    window.addEventListener("focus", handleFocus)

    return () => {
      disposed = true
      document.removeEventListener("visibilitychange", handleVisibilityChange)
      window.removeEventListener("focus", handleFocus)
      closeStream()
    }
  }, [dispatch, enabled, workspaceId])

  const value = React.useMemo<LiveEventsContextValue>(
    () => ({ subscribe, connected: enabled && connected }),
    [connected, enabled, subscribe]
  )

  return (
    <LiveEventsContext.Provider value={value}>
      {children}
    </LiveEventsContext.Provider>
  )
}

/**
 * Subscribes a view/panel to live SSE invalidation events with built-in
 * debouncing and tab-visibility awareness. For RPC-only panels that don't
 * persist state in the DB, pass `fallbackIntervalMs` to keep a slow safety
 * refresh while the view is active and the tab is visible.
 */
export function useLiveInvalidation(
  topics: readonly LiveEventTopic[],
  callback: (event: LiveStateEvent) => void,
  options?: {
    enabled?: boolean
    debounceMs?: number
    fallbackIntervalMs?: number
  }
) {
  const ctx = React.useContext(LiveEventsContext)
  const enabled = options?.enabled ?? true
  const debounceMs = options?.debounceMs ?? 250
  const fallbackIntervalMs = options?.fallbackIntervalMs
  const callbackRef = React.useRef(callback)
  const topicsKey = topics.join(",")

  React.useEffect(() => {
    callbackRef.current = callback
  }, [callback])

  React.useEffect(() => {
    if (!enabled || !ctx) return
    const topicList = topicsKey
      .split(",")
      .filter(Boolean) as LiveEventTopic[]
    if (topicList.length === 0) return

    let timer: number | null = null
    let pendingEvent: LiveStateEvent | null = null

    const unsubscribe = ctx.subscribe(topicList, (event) => {
      pendingEvent = event
      if (timer !== null) return
      timer = window.setTimeout(() => {
        timer = null
        const ev = pendingEvent ?? event
        pendingEvent = null
        if (!document.hidden) {
          callbackRef.current(ev)
        }
      }, debounceMs)
    })

    return () => {
      unsubscribe()
      if (timer !== null) window.clearTimeout(timer)
    }
  }, [ctx, debounceMs, enabled, topicsKey])

  React.useEffect(() => {
    if (!enabled || !fallbackIntervalMs || fallbackIntervalMs <= 0) return
    if (typeof window === "undefined") return

    const timer = window.setInterval(() => {
      if (!document.hidden) {
        callbackRef.current({
          topic: "all",
          at: new Date().toISOString(),
        })
      }
    }, fallbackIntervalMs)

    return () => window.clearInterval(timer)
  }, [enabled, fallbackIntervalMs])
}

export function useLiveEventsConnected(): boolean {
  const ctx = React.useContext(LiveEventsContext)
  return ctx?.connected ?? false
}
