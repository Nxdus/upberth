# Nodes, Host Containers, Cleanup, Backups, Alerts & Updates

## Node Onboarding & Health

1. Mint a 15-minute enrollment token (`developer`+): `upberth_nodes(action: "enroll_token")`.
2. Inspect node telemetry: `upberth_nodes(action: "metrics", node_id: "...")`.
3. Inspect host containers (classified as `upberth_core`, `managed`, `other_workspace`, `orphaned`, `external`):
   - `upberth_node_host(action: "containers_list", node_id: "...")`
   - Only `orphaned` and `external` containers can be started/stopped/restarted/removed; `upberth_core` and `other_workspace` are protected by server & agent.
   - `remove_volumes: true` deletes only unshared Docker named volumes — never host bind mounts.
4. Disk cleanup: `upberth_nodes(action: "cleanup_policy_get" | "cleanup_policy_set" | "prune", node_id: "...")`.
5. Hardware fan control & curves: `upberth_node_host(action: "fans_get" | "fans_control" | "fan_curves_get" | "fan_curves_set", node_id: "...")`.

## Managed Services & Backups

- Managed engines: `postgres`, `redis`, `seaweedfs`, `mysql`, `mariadb`, `mongodb`, `valkey`, `meilisearch`.
- S3 backups (`upberth_backups`): create/list/delete/run policies, inspect runs, restore a run (`restore` overwrites target state — verify ID with the user first).
- App volume backups & cron jobs: `upberth_app_jobs`.

## Alerts, Uptime & Notifications

- `upberth_observability` manages alert rules, active events, incidents, HTTP uptime checks, and notification channels (`discord`, `slack`, HMAC webhook).
- Always run `notification_channel_test` after creating a notification channel to verify delivery.

## System & Agent Updates (`admin`+)

1. Check latest releases: `upberth_system(action: "updates_check")`.
2. Inspect current status & history: `upberth_system(action: "updates_status")` and `updates_history`.
3. Trigger updates: `upberth_system(action: "updates_head")` (restarts Head) or `updates_agents` (rolling node agent update).
