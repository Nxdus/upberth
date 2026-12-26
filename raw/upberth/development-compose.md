# Upberth development compose

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/docker-compose.dev.yml
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** docker-compose.dev.yml

```yaml
services:
  postgres:
    image: postgres:17-alpine
    container_name: upberth-dev-postgres
    restart: unless-stopped
    environment:
      POSTGRES_USER: upberth
      POSTGRES_PASSWORD: upberth_dev_password
      POSTGRES_DB: upberth
    ports:
      - "${UPBERTH_DEV_PG_PORT:-5434}:5432"
    volumes:
      - upberth_pg_data:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U upberth -d upberth"]
      interval: 5s
      timeout: 5s
      retries: 10

volumes:
  upberth_pg_data:
```
