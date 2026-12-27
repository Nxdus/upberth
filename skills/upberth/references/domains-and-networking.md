# Domains, Caddy Routes, DNS Verification & Tailscale

## Wildcard & Panel Domain Setup

1. Detect Head server public IP: `upberth_routes_domains(action: "detect_ip")`.
2. Inspect current settings: `upberth_routes_domains(action: "domain_settings_get")`.
3. Update settings (`admin`+ required): `upberth_routes_domains(action: "domain_settings_set", ...)`.
4. Verify live DNS records against the server IP (and Cloudflare proxy CIDR ranges):
   - Quick lookup: `upberth_routes_domains(action: "dns_status", host: "app.example.com")`
   - Full wildcard + panel verify: `upberth_routes_domains(action: "dns_verify", wildcard_domain: "apps.example.com", panel_domain: "upberth.example.com", server_public_ip: "...")`
5. Optional Cloudflare Domain Connect automation:
   - Check availability: `upberth_routes_domains(action: "domain_connect_status")`
   - Generate signed Cloudflare approval URL: `upberth_routes_domains(action: "domain_connect_sign", service: "wildcard" | "panel", ...)`

## Application Routes (Managed Caddy)

- List routes: `upberth_routes_domains(action: "routes_list", application_id: "...")`
- Create route: `upberth_routes_domains(action: "route_create", application_id: "...", domain: "...", port: 3000, ...)`
- Reconcile a node's Caddy proxy if routes drift: `upberth_nodes(action: "proxy_reconcile", node_id: "...")`
- Inspect Caddy status/control: `upberth_nodes(action: "proxy_control", node_id: "...", proxy_action: "status")`

## Tailscale Networking

- **Node-level Tailscale:** `upberth_nodes(action: "tailscale_control", node_id: "...", tailscale_action: "status" | "up" | "down")`
- **Per-app Tailscale sidecar:** `upberth_app_config(action: "tailscale_sidecar_get" | "tailscale_sidecar_set" | "tailscale_sidecar_delete", application_id: "...")`
