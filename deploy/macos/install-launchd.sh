#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TEMPLATE="$SCRIPT_DIR/com.freeflow.freeflowd.plist.template"

TAILSCALE_IP=""
PORT="4433"
BIN_PATH="/usr/local/bin/freeflowd"
DATA_DIR="$HOME/Library/Application Support/FreeFlow"
LOG_DIR="$HOME/Library/Logs/FreeFlow"
SYSTEM_WIDE="false"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tailscale-ip) TAILSCALE_IP="$2"; shift 2 ;;
    --port) PORT="$2"; shift 2 ;;
    --bin) BIN_PATH="$2"; shift 2 ;;
    --data-dir) DATA_DIR="$2"; shift 2 ;;
    --log-dir) LOG_DIR="$2"; shift 2 ;;
    --system) SYSTEM_WIDE="true"; shift ;;
    -h|--help)
      echo "Usage: $0 [--tailscale-ip 100.x.y.z] [--port 4433] [--bin /usr/local/bin/freeflowd] [--data-dir PATH] [--system]"
      exit 0
      ;;
    *) echo "Unknown flag: $1" >&2; exit 1 ;;
  esac
done

if [[ -z "$TAILSCALE_IP" ]]; then
  if command -v tailscale >/dev/null 2>&1; then
    TAILSCALE_IP="$(tailscale ip -4 | head -n 1)"
  else
    echo "Error: --tailscale-ip not provided and 'tailscale' CLI not found." >&2
    exit 1
  fi
fi

mkdir -p "$DATA_DIR" "$LOG_DIR"

if [[ "$SYSTEM_WIDE" == "true" ]]; then
  PLIST_DIR="/Library/LaunchDaemons"
  DOMAIN_TARGET="system"
else
  PLIST_DIR="$HOME/Library/LaunchAgents"
  DOMAIN_TARGET="gui/$(id -u)"
  mkdir -p "$PLIST_DIR"
fi

PLIST_PATH="$PLIST_DIR/com.freeflow.freeflowd.plist"

sed \
  -e "s|{{BIN_PATH}}|$BIN_PATH|g" \
  -e "s|{{PORT}}|$PORT|g" \
  -e "s|{{TAILSCALE_IP}}|$TAILSCALE_IP|g" \
  -e "s|{{DATA_DIR}}|$DATA_DIR|g" \
  -e "s|{{LOG_DIR}}|$LOG_DIR|g" \
  "$TEMPLATE" > "$PLIST_PATH"

echo "Wrote launchd plist to: $PLIST_PATH"
echo
echo "Load and start freeflowd now:"
echo "  launchctl bootout $DOMAIN_TARGET $PLIST_PATH 2>/dev/null || true"
echo "  launchctl bootstrap $DOMAIN_TARGET $PLIST_PATH"
echo "  launchctl kickstart -k $DOMAIN_TARGET/com.freeflow.freeflowd"
