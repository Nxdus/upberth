"use client"

import * as React from "react"

import { Separator } from "@/components/ui/separator"
import { cn } from "@/lib/utils"

function isSafeHttpUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw)
    return parsed.protocol === "https:" || parsed.protocol === "http:"
  } catch {
    return false
  }
}

const INLINE_TOKEN_RE =
  /(`[^`]+`|\[[^\]]+\]\([^)\s]+\)|\*\*[^*]+\*\*|(?<!\*)\*[^*\n]+\*(?!\*)|https?:\/\/[^\s<>]+)/g

function renderInline(text: string, keyPrefix: string): React.ReactNode[] {
  const nodes: React.ReactNode[] = []
  let lastIndex = 0
  let partIndex = 0

  for (const match of text.matchAll(INLINE_TOKEN_RE)) {
    const index = match.index ?? 0
    if (index > lastIndex) {
      nodes.push(text.slice(lastIndex, index))
    }

    const token = match[0]
    const key = `${keyPrefix}-${partIndex++}`

    if (token.startsWith("`") && token.endsWith("`")) {
      nodes.push(
        <code
          key={key}
          className="rounded bg-muted px-1 py-0.5 font-mono text-xs text-foreground"
        >
          {token.slice(1, -1)}
        </code>
      )
    } else if (token.startsWith("[")) {
      const linkMatch = /^\[([^\]]+)\]\(([^)\s]+)\)$/.exec(token)
      if (linkMatch && isSafeHttpUrl(linkMatch[2])) {
        nodes.push(
          <a
            key={key}
            href={linkMatch[2]}
            target="_blank"
            rel="noreferrer"
            className="wrap-break-word text-foreground underline underline-offset-4 hover:text-primary"
          >
            {renderInline(linkMatch[1], key)}
          </a>
        )
      } else {
        nodes.push(token)
      }
    } else if (token.startsWith("**") && token.endsWith("**")) {
      nodes.push(
        <strong key={key} className="font-semibold text-foreground">
          {renderInline(token.slice(2, -2), key)}
        </strong>
      )
    } else if (token.startsWith("*") && token.endsWith("*")) {
      nodes.push(<em key={key}>{renderInline(token.slice(1, -1), key)}</em>)
    } else if (token.startsWith("http://") || token.startsWith("https://")) {
      const trailingMatch = /[.,;:!?)"'\]]+$/.exec(token)
      const trailing = trailingMatch ? trailingMatch[0] : ""
      const url = trailing ? token.slice(0, -trailing.length) : token
      if (isSafeHttpUrl(url)) {
        nodes.push(
          <React.Fragment key={key}>
            <a
              href={url}
              target="_blank"
              rel="noreferrer"
              className="break-all text-foreground underline underline-offset-4 hover:text-primary"
            >
              {url}
            </a>
            {trailing}
          </React.Fragment>
        )
      } else {
        nodes.push(token)
      }
    } else {
      nodes.push(token)
    }

    lastIndex = index + token.length
  }

  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex))
  }

  return nodes
}

type Block =
  | { type: "heading"; level: number; text: string }
  | { type: "code"; text: string }
  | { type: "hr" }
  | { type: "ul"; items: string[] }
  | { type: "ol"; items: string[] }
  | { type: "blockquote"; lines: string[] }
  | { type: "paragraph"; lines: string[] }

function parseBlocks(markdown: string): Block[] {
  const lines = markdown.replace(/\r\n/g, "\n").split("\n")
  const blocks: Block[] = []
  let i = 0

  while (i < lines.length) {
    const line = lines[i]
    const trimmed = line.trim()

    if (!trimmed) {
      i += 1
      continue
    }

    if (trimmed.startsWith("```")) {
      const codeLines: string[] = []
      i += 1
      while (i < lines.length && !lines[i].trim().startsWith("```")) {
        codeLines.push(lines[i])
        i += 1
      }
      if (i < lines.length) i += 1
      blocks.push({ type: "code", text: codeLines.join("\n") })
      continue
    }

    const headingMatch = /^(#{1,4})\s+(.+)$/.exec(trimmed)
    if (headingMatch) {
      blocks.push({
        type: "heading",
        level: headingMatch[1].length,
        text: headingMatch[2].trim(),
      })
      i += 1
      continue
    }

    if (/^([-*_])\1{2,}$/.test(trimmed)) {
      blocks.push({ type: "hr" })
      i += 1
      continue
    }

    if (/^>\s?/.test(trimmed)) {
      const quoteLines: string[] = []
      while (i < lines.length && /^>\s?/.test(lines[i].trim())) {
        quoteLines.push(lines[i].trim().replace(/^>\s?/, ""))
        i += 1
      }
      blocks.push({ type: "blockquote", lines: quoteLines })
      continue
    }

    if (/^[-*+]\s+/.test(trimmed)) {
      const items: string[] = []
      while (i < lines.length && /^[-*+]\s+/.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(/^[-*+]\s+/, ""))
        i += 1
      }
      blocks.push({ type: "ul", items })
      continue
    }

    if (/^\d+\.\s+/.test(trimmed)) {
      const items: string[] = []
      while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(/^\d+\.\s+/, ""))
        i += 1
      }
      blocks.push({ type: "ol", items })
      continue
    }

    const paragraphLines: string[] = []
    while (i < lines.length) {
      const current = lines[i].trim()
      if (
        !current ||
        current.startsWith("```") ||
        /^(#{1,4})\s+/.test(current) ||
        /^([-*_])\1{2,}$/.test(current) ||
        /^>\s?/.test(current) ||
        /^[-*+]\s+/.test(current) ||
        /^\d+\.\s+/.test(current)
      ) {
        break
      }
      paragraphLines.push(current)
      i += 1
    }
    blocks.push({ type: "paragraph", lines: paragraphLines })
  }

  return blocks
}

export function ReleaseNotesMarkdown({
  content,
  className,
}: {
  content: string
  className?: string
}) {
  const blocks = React.useMemo(() => parseBlocks(content), [content])

  return (
    <div
      className={cn(
        "flex flex-col gap-3 text-sm leading-relaxed text-muted-foreground",
        className
      )}
    >
      {blocks.map((block, idx) => {
        const key = `block-${idx}`
        switch (block.type) {
          case "heading": {
            const Tag = block.level <= 2 ? "h3" : "h4"
            return (
              <Tag
                key={key}
                className={cn(
                  "font-semibold tracking-tight text-foreground",
                  block.level === 1 && "text-base",
                  block.level === 2 && "text-sm",
                  block.level >= 3 && "text-sm"
                )}
              >
                {renderInline(block.text, key)}
              </Tag>
            )
          }
          case "code":
            return (
              <pre
                key={key}
                className="overflow-x-auto rounded-md bg-muted p-3 font-mono text-xs leading-relaxed text-foreground"
              >
                <code>{block.text}</code>
              </pre>
            )
          case "hr":
            return <Separator key={key} />
          case "blockquote":
            return (
              <blockquote
                key={key}
                className="border-l-2 border-border pl-3 text-muted-foreground"
              >
                {block.lines.map((line, lineIdx) => (
                  <p key={`${key}-${lineIdx}`}>
                    {renderInline(line, `${key}-${lineIdx}`)}
                  </p>
                ))}
              </blockquote>
            )
          case "ul":
            return (
              <ul key={key} className="flex list-disc flex-col gap-1.5 pl-5">
                {block.items.map((item, itemIdx) => (
                  <li key={`${key}-${itemIdx}`}>
                    {renderInline(item, `${key}-${itemIdx}`)}
                  </li>
                ))}
              </ul>
            )
          case "ol":
            return (
              <ol key={key} className="flex list-decimal flex-col gap-1.5 pl-5">
                {block.items.map((item, itemIdx) => (
                  <li key={`${key}-${itemIdx}`}>
                    {renderInline(item, `${key}-${itemIdx}`)}
                  </li>
                ))}
              </ol>
            )
          case "paragraph":
            return (
              <p key={key}>
                {block.lines.map((line, lineIdx) => (
                  <React.Fragment key={`${key}-${lineIdx}`}>
                    {lineIdx > 0 && <br />}
                    {renderInline(line, `${key}-${lineIdx}`)}
                  </React.Fragment>
                ))}
              </p>
            )
        }
      })}
    </div>
  )
}
