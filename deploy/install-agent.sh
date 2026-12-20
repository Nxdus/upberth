#!/usr/bin/env sh
set -eu

# Upberth Node Agent headless installer (Linux systemd & macOS launchd)
#
# Usage (from Head server):
#   curl -fsSL https://head.example.com/install-node.sh | sudo sh -s -- --token ub_enroll_... --name prod-node-01
#
# Usage (standalone with env vars):
#   UPBERTH_CONTROL_PLANE_URL=https://head.example.com \
#   UPBERTH_ENROLL_TOKEN=ub_enroll_... \
#   UPBERTH_NODE_NAME=prod-node-01 \
#   sudo -E sh deploy/install-agent.sh

DEFAULT_CONTROL_PLANE_URL="__UPBERTH_CONTROL_PLANE_URL__"
if [ "$DEFAULT_CONTROL_PLANE_URL" = "__UPBERTH_CONTROL_PLANE_URL__" ]; then
  DEFAULT_CONTROL_PLANE_URL=""
fi

CONTROL_PLANE_URL="${UPBERTH_CONTROL_PLANE_URL:-$DEFAULT_CONTROL_PLANE_URL}"
ENROLL_TOKEN="${UPBERTH_ENROLL_TOKEN:-}"
NODE_NAME="${UPBERTH_NODE_NAME:-}"
VERSION="${UPBERTH_VERSION:-latest}"
REPO="${UPBERTH_REPO:-Nxdus/upberth}"
AGENT_BIN="${UPBERTH_AGENT_BIN:-}"
CADDY_ADMIN_URL="${UPBERTH_CADDY_ADMIN_URL:-http://127.0.0.1:2019}"

while [ $# -gt 0 ]; do
  case "$1" in
    --url)
      CONTROL_PLANE_URL="$2"
      shift 2
      ;;
    --token)
      ENROLL_TOKEN="$2"
      shift 2
      ;;
    --name)
      NODE_NAME="$2"
      shift 2
      ;;
    --version)
      VERSION="$2"
      shift 2
      ;;
    --bin)
      AGENT_BIN="$2"
      shift 2
      ;;
    --caddy-url)
      CADDY_ADMIN_URL="$2"
      shift 2
      ;;
    -h|--help)
      cat <<'EOF'
Upberth Headless Node Installer (Linux / macOS)

Options:
  --url <url>          Control Plane URL (pre-filled when fetched from Head)
  --token <token>      Enrollment token (required)
  --name <name>        Node display name (default: hostname)
  --version <tag>      Release tag to download (default: latest)
  --bin <path>         Use an existing local upberth-agent binary instead of downloading
  --caddy-url <url>    Caddy Admin API URL (default: http://127.0.0.1:2019)
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

log() {
  printf '[upberth-node] %s\n' "$1"
}

die() {
  printf '[upberth-node] ERROR: %s\n' "$1" >&2
  exit 1
}

[ -n "$CONTROL_PLANE_URL" ] || die "Missing Control Plane URL. Pass --url <url> or set UPBERTH_CONTROL_PLANE_URL."
[ -n "$ENROLL_TOKEN" ] || die "Missing enrollment token. Pass --token <token> or set UPBERTH_ENROLL_TOKEN."

if [ "$(id -u)" -ne 0 ]; then
  die "Please run as root (sudo)."
fi

if [ -z "$NODE_NAME" ]; then
  NODE_NAME="$(hostname)"
fi

if ! command -v docker >/dev/null 2>&1; then
  die "Docker is required on managed nodes. Install Docker first (Linux: curl -fsSL https://get.docker.com | sh)."
fi

OS_RAW="$(uname -s)"
ARCH_RAW="$(uname -m)"

case "$OS_RAW" in
  Linux)  OS="linux" ;;
  Darwin) OS="darwin" ;;
  *)      die "Unsupported OS: $OS_RAW" ;;
esac

case "$ARCH_RAW" in
  x86_64|amd64)  ARCH="x86_64" ;;
  aarch64|arm64) ARCH="aarch64" ;;
  *)             die "Unsupported architecture: $ARCH_RAW" ;;
esac

TARGET_BIN="/usr/local/bin/upberth-agent"
mkdir -p /usr/local/bin

if [ -n "$AGENT_BIN" ]; then
  [ -x "$AGENT_BIN" ] || die "Specified binary is not executable: $AGENT_BIN"
  if [ "$AGENT_BIN" != "$TARGET_BIN" ]; then
    cp "$AGENT_BIN" "$TARGET_BIN"
    chmod 755 "$TARGET_BIN"
  fi
  log "Using local binary at $TARGET_BIN"
else
  ASSET="upberth-agent-${OS}-${ARCH}"
  if [ "$VERSION" = "latest" ]; then
    BASE_URL="https://github.com/${REPO}/releases/latest/download"
  else
    BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
  fi

  TMP_DIR="$(mktemp -d)"
  trap 'rm -rf "$TMP_DIR"' EXIT

  log "Downloading ${ASSET} (${VERSION})..."
  curl -fsSL "${BASE_URL}/${ASSET}" -o "${TMP_DIR}/${ASSET}"

  if curl -fsSL "${BASE_URL}/SHA256SUMS.txt" -o "${TMP_DIR}/SHA256SUMS.txt" 2>/dev/null; then
    EXPECTED="$(awk -v name="$ASSET" '$2 == name { print $1 }' "${TMP_DIR}/SHA256SUMS.txt" | head -n 1)"
    if [ -n "$EXPECTED" ]; then
      if command -v sha256sum >/dev/null 2>&1; then
        ACTUAL="$(sha256sum "${TMP_DIR}/${ASSET}" | awk '{ print $1 }')"
      elif command -v shasum >/dev/null 2>&1; then
        ACTUAL="$(shasum -a 256 "${TMP_DIR}/${ASSET}" | awk '{ print $1 }')"
      else
        ACTUAL=""
      fi
      if [ -n "$ACTUAL" ] && [ "$ACTUAL" != "$EXPECTED" ]; then
        die "SHA256 checksum mismatch for ${ASSET}!"
      fi
      log "Verified SHA256 checksum."
    fi
  fi

  mv "${TMP_DIR}/${ASSET}" "$TARGET_BIN"
  chmod 755 "$TARGET_BIN"
fi

if [ "$OS" = "linux" ]; then
  DATA_DIR="/var/lib/upberth-agent"
  ENV_FILE="/etc/upberth-agent.env"

  mkdir -p "$DATA_DIR"
  chmod 700 "$DATA_DIR"

  umask 077
  cat > "$ENV_FILE" <<EOF
UPBERTH_CONTROL_PLANE_URL=${CONTROL_PLANE_URL}
UPBERTH_ENROLL_TOKEN=${ENROLL_TOKEN}
UPBERTH_NODE_NAME=${NODE_NAME}
UPBERTH_DATA_DIR=${DATA_DIR}
UPBERTH_CADDY_ADMIN_URL=${CADDY_ADMIN_URL}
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
ExecStart=${TARGET_BIN}
Restart=always
RestartSec=3

[Install]
WantedBy=multi-user.target
EOF

  systemctl daemon-reload
  systemctl enable --now upberth-agent.service
  systemctl restart upberth-agent.service

  log "upberth-agent installed and started via systemd (node: ${NODE_NAME})."
  log "Inspect logs with: journalctl -u upberth-agent -f"
elif [ "$OS" = "darwin" ]; then
  DATA_DIR="/Library/Application Support/Upberth/agent"
  LOG_DIR="/Library/Logs/Upberth"
  PLIST="/Library/LaunchDaemons/dev.upberth.agent.plist"

  mkdir -p "$DATA_DIR" "$LOG_DIR"
  chmod 700 "$DATA_DIR"

  cat > "$PLIST" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>dev.upberth.agent</string>
  <key>ProgramArguments</key>
  <array>
    <string>${TARGET_BIN}</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key>
    <string>/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin</string>
    <key>UPBERTH_CONTROL_PLANE_URL</key>
    <string>${CONTROL_PLANE_URL}</string>
    <key>UPBERTH_ENROLL_TOKEN</key>
    <string>${ENROLL_TOKEN}</string>
    <key>UPBERTH_NODE_NAME</key>
    <string>${NODE_NAME}</string>
    <key>UPBERTH_DATA_DIR</key>
    <string>${DATA_DIR}</string>
    <key>UPBERTH_CADDY_ADMIN_URL</key>
    <string>${CADDY_ADMIN_URL}</string>
  </dict>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>StandardOutPath</key>
  <string>${LOG_DIR}/agent.log</string>
  <key>StandardErrorPath</key>
  <string>${LOG_DIR}/agent.err.log</string>
</dict>
</plist>
EOF
  chmod 600 "$PLIST"
  chown root:wheel "$PLIST"

  launchctl bootout system "$PLIST" 2>/dev/null || true
  launchctl bootstrap system "$PLIST"
  launchctl kickstart -k system/dev.upberth.agent 2>/dev/null || true

  log "upberth-agent installed and started via launchd (node: ${NODE_NAME})."
  log "Inspect logs with: tail -f \"${LOG_DIR}/agent.log\" \"${LOG_DIR}/agent.err.log\""
fi
