# BDS Studio Android Port Plan

Status: planned follow-up; Windows Portable remains the active delivery target.

## Product direction
- Build Android as a second platform for the same unified BDS Studio product.
- Keep one application with Converter, Player, Video, Media Assembly and Settings workspaces.
- Reuse platform-neutral Rust/BDS engine code wherever technically compatible; do not fork codec behavior between desktop and Android.
- Build a touch-first Android UI separately from the Windows desktop UI.
- Preserve the existing `.bds` / BDS1 container and BDS4, BDS8 and BDS16 profile semantics. Do not introduce a replacement extension for the Android port.

## GitHub Actions build strategy
- Use GitHub Actions as the reproducible Android build environment; the user should not need Android Studio locally to compile.
- Add a dedicated Android workflow after the Windows release baseline is stable.
- Pin and document JDK, Android SDK, Gradle and NDK versions.
- Build and test debug APKs on pushes/pull requests; publish APKs as workflow artifacts.
- Add signed release APK/AAB builds only after release signing credentials are configured securely through GitHub Actions secrets. Never commit keystores or passwords.
- Test supported ABIs, initially arm64-v8a; add other ABIs only when dependencies and device support are validated.

## Porting sequence
1. Audit the Rust crates and identify platform-neutral code and desktop-only dependencies.
2. Establish an Android app shell and Gradle project.
3. Integrate the shared BDS engine through a maintained Rust/Android bridge (JNI or an equivalent supported approach).
4. Implement Android audio output, document access, background work and lifecycle handling.
5. Implement BDS Converter and Player, then metadata/artwork/lyrics.
6. Port Video and Media Assembly using Android-compatible media APIs or a validated FFmpeg strategy.
7. Add automated tests and physical-device playback/export qualification.
8. Produce a release APK and, if distribution requires it, an AAB.

## Release gates
- Windows Portable remains the priority until its build, packaged FFmpeg/FFprobe, media assembly and regression suite are stable.
- Do not claim Android parity until every advertised module is implemented and tested on real devices.
- Do not claim bit-perfect output without device-specific output-path verification.
- Do not claim BDS16 quality qualification without real-music testing and listening/measurement evidence.
- MP4 BDS-native audio mapping must be formally specified and validated independently of the Android UI.

## Current status
This document records the agreed future direction only. No Android project, APK workflow or Android binary is claimed to exist yet.
