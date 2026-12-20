import type { NextConfig } from "next"

const nextConfig: NextConfig = {
  async rewrites() {
    return [
      {
        source: "/api/v1/webhooks/github-app/:connectionId",
        destination: "/api/upberth/webhooks/github-app/:connectionId",
      },
    ]
  },
}

export default nextConfig
