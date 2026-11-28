# Contributing to FreeFlow

Thanks for checking out FreeFlow!

## Workspace Structure

- `crates/freeflow-crypto` — Zero-I/O cryptographic primitives
- `crates/freeflow-core` — Event log, CRDT retention state machine, chunk store, QUIC P2P mesh
- `crates/freeflow-daemon` — Headless `freeflowd` Blind Replica binary & CLI
- `crates/freeflow-desktop-core` — Pure-Rust desktop controller & clipboard auto-clear coordinator
- `crates/freeflow-ffi` — UniFFI bridge generating Kotlin bindings for Android
- `apps/desktop` — Tauri v2 + React/TypeScript/Tailwind tray popup app
- `apps/android` — Kotlin + Jetpack Compose Android client

## Running Checks Locally

```bash
# Rust workspace lints & unit/integration tests
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Desktop frontend typecheck & Vite build
cd apps/desktop
npm ci
npx tsc --noEmit
npm run build
```

## Regenerating Android Kotlin Bindings

Whenever you change `#[uniffi::export]` signatures or `Ffi*` records in `crates/freeflow-ffi/src/lib.rs`, regenerate `freeflow_ffi.kt`:

```bash
cargo build -p freeflow-ffi --lib
cargo run -p freeflow-ffi --bin uniffi-bindgen -- generate \
  --library target/debug/libfreeflow_ffi.so \
  --language kotlin \
  --out-dir apps/android/app/src/main/java
```

## Security Issues

Please review [SECURITY.md](SECURITY.md) before modifying cryptographic envelopes, pairing, or Blind Replica authorization boundaries.
