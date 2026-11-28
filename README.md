<div align="center">

<img src="assets/brand/freeflow-logo.svg" alt="FreeFlow logo" width="84" height="84" />

<h1>FreeFlow</h1>

<p><strong>Local-first, zero-cloud, end-to-end encrypted P2P clipboard, secret, and media handoff across your devices over Tailscale.</strong></p>

<p>
  <a href="https://github.com/0xTropics/freeflow/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/0xTropics/freeflow/ci.yml?branch=main&style=flat-square&label=CI" alt="CI status" /></a>
  <a href="https://github.com/0xTropics/freeflow/releases/latest"><img src="https://img.shields.io/github/v/release/0xTropics/freeflow?style=flat-square&color=10b981" alt="Latest release" /></a>
  <img src="https://img.shields.io/badge/Rust-1.88%2B-09090b?style=flat-square&logo=rust&logoColor=white" alt="Rust 1.88+" />
  <img src="https://img.shields.io/badge/Tauri-v2-09090b?style=flat-square&logo=tauri&logoColor=24C8DB" alt="Tauri v2" />
  <img src="https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Android-121216?style=flat-square" alt="Platforms" />
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-121216?style=flat-square" alt="License MIT / Apache-2.0" /></a>
</p>

<p>
  <a href="#quick-start">Quick Start</a> &middot;
  <a href="#why-freeflow">Why FreeFlow</a> &middot;
  <a href="#how-it-works">Architecture</a> &middot;
  <a href="#security--cryptography">Security</a> &middot;
  <a href="#freeflowd-cli-reference">CLI</a> &middot;
  <a href="#building-from-source">Build from Source</a>
</p>

<img src="assets/brand/readme-hero.svg" alt="FreeFlow Desktop Tray Popup, Always-On Blind Replica, and Android App" width="100%" />

</div>

---

FreeFlow replaces ad-hoc self-messaging, email drafts, and cloud clipboard tools with a self-owned, end-to-end encrypted peer-to-peer mesh connecting your **desktop workstations**, **laptops**, **Android devices**, and an optional always-on **headless relay server** (Linux or macOS) over your private Tailscale network — with zero cloud servers, zero accounts, and zero plaintext exposure on your relay node.

> [!IMPORTANT]
> **Blind Replica Guarantee:** An always-on home server, NAS, or Mac mini running `freeflowd` mirrors signed encrypted events and `1 MiB` BLAKE3 ciphertext chunks 24/7 for offline catch-up, while **never holding vault decryption keys**. Even full disk inspection of the relay host reveals only ciphertext envelopes.

---

## Why FreeFlow?

Sending API keys, screenshots, and quick files through a messaging app leaves secrets in third-party servers, clutters OS clipboard history (`Win+V`), and forces manual cleanup. FreeFlow is purpose-built for trusted multi-device handoff on hardware you already own:

| Capability | FreeFlow | Signal "Note to Self" | Syncthing | KDE Connect | Cloud Clipboards |
| --- | :---: | :---: | :---: | :---: | :---: |
| Zero third-party cloud / accounts | **Yes** | No | Yes | Yes | No |
| Always-on Blind Replica (no keys) | **Yes** | No | Untrusted mode | No | No |
| OS clipboard history suppression | **Yes** (Win / macOS / Android 13+) | No | No | Partial | No |
| Auto-clear clipboard countdown | **Yes** (45s generation-guarded) | No | No | No | Rare |
| Burn-after-N copies & TTL shredding | **Yes** (configurable 3x / 1h) | Disappearing msgs | No | No | No |
| E2EE inline thumbnails + on-demand phone blobs | **Yes** | Compression lossy | Selective sync | Manual push | Size-capped |
| Works seamlessly across Tailscale NATs | **Yes** (`freeflow/1` QUIC) | Via server | Relays | LAN mDNS mostly | Via server |

---

## Core Capabilities

| Feature | How It Works |
| --- | --- |
| **Zero-Cloud QUIC Mesh** | Direct `quinn` QUIC transport over Tailscale with mutual **Ed25519 TLS 1.3** certificate verification against your vault's trusted peer list. |
| **Blind Replica Relay (`freeflowd`)** | Headless Rust daemon for Linux or macOS. Stores ciphertext events and chunks 24/7 so offline laptops and phones catch up instantly, without ever receiving an `EpochKey`. |
| **Application-Layer E2EE** | Every item gets a fresh 256-bit **XChaCha20-Poly1305** DEK sealed to the active `EpochKey`, with **BLAKE3**-verified `1 MiB` blob chunking and AAD binding against reordering or tampering. |
| **Clipboard Hygiene & Global Hotkey** | Global desktop shortcut (`Ctrl+Shift+C` / `Cmd+Shift+C`), generation-guarded clipboard auto-wipe banner (45s default), and native OS pasteboard history suppression on Windows, macOS, and Android. |
| **Burn-After-N & TTL Policies** | Keep drops forever by default, or flip on **Burn after 3 copies · 1h TTL** per snippet/file for `.env` secrets, OTPs, and recovery phrases. |
| **Tiered On-Demand Media & Previews** | Text snippets and compact JPEG **E2EE image thumbnails** sync eagerly everywhere; large media stays `RemoteOnly` on Android until tapped, with 1-tap local cache eviction. |
| **Instant Revocation + Epoch Rotation** | Revoking a lost device closes active QUIC streams immediately, blocks TLS reconnects, bumps the vault epoch, and distributes a fresh `EpochKey` exclusively to remaining `Trusted` peers. |

---

## Quick Start

### 1. Download Binaries ([Latest Release](https://github.com/0xTropics/freeflow/releases/latest))

Every release publishes cross-compiled binaries along with `SHA256SUMS.txt`:

| Target | Artifact | Notes |
| --- | --- | --- |
| **Windows Desktop** | `FreeFlow_*.msi` / `FreeFlow_*_x64-setup.exe` | Tauri v2 desktop tray app + global hotkey |
| **macOS Desktop** | `FreeFlow_*.dmg` | Tauri v2 desktop tray app for macOS |
| **macOS Server (`freeflowd`)** | `freeflowd-macos-arm64.tar.gz` | Headless Blind Replica daemon (arm64) + `deploy/macos/` templates |
| **Linux Server (`freeflowd`)** | `freeflowd-linux-x86_64.tar.gz` | Headless Blind Replica daemon (x86_64) |
| **Android Phone** | `freeflow-android-debug.apk` | Kotlin + Compose app with Share Sheet & QR scanner |

```bash
# Verify downloaded artifacts against the release checksum manifest
sha256sum -c SHA256SUMS.txt
```

### 2. Wire Up Your Mesh

1. **Primary Desktop (Vault Creator):** Install the Windows `.msi`/`.exe` or macOS `.dmg`, launch **FreeFlow**, enter a device name and your Tailscale IPv4 (`tailscale ip -4`), click **New Vault**, and store the generated **42-character checksummed Recovery Key** offline.
2. **Always-On Blind Replica (Optional — Linux or macOS):** Extract `freeflowd` on your always-on host, open **Devices** in your Desktop app to generate a **Blind Replica** pairing offer, and pair over SSH:
   ```bash
   TAILSCALE_IP=$(tailscale ip -4 | head -n 1)
   sudo install -m 0755 freeflowd /usr/local/bin/freeflowd
   freeflowd pair --name "HomeServer" --bind 0.0.0.0:4433 --advertise-addr "${TAILSCALE_IP}:4433" --offer -
   ```
   Paste the JSON offer, press `Enter`, then `Ctrl+D`, and verify the 6-digit SAS code (`Role: BlindReplica`). On macOS, install as a boot-time `launchd` daemon using [deploy/macos/README.md](deploy/macos/README.md).
3. **Additional Desktops (Trusted Peers):** Install the desktop app on your other machines, pick **Join Vault**, and paste a **Trusted Device** pairing offer generated from an existing trusted peer.
4. **Android Phone (On-Demand Mobile):** Sideload `freeflow-android-debug.apk`, tap **Scan Pairing QR Code**, verify the 6-digit SAS code, and push text or media from any app via the **Android Share Sheet**.

> [!TIP]
> On Linux servers, run `freeflowd --data-dir /var/lib/freeflow run` under `systemd`; on macOS servers, use [deploy/macos/install-launchd.sh](deploy/macos/install-launchd.sh).

---

## How It Works

```mermaid
flowchart LR
    DesktopA["Desktop A\nTauri v2 · Full Replica\n(TrustedPeer)"] <-->|"QUIC + Mutual Ed25519 TLS 1.3\n+ XChaCha20 E2EE"| Relay["Home Server\nfreeflowd · Blind Replica\n(Zero Vault Keys)"]
    DesktopB["Desktop B\nTauri v2 · Full Replica\n(TrustedPeer)"] <-->|"QUIC + E2EE"| Relay
    DesktopA <-->|"Direct P2P\nwhen both online"| DesktopB
    Android["Android Phone\nKotlin/Compose · On-Demand\n(TrustedPeer)"] <-->|"QUIC + E2EE"| Relay
```

Every mutation across the mesh is an Ed25519-signed `SignedEvent` serialized canonically with `postcard` into a local SQLite WAL event log (`events`), converging deterministically via a CRDT-like state machine:

| Peer Role | Sync Policy | Holds Vault `EpochKey` | Can Mutate Feed | Purpose |
| --- | --- | :---: | :---: | --- |
| `TrustedPeer` (Desktop) | `FullReplica` | Yes | Yes | Mirrors all snippets, thumbnails, and `1 MiB` blob chunks eagerly |
| `BlindReplica` (`freeflowd`) | `FullReplica` | **No** | **No** (read-only mirror) | Always-on encrypted store-and-forward relay for offline catch-up |
| `TrustedPeer` (Android) | `OnDemand` | Yes | Yes | Syncs metadata + thumbnails eagerly; downloads large files on demand with cache eviction |

Wire RPCs run over length-prefixed `postcard` frames on QUIC (`freeflow/1` ALPN): `SyncEvents`, `PushEvents`, `RequestChunk`, and `PairingHandshake`. Full protocol details live in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

---

## Security & Cryptography

FreeFlow uses **defense-in-depth**: Tailscale WireGuard encrypts the network tunnel, and FreeFlow enforces independent application-layer cryptography and mutual authentication on top.

| Layer | Primitive | Guarantees |
| --- | --- | --- |
| **Device Identity & Events** | Ed25519 (`ed25519-dalek`) | Domain-separated signatures (`freeflow-v1:event:`) and mutual TLS 1.3 peer certs (`DeviceId == raw Ed25519 pubkey`) |
| **Pairing & Epoch Wrap** | X25519 + HKDF-SHA256 | Ephemeral-static key agreement binding `vault_id` and `epoch` in salt and AAD |
| **Item & DEK Encryption** | XChaCha20-Poly1305 | Unique 256-bit DEK per item bound to `(item_id, epoch)` AAD |
| **Chunked Media Blobs** | BLAKE3 + `1 MiB` XChaCha20 | Deterministic keyed nonces `(dek, item_id, index, is_final)` preventing reordering or truncation |
| **Disaster Recovery** | Argon2id (`64 MiB`, `t=3`, `p=1`) | OWASP-parameterized KDF wrapping the root backup under a checksummed Base32 Recovery Key |
| **Memory Hygiene** | `zeroize` | Secret key material zeroized on drop across Rust crates |

### OS Clipboard Privacy Suppression

| Platform | Privacy Flag Applied on Copy |
| --- | --- |
| **Windows** | `ExcludeClipboardContentFromMonitorProcessing` + `CanIncludeInClipboardHistory = 0` (`Win+V` & Cloud Sync hidden) |
| **macOS** | `org.nspasteboard.ConcealedType` & `org.nspasteboard.TransientType` |
| **Android 13+** | `ClipDescription.EXTRA_IS_SENSITIVE` (redacts system clipboard preview popup) |

Read the complete threat model and distributed-systems caveats (offline burn eventual consistency, pre-revocation cache retention) in [SECURITY.md](SECURITY.md).

---

## `freeflowd` CLI Reference

`freeflowd` is the standalone headless daemon and CLI in [`crates/freeflow-daemon`](crates/freeflow-daemon). Global flag: `--data-dir <PATH>` (env: `FREEFLOW_DATA_DIR`, defaults to `~/Library/Application Support/FreeFlow` on macOS and `~/.local/share/freeflow` on Linux).

| Command | Purpose | Key Flags / Env Vars |
| --- | --- | --- |
| `freeflowd init` | Initialize a new admin vault & print the Recovery Key | `--name`, `--bind` (`FREEFLOW_BIND_ADDR`), `--advertise-addr` (`FREEFLOW_ADVERTISE_ADDR`) |
| `freeflowd pair` | Join an existing vault from JSON, `@file`, or stdin (`-`) | `--offer`, `--name`, `--bind`, `--advertise-addr` |
| `freeflowd run` | Run background QUIC sync & TTL expiry sweeper loop | `--bind`, `--advertise-addr`, `--sync-interval-secs` (30), `--sweep-interval-secs` (60) |
| `freeflowd status` | Inspect SQLite WAL identity, peers, and chunks safely while running | `--json` |
| `freeflowd serve-offer` | Temporarily listen on a Trusted node to emit a pairing offer | `--role <blind-replica\|trusted>`, `--ttl-secs` (300), `--wait-secs` (300) |

```bash
# Check live daemon status without interrupting the running background service
freeflowd --data-dir "/var/lib/freeflow" status --json
```

---

## Building from Source

<details>
<summary><strong>Workspace Layout (Crates, Apps, and Deployment)</strong></summary>

```text
freeflow/
├── crates/
│   ├── freeflow-crypto/       # Ed25519, X25519, XChaCha20-Poly1305, BLAKE3, Argon2id, zeroize
│   ├── freeflow-core/         # SQLite WAL event log, CRDT burn state, 1 MiB chunks, QUIC mesh, thumbnails
│   ├── freeflow-daemon/       # Headless freeflowd CLI & always-on Blind Replica daemon
│   ├── freeflow-desktop-core/ # Desktop controller, generation-guarded clipboard timer, QR SVG
│   └── freeflow-ffi/          # UniFFI bridge (cdylib + uniffi-bindgen) for Android Kotlin
├── apps/
│   ├── desktop/               # Tauri v2 + React + TypeScript + Tailwind (Inter & JetBrains Mono bundled)
│   └── android/               # Native Kotlin + Jetpack Compose + Share Sheet + ZXing QR scanner
├── deploy/macos/              # launchd LaunchDaemon/Agent plist templates & installer script
├── .github/workflows/         # Multi-OS CI (ci.yml) & tagged release builds (release.yml)
├── docs/ARCHITECTURE.md       # System design, signed events, and wire protocol spec
└── SECURITY.md                # Cryptographic boundaries and honest threat caveats
```

</details>

<details>
<summary><strong>Local Build & Test Commands</strong></summary>

```bash
# Rust workspace lints and integration tests (17 tests across crypto, mesh E2EE, daemon, FFI)
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Desktop React/TypeScript frontend
cd apps/desktop
npm ci
npx tsc --noEmit && npm run build

# Full Tauri desktop installer bundle (on Windows or macOS)
cd apps/desktop/src-tauri
cargo tauri build

# Android native FFI + Debug APK (requires Android NDK r27 & SDK 35)
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o apps/android/app/src/main/jniLibs build --release -p freeflow-ffi
cd apps/android && gradle assembleDebug
```

For headless macOS `launchd` installation instructions, see [deploy/macos/README.md](deploy/macos/README.md). For Android-specific setup, see [apps/android/README.md](apps/android/README.md).

</details>

---

## Roadmap

- [x] Core E2EE QUIC P2P mesh, Blind Replica mode, Burn-after-N copies, and Epoch revocation
- [x] Tauri v2 Desktop tray app (Windows & macOS) + native Kotlin/Compose Android app
- [x] Inline encrypted JPEG image thumbnails + Obsidian & Mint UI with local Inter & JetBrains Mono
- [ ] Encrypted local full-text search index over snippets and filenames
- [ ] Inline syntax-highlighted `.env` / code previews
- [ ] Standalone CLI send/receive companion (`freeflow send --burn 5m`)

## Contributing & License

Pull requests and security reports are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) for guidelines and [SECURITY.md](SECURITY.md) for reporting vulnerabilities.

Dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.
