"use client"

import * as React from "react"
import { CopyIcon, ExternalLinkIcon, QrCodeIcon } from "lucide-react"
import { QRCodeSVG } from "qrcode.react"

import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"
import { toast } from "@/components/ui/toast"
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip"

export function RouteQrButton({
  url,
  label = "Route URL",
}: {
  url: string
  label?: string
}) {
  const [open, setOpen] = React.useState(false)

  return (
    <>
      <Tooltip>
        <TooltipTrigger
          render={
            <Button
              type="button"
              size="icon-xs"
              variant="ghost"
              aria-label={`Show QR code for ${label}`}
              onClick={() => setOpen(true)}
            >
              <QrCodeIcon />
            </Button>
          }
        />
        <TooltipContent>QR Code</TooltipContent>
      </Tooltip>

      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="sm:max-w-xs">
          <DialogHeader>
            <DialogTitle>{label}</DialogTitle>
            <DialogDescription>
              Scan with your phone to open this address.
            </DialogDescription>
          </DialogHeader>
          <div className="flex flex-col items-center gap-3 py-2">
            <div className="border bg-white p-3">
              <QRCodeSVG value={url} size={184} level="M" />
            </div>
            <p className="w-full truncate text-center font-mono text-xs text-muted-foreground">
              {url}
            </p>
          </div>
          <DialogFooter className="sm:justify-between">
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() => {
                void navigator.clipboard.writeText(url)
                toast.add({ type: "success", title: "URL copied" })
              }}
            >
              <CopyIcon data-icon="inline-start" />
              Copy
            </Button>
            <Button
              type="button"
              size="sm"
              render={
                <a href={url} target="_blank" rel="noopener noreferrer" />
              }
            >
              <ExternalLinkIcon data-icon="inline-start" />
              Open
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  )
}
