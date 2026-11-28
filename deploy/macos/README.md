# Deploying `freeflowd` on a Headless Mac mini (Blind Replica)

Running `freeflowd` in **Blind Replica Mode** keeps your Mac mini synced 24/7 over Tailscale so offline devices (laptop/phone) always catch up, while ensuring **zero vault decryption keys** ever touch the Mac mini's disk or memory.

## 1. Build & Install `freeflowd`

On the Mac mini (over SSH):

```bash
cargo build --release -p freeflow-daemon
sudo install -m 0755 target/release/freeflowd /usr/local/bin/freeflowd
```

## 2. Pair as a Blind Replica

On an existing Trusted device (e.g., Windows PC), generate a Blind Replica pairing offer:

```bash
freeflowd serve-offer --role blind-replica --advertise-addr <PC_TAILSCALE_IP>:4433
```

Copy the printed JSON offer, then run on the Mac mini:

```bash
TAILSCALE_IP=$(tailscale ip -4 | head -n 1)
freeflowd pair \
  --name "MacMini" \
  --bind 0.0.0.0:4433 \
  --advertise-addr "${TAILSCALE_IP}:4433" \
  --offer -
```

Paste the offer JSON, press `Enter`, then `Ctrl+D`. Verify the 6-digit SAS code and confirm `Role: BlindReplica`.

## 3. Install as a `launchd` Background Service

For headless boot-time operation (even when no monitor is attached and nobody is logged into the GUI), use `--system` to install a `LaunchDaemon`:

```bash
sudo ./deploy/macos/install-launchd.sh --system --tailscale-ip "$(tailscale ip -4 | head -n 1)" --data-dir "/var/lib/freeflow"
```

Or for a per-user `LaunchAgent` (if the Mac mini auto-logs in):

```bash
./deploy/macos/install-launchd.sh --tailscale-ip "$(tailscale ip -4 | head -n 1)"
```

Then run the `launchctl bootstrap ...` commands printed by the script.

## 4. Check Status & Logs

`freeflowd status` inspects SQLite WAL directly without binding a network port, so it works safely while the daemon is running:

```bash
freeflowd --data-dir "/var/lib/freeflow" status
tail -f ~/Library/Logs/FreeFlow/freeflowd.err.log
```
