import * as React from "react"

export function UpberthLogo({
  className,
  ...props
}: React.ComponentProps<"svg">) {
  return (
    <svg
      viewBox="0 0 512 512"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      aria-hidden="true"
      className={className}
      {...props}
    >
      <path
        d="M84.4311 402.658C-17.7889 305.366 84.4311 41 84.4311 41C84.4311 41 133.212 254.899 253.078 253.814C372.212 252.736 427.569 41 427.569 41C427.569 41 529.789 305.366 427.569 402.658C330.43 495.114 181.57 495.114 84.4311 402.658Z"
        fill="currentColor"
      />
    </svg>
  )
}
