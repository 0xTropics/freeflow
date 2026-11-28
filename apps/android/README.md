# FreeFlow Android App

Native Kotlin + Jetpack Compose client backed by `crates/freeflow-ffi` via UniFFI.

## Features
- **Android Share Sheet (`ShareReceiverActivity`):** Share text, links, photos, videos, or any file directly from any Android app into your encrypted mesh.
- **Tiered On-Demand Sync:** Metadata and snippets sync eagerly; media >5 MiB stays `RemoteOnly` until downloaded, with 1-tap local cache eviction.
- **Clipboard Hygiene:** Marks copied secrets with `ClipDescription.EXTRA_IS_SENSITIVE` (Android 13+) and auto-clears after 45s.
- **QR Onboarding:** Scan a QR pairing offer from your Desktop app via ZXing and verify the 6-digit SAS code.

## Building Locally (with Android NDK & SDK)

```bash
# 1. Cross-compile native Rust libraries into jniLibs
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o apps/android/app/src/main/jniLibs build --release -p freeflow-ffi

# 2. Build debug/release APK via Gradle
cd apps/android
gradle assembleDebug
```
