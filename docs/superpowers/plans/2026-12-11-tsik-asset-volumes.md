# Tsukihime Vita asset containers implementation plan

**Goal:** Produce and directly read three transferable asset volumes without extracting them or altering saves.

**Architecture:** Deterministic Python writer/verifier, bounded Rust virtual asset opens, existing Vita media paths with virtual range support.

**Tech Stack:** Python stdlib, Rust, VitaSDK AvPlayer callbacks.

**Spec:** `docs/superpowers/specs/2026-12-11-tsik-asset-volumes.md`

- [x] Add pack, corruption and seek tests. Run against unimplemented code to record RED.
- [x] Implement the offline writer/verifier in `vita_asset_pipeline/pack_volumes.py` and pack reader in `knife/knife-core/src/asset_pack.rs`.
- [x] Route logical resource opens through `file_io.rs`; connect Vita startup diagnostics and direct media streaming; verify no loose fallback or save routing.
- [x] Check the real 109-file pack against loose data, run host tests, build and inspect the Vita VPK from a separate local build tree. Clearly state the remaining hardware checks.

Local verification: 4 Python tests, 316 Rust host tests (including the real-pack reader smoke), all 109 loose and packed member SHA-256 checks, all three volume digests, and the Tsukihime Vita cross-build and static VPK checks passed. No emulator or hardware run. Verify title/scene transitions, voice/BGM, MP4 playback/seek, missing-volume diagnostics and save/load on a device before considering gameplay validated.
