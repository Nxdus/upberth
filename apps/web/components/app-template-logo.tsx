"use client"

import { useState } from "react"
import Image from "next/image"
import { LayoutTemplateIcon } from "lucide-react"

const logoSizes = {
  compact: { frame: "size-8 rounded-lg", image: 22 },
  default: { frame: "size-12 rounded-xl", image: 32 },
  large: { frame: "size-16 rounded-xl", image: 48 },
}

export function AppTemplateLogo({
  templateId,
  size = "default",
}: {
  templateId: string
  size?: keyof typeof logoSizes
}) {
  const [failedTemplate, setFailedTemplate] = useState<string | null>(null)
  const { frame, image } = logoSizes[size]

  return (
    <span
      aria-hidden="true"
      className={`grid shrink-0 place-items-center border border-black/8 bg-[#f8f9fb] dark:border-white/10 ${frame}`}
    >
      {failedTemplate === templateId ? (
        <LayoutTemplateIcon className="size-4 text-slate-500" />
      ) : (
        <Image
          src={`/template-logos/${encodeURIComponent(templateId)}.webp`}
          alt=""
          width={image}
          height={image}
          unoptimized
          onError={() => setFailedTemplate(templateId)}
        />
      )}
    </span>
  )
}
