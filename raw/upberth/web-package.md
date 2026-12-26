# Upberth web package manifest

- **Source:** https://github.com/Nxdus/upberth/blob/6c96b18f03fc403358ac1b86c30f776d36fd51fd/apps/web/package.json
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** apps/web/package.json

```json
{
  "name": "web",
  "version": "0.0.1",
  "type": "module",
  "private": true,
  "scripts": {
    "dev": "next dev",
    "build": "next build",
    "start": "next start",
    "lint": "eslint",
    "test:e2e": "playwright test",
    "format": "prettier --write \"**/*.{ts,tsx}\"",
    "typecheck": "tsc --noEmit"
  },
  "dependencies": {
    "@base-ui/react": "^1.9.0",
    "class-variance-authority": "^0.7.1",
    "cn": "^0.5.2",
    "highlight.js": "^11.13.0",
    "lucide-react": "^1.94.0",
    "next": "16.5.1",
    "next-themes": "^0.4.6",
    "qrcode.react": "^4.2.0",
    "react": "19.3.1",
    "react-dom": "19.3.1",
    "recharts": "3.8.0",
    "shadcn": "^4.24.1",
    "tw-animate-css": "^1.5.0"
  },
  "devDependencies": {
    "@playwright/test": "^1.66.1",
    "@tailwindcss/postcss": "^4",
    "@types/bun": "^1.5.0",
    "@types/node": "^20",
    "@types/react": "^19",
    "@types/react-dom": "^19",
    "eslint": "^10",
    "eslint-config-next": "16.5.1",
    "prettier": "^3.10.3",
    "prettier-plugin-tailwindcss": "^0.8.1",
    "tailwindcss": "^4",
    "typescript": "^5"
  }
}
```
