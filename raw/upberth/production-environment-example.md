# Upberth production environment example

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/.env.production.example
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** .env.production.example

```dotenv
# Copy to .env before running `docker compose up -d --build`
POSTGRES_USER=upberth
POSTGRES_PASSWORD=replace-with-strong-password
POSTGRES_DB=upberth

UPBERTH_PUBLIC_URL=https://upberth.example.com
UPBERTH_MASTER_KEY=replace-with-random-64-hex-master-key
UPBERTH_AGENT_TOKEN=replace-with-random-bootstrap-token
UPBERTH_SECURE_COOKIES=true

# Optional. Override the default Upberth Domain Connect signing service URL.
UPBERTH_DOMAIN_CONNECT_SIGNER_URL=

# Optional. Head & Agent update settings (used by deploy/docker-compose.head.yml).
UPBERTH_RELEASE_REPO=Nxdus/upberth
UPBERTH_UPDATER_URL=http://updater:8090
UPBERTH_UPDATER_TOKEN=replace-with-random-updater-secret
UPBERTH_AGENT_RELEASE_BASE_URL=
```
