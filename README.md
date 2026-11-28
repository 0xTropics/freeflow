# FreeFlow

**Local-first, end-to-end encrypted P2P clipboard, secret, and media handoff across your own devices over Tailscale.**

FreeFlow replaces the *"Signal Note to Self"* workaround with an owned, zero-cloud mesh connecting your Windows PC, Windows Laptop, Android Phone, and an always-on headless Mac mini replica.

```mermaid
flowchart LR
    WinPC["Windows PC\n(Full Replica)"] <-->|"QUIC + Mutual Ed25519\n+ E2EE over Tailscale"| Mini["Mac mini\n(Always-On Blind Replica · Zero Keys)"]
    WinLap["Windows Laptop\n(Full Replica)"] <-->|"QUIC + E2EE"| Mini
    WinPC <-->|"Direct P2P"| WinLap
    Android["Android Phone\n(Tiered On-Demand Sync)"] <-->|"QUIC + E2EE"| Mini
```

## Key Capabilities

- **Zero-Cloud P2P Mesh:** Direct QUIC (`quinn`) transport over your Tailscale network with mutual Ed25519 certificate authentication.
- **Blind Replica Mode:** Your always-on Mac mini mirrors encrypted events and 1 MiB ciphertext chunks 24/7 for offline catch-up without ever possessing vault decryption keys.
- **Application-Layer E2EE:** Every item uses a unique 256-bit Data Encryption Key (DEK) wrapped under the vault's Epoch Key with XChaCha20-Poly1305 and BLAKE3-verified 1 MiB chunking.
- **Burn-After-N Copies & TTL:** Keep items forever by default, or toggle **1-hour TTL / Burn after 3 copies** for sensitive keys and seed phrases.
- **Tiered Sync:** Metadata and text snippets sync eagerly everywhere; large files and videos mirror eagerly to Full/Blind Replicas and download on-demand on mobile.
- **Device Revocation + Epoch Rotation:** Revoking a lost device disconnects it at the QUIC handshake layer and rotates to a fresh Epoch Key sealed only for remaining trusted devices.

## Workspace Layout

- `crates/freeflow-crypto` — Audited cryptographic primitives (`ed25519-dalek`, `x25519-dalek`, `chacha20poly1305`, `blake3`, `argon2`, `zeroize`).
- `crates/freeflow-core` — Encrypted SQLite event log, Burn-after-N CRDT state machine, tiered chunk store, QUIC P2P mesh, QR pairing, and revocation.
- `crates/freeflow-daemon` — Headless `freeflowd` daemon & CLI (always-on Blind Replica, pairing, live-safe `status`, TTL sweeping).
- `crates/freeflow-desktop-core` — Pure Rust desktop controller, generation-guarded clipboard auto-clear coordinator, QR SVG rendering, and DTOs.
- `crates/freeflow-ffi` — UniFFI mobile bridge (`cdylib` + `uniffi-bindgen`) exposing `FreeFlowMobileClient` with `OnDemand` tiered sync to Kotlin.
- `apps/desktop` — Tauri v2 + React/TypeScript/Tailwind tray popup app (Windows & macOS) with global hotkey (`Ctrl/Cmd+Shift+C`), drag-and-drop, and OS clipboard-history suppression.
- `apps/android` — Native Kotlin + Jetpack Compose Android app with Share Sheet target, ZXing QR pairing, `EXTRA_IS_SENSITIVE` clipboard hygiene, and on-demand media download.
- `deploy/macos` — `launchd` plist template, installer script, and headless Mac mini setup guide.
- `docs/ARCHITECTURE.md` — Deep dive into the event log, crypto envelopes, and mesh protocol.
- `SECURITY.md` — Threat model, security boundaries, and distributed-systems caveats.

## Project Status

- **Phase 1 (Complete):** Core cryptography (`freeflow-crypto`), P2P mesh engine (`freeflow-core`), Blind Replica isolation, tiered sync, Burn-after-3, revocation, and multi-node QUIC integration test suite.
- **Phase 2 (Complete):** Headless `freeflowd` daemon (`freeflow-daemon`), read-only live `status`, advertised Tailscale addressing, macOS `launchd` templates, and live binary E2E tests.
- **Phase 3 (Complete):** Desktop controller (`freeflow-desktop-core`), React/TS tray popup UI (`apps/desktop`), and Tauri v2 shell (`apps/desktop/src-tauri`) with OS clipboard-history suppression.
- **Phase 4 (Complete):** UniFFI mobile bridge (`freeflow-ffi`), generated Kotlin bindings, and Jetpack Compose Android app (`apps/android`) with Share Sheet support.
- **Upcoming Phases:**
  - Phase 5: GitHub Actions multi-OS CI & Release builds (`.msi`, `.dmg`, `freeflowd`, `.apk`).

## Running Tests

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```
