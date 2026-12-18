#!/usr/bin/env bash
set -euo pipefail

# Upberth Node Agent Linux systemd installer
# Usage:
#   UPBERTH_CONTROL_PLANE_URL=https://upberth.example.com \
#   UPBERTH_ENROLL_TOKEN=ub_enroll_... \
#   UPBERTH_NODE_NAME=prod-node-01 \
#   ./deploy/install-agent.sh

: "${UPBERTH_CONTROL_PLANE_URL:?Set UPBERTH_CONTROL_PLANE_URL}"
: "${UPBERTH_ENROLL_TOKEN:?Set UPBERTH_ENROLL_TOKEN}"

NODE_NAME="${UPBERTH_NODE_NAME:-$(hostname)}"
AGENT_BIN="${UPBERTH_AGENT_BIN:-/usr/local/bin/upberth-agent}"
DATA_DIR="/var/lib/upberth-agent"
ENV_FILE="/etc/upberth-agent.env"

if [[ "$(id -u)" -ne 0 ]]; then
  echo "Please run as root (sudo)." >&2
  exit 1
fi

command -v docker >/dev/null 2>&1 || {
  echo "Docker is required on managed nodes. Install Docker first." >&2
  exit 1
}

if [[ ! -x "$AGENT_BIN" ]]; then
  echo "Expected compiled upberth-agent binary at $AGENT_BIN (set UPBERTH_AGENT_BIN to override)." >&2
  exit 1
fi

mkdir -p "$DATA_DIR"
chmod 700 "$DATA_DIR"

cat > "$ENV_FILE" <<EOF
UPBERTH_CONTROL_PLANE_URL=${UPBERTH_CONTROL_PLANE_URL}
UPBERTH_ENROLL_TOKEN=${UPBERTH_ENROLL_TOKEN}
UPBERTH_NODE_NAME=${NODE_NAME}
UPBERTH_DATA_DIR=${DATA_DIR}
UPBERTH_CADDY_ADMIN_URL=http://127.0.0.1:2019
EOF
chmod 600 "$ENV_FILE"

cat > /etc/systemd/system/upberth-agent.service <<EOF
[Unit]
Description=Upberth Node Agent
After=network-online.target docker.service
Wants=network-online.target

[Service]
Type=simple
EnvironmentFile=${ENV_FILE}
ExecStart=${AGENT_BIN}
Restart=always
RestartSec=3

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable --now upberth-agent.service
echo "upberth-agent installed and started (node: ${NODE_NAME})."
echo "Inspect logs with: journalctl -u upberth-agent -f"
