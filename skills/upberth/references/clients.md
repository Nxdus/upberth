# Connecting AI Agents to Upberth MCP

Replace `https://upberth.example.com` with your Upberth Head `UPBERTH_PUBLIC_URL`, and `ub_pat_...` with a Personal Access Token created under **Settings → API Keys** (or use OAuth 2.1 browser sign-in where supported).

## Claude Code

**With API Key (PAT):**
```bash
claude mcp add --transport http upberth https://upberth.example.com/mcp \
  --header "Authorization: Bearer ub_pat_..."
```

**With OAuth 2.1 (browser sign-in):**
```bash
claude mcp add --transport http upberth https://upberth.example.com/mcp
```

## OpenAI Codex

Add to `~/.codex/config.toml`:
```toml
[mcp_servers.upberth]
url = "https://upberth.example.com/mcp"
bearer_token_env_var = "UPBERTH_API_KEY"
```

## Cursor

Add to `.cursor/mcp.json` (or global MCP settings):
```json
{
  "mcpServers": {
    "upberth": {
      "url": "https://upberth.example.com/mcp",
      "headers": {
        "Authorization": "Bearer ub_pat_..."
      }
    }
  }
}
```

## Antigravity

Add to your MCP server config:
```json
{
  "mcpServers": {
    "upberth": {
      "serverUrl": "https://upberth.example.com/mcp",
      "headers": {
        "Authorization": "Bearer ub_pat_..."
      }
    }
  }
}
```

## claude.ai / ChatGPT / Remote OAuth 2.1 Clients

1. Add a custom remote MCP connector with URL `https://upberth.example.com/mcp`.
2. The client discovers Upberth via `/.well-known/oauth-protected-resource` and `/.well-known/oauth-authorization-server`.
3. It dynamically registers via `POST /oauth/register` and opens `/oauth/authorize` in your browser.
4. Pick the active workspace and click **Approve**.
5. Manage or revoke connected apps anytime in **Settings → MCP**.

## Installing the Upberth Skill

- **Direct download from server:** `curl -fsSL https://upberth.example.com/api/v1/mcp/skill?format=zip -o upberth-skill.zip`
- **Read directly over MCP:** Read resource `upberth://skill` (and `upberth://skill/{section}`).
- **From repo:** Copy `skills/upberth/` into `.agents/skills/upberth/` or `.claude/skills/upberth/`.

## Self-Host Environment Notes

- `UPBERTH_PUBLIC_URL`: Canonical external URL of `upberth-server` (used in OAuth discovery metadata and allowed `Host` validation for `/mcp`).
- `UPBERTH_WEB_URL`: Public URL of `apps/web` for browser redirects to `/oauth/authorize`.
- `UPBERTH_MCP_ALLOWED_HOSTS`: Optional comma-separated extra `Host` values accepted on `/mcp`.
