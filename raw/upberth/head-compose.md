# Upberth head compose

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/deploy/docker-compose.head.yml
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** deploy/docker-compose.head.yml

```yaml
services:
  postgres:
    image: postgres:17-alpine
    restart: unless-stopped
    environment:
      POSTGRES_USER: ${POSTGRES_USER:-upberth}
      POSTGRES_PASSWORD: ${POSTGRES_PASSWORD:?Set POSTGRES_PASSWORD in .env}
      POSTGRES_DB: ${POSTGRES_DB:-upberth}
    volumes:
      - upberth_pg_data:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U ${POSTGRES_USER:-upberth} -d ${POSTGRES_DB:-upberth}"]
      interval: 5s
      timeout: 5s
      retries: 10

  server:
    image: ${UPBERTH_SERVER_IMAGE:-ghcr.io/nxdus/upberth-server:latest}
    restart: unless-stopped
    depends_on:
      postgres:
        condition: service_healthy
    environment:
      UPBERTH_BIND_ADDR: 0.0.0.0:8080
      UPBERTH_PUBLIC_URL: ${UPBERTH_PUBLIC_URL:-http://localhost:8080}
      DATABASE_URL: postgres://${POSTGRES_USER:-upberth}:${POSTGRES_PASSWORD}@postgres:5432/${POSTGRES_DB:-upberth}
      UPBERTH_MASTER_KEY: ${UPBERTH_MASTER_KEY:?Set a 32+ char UPBERTH_MASTER_KEY in .env}
      UPBERTH_AGENT_TOKEN: ${UPBERTH_AGENT_TOKEN:?Set UPBERTH_AGENT_TOKEN in .env}
      UPBERTH_SECURE_COOKIES: ${UPBERTH_SECURE_COOKIES:-false}
      UPBERTH_UPDATER_URL: ${UPBERTH_UPDATER_URL:-http://updater:8090}
      UPBERTH_UPDATER_TOKEN: ${UPBERTH_UPDATER_TOKEN:-}
      UPBERTH_RELEASE_REPO: ${UPBERTH_RELEASE_REPO:-Nxdus/upberth}
    ports:
      - "${UPBERTH_API_PORT:-8080}:8080"

  updater:
    image: ${UPBERTH_UPDATER_IMAGE:-ghcr.io/nxdus/upberth-updater:latest}
    restart: unless-stopped
    depends_on:
      postgres:
        condition: service_healthy
    environment:
      UPBERTH_UPDATER_BIND_ADDR: 0.0.0.0:8090
      UPBERTH_UPDATER_TOKEN: ${UPBERTH_UPDATER_TOKEN:?Set UPBERTH_UPDATER_TOKEN in .env}
      UPBERTH_COMPOSE_DIR: /opt/upberth
      UPBERTH_COMPOSE_FILE: docker-compose.yml
      UPBERTH_COMPOSE_PROJECT: ${UPBERTH_COMPOSE_PROJECT:-}
      UPBERTH_HEAD_HEALTH_URL: http://server:8080/health
      UPBERTH_BACKUP_DIR: /backups
    volumes:
      - /var/run/docker.sock:/var/run/docker.sock
      - .:/opt/upberth
      - upberth_update_backups:/backups

  web:
    image: ${UPBERTH_WEB_IMAGE:-ghcr.io/nxdus/upberth-web:latest}
    restart: unless-stopped
    depends_on:
      - server
    environment:
      UPBERTH_API_URL: http://server:8080
      UPBERTH_DOMAIN_CONNECT_SIGNER_URL: ${UPBERTH_DOMAIN_CONNECT_SIGNER_URL:-}
    ports:
      - "${UPBERTH_WEB_PORT:-3000}:3000"

volumes:
  upberth_pg_data:
  upberth_update_backups:
```
