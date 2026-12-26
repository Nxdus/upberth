# Upberth repository compose

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/docker-compose.yml
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** docker-compose.yml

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
    build:
      context: .
      dockerfile: deploy/Dockerfile.server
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
      UPBERTH_SECURE_COOKIES: ${UPBERTH_SECURE_COOKIES:-true}
    ports:
      - "8080:8080"

  web:
    image: ${UPBERTH_WEB_IMAGE:-ghcr.io/nxdus/upberth-web:latest}
    build:
      context: .
      dockerfile: deploy/Dockerfile.web
    restart: unless-stopped
    depends_on:
      - server
    environment:
      UPBERTH_API_URL: http://server:8080
      UPBERTH_DOMAIN_CONNECT_SIGNER_URL: ${UPBERTH_DOMAIN_CONNECT_SIGNER_URL:-}
    ports:
      - "3000:3000"

volumes:
  upberth_pg_data:
```
