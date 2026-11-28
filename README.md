# FreeFlow

**Local-first, end-to-end encrypted P2P clipboard, secret, and media handoff across your own devices over Tailscale.**

FreeFlow replaces the *"Signal Note to Self"* workaround with an owned, zero-cloud mesh connecting your Windows PC, Windows Laptop, Android Phone, and an always-on headless Mac mini replica.

```mermaid
flowchart LR
    WinPC["Windows PC\n(Tauri App · Full Replica)"] <-->|"QUIC + Mutual Ed25519\n+ E2EE over Tailscale"| Mini["Mac mini\n(freeflowd · Always-On Blind Replica)"]
    WinLap["Windows Laptop\n(Tauri App · Full Replica)"] <-->|"QUIC + E2EE"| Mini
    WinPC <-->|"Direct P2P\nwhen online"| WinLap
    Android["Android Phone\n(Kotlin/Compose · Tiered On-Demand)"] <-->|"QUIC + E2EE"| Mini
```

## Key Capabilities

- **Zero-Cloud P2P Mesh:** Direct QUIC (`quinn`) transport over your Tailscale network with mutual Ed25519 TLS 1.3 peer authentication.
- **Blind Replica Mode:** Your always-on Mac mini (`freeflowd`) mirrors encrypted events and 1 MiB ciphertext chunks 24/7 for offline catch-up without ever possessing vault decryption keys.
- **Application-Layer E2EE:** Every item uses a unique 256-bit Data Encryption Key (DEK) wrapped under the vault's Epoch Key with XChaCha20-Poly1305 and BLAKE3-verified 1 MiB chunking.
- **Clipboard Hygiene:** Global desktop hotkey (`Ctrl+Shift+C` / `Cmd+Shift+C`), generation-guarded auto-clear (45s default), and OS clipboard-history suppression (`ExcludeClipboardContentFromMonitorProcessing` on Windows, `org.nspasteboard.ConcealedType` on macOS, `ClipDescription.EXTRA_IS_SENSITIVE` on Android 13+).
- **Burn-After-N Copies & TTL:** Keep items forever by default, or toggle **1-hour TTL / Burn after 3 copies** for sensitive keys and seed phrases.
- **Tiered Sync:** Metadata and text snippets sync eagerly everywhere; large files and videos mirror eagerly to Full/Blind Replicas and download on-demand on Android with 1-tap local cache eviction.
- **Device Revocation + Epoch Rotation:** Revoking a lost device cuts off active QUIC streams, blocks TLS reconnects, and rotates to a fresh Epoch Key sealed only for remaining trusted peers.

## Workspace Layout

- `crates/freeflow-crypto` — Audited cryptographic primitives (`ed25519-dalek`, `x25519-dalek`, `chacha20poly1305`, `blake3`, `argon2`, `zeroize`).
- `crates/freeflow-core` — Encrypted SQLite event log, Burn-after-N CRDT state machine, tiered chunk store, QUIC P2P mesh, QR pairing, and revocation.
- `crates/freeflow-daemon` — Headless `freeflowd` daemon & CLI (always-on Blind Replica, pairing, live-safe `status`, TTL sweeping).
- `crates/freeflow-desktop-core` — Pure-Rust desktop controller, generation-guarded clipboard auto-clear coordinator, QR SVG rendering, and DTOs.
- `crates/freeflow-ffi` — UniFFI mobile bridge (`cdylib` + `uniffi-bindgen`) exposing `FreeFlowMobileClient` to Kotlin.
- `apps/desktop` — Tauri v2 + React/TypeScript/Tailwind tray popup app (Windows & macOS).
- `apps/android` — Native Kotlin + Jetpack Compose Android app with Share Sheet target and ZXing QR onboarding.
- `deploy/macos` — `launchd` plist template, installer script, and headless Mac mini setup guide.
- `.github/workflows` — CI checks (`ci.yml`) and multi-OS release builds (`release.yml`).
- `docs/ARCHITECTURE.md` & `SECURITY.md` — System architecture, threat model, and distributed-systems caveats.

## Quick Start (4-Device Mesh)

1. **Windows PC (Vault Creator):** Install the `.msi` / `.exe` from GitHub Releases, click **New Vault**, and store the printed one-time Recovery Key offline.
2. **Mac mini (Always-On Blind Replica):** Download `freeflowd-macos-arm64.tar.gz`, generate a **Blind Replica** pairing offer in the Desktop app's *Devices* tab, pair via `freeflowd pair --offer -`, and install as a boot-time `launchd` service using [deploy/macos/README.md](deploy/macos/README.md).
3. **Windows Laptop:** Install the desktop app, choose **Join Vault**, and paste a **Trusted Device** pairing offer.
4. **Android Phone:** Sideload `freeflow-android-debug.apk`, tap **Scan Pairing QR Code**, verify the 6-digit SAS code, and share items from any app via the Android Share Sheet.

## Building & Releases

Push a semantic version tag (e.g., `git tag v0.1.0 && git push origin v0.1.0`) to trigger [release.yml](.github/workflows/release.yml), which builds and publishes `freeflowd`, Windows `.msi`/`.exe`, macOS `.dmg`, `freeflow-android-debug.apk`, and `SHA256SUMS.txt`.

```bash
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Roadmap (V1.5+)

- Encrypted local full-text search index
- Inline syntax-highlighted `.env`/code previews & encrypted image thumbnails
- CLI companion (`freeflow send --burn 5m`)

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
