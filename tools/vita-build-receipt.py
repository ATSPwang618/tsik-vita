"""Record actual built artifacts and selected tool identities (never runtime proof)."""
import datetime
import hashlib
import json
import os
import re
import struct
import subprocess
import sys
import zipfile
from pathlib import Path

root, output = map(Path, sys.argv[1:3])
toolchain, target = sys.argv[3:5]
mode = sys.argv[5] if len(sys.argv) > 5 else "platform"
release = os.environ.get("KNIFE_VITA_BUILD_KIND") == "release"
title_id = os.environ.get("KNIFE_VITA_TITLE_ID", "KNIF00270")
tsukihime = os.environ.get("KNIFE_VITA_VARIANT", "tsukihime540") == "tsukihime540"
native540 = title_id in ("KNIF00540", "KNIF00541") or (mode == "game" and os.environ.get("KNIFE_VITA_VARIANT", "tsukihime540") in ("native540", "tsukihime540"))
data_root = ("ux0:data/TSUKIHIME-RE" if tsukihime else
             "ux0:data/knife-woh-540p" if native540 else "ux0:data/knife-woh")
profile = root / ("knife/knife-platform-vita/src/asset_profile_tsukihime_540p.rs" if tsukihime else
                  "knife/knife-platform-vita/src/asset_profile_540p.rs" if native540 else
                  "knife/knife-platform-vita/src/asset_profile_270p.rs")
manifest_sha = re.search(r"External manifest SHA-256: ([a-f0-9]{64})", profile.read_text()).group(1)
if mode not in ("platform", "gxm", "image", "effects", "audio", "pipeline", "text", "audio-mixer", "game", "movie", "compressed", "ui-color"):
    raise ValueError("unsupported DEV build mode")


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def sfo_attribute2(path):
    """Decode ATTRIBUTE2 from a param.sfo so a receipt never guesses the memory mode."""
    data = path.read_bytes()
    magic, _version, key_table, data_table, count = struct.unpack_from("<IIIII", data, 0)
    if magic != 0x46535000:
        return None
    for i in range(count):
        key_offset, _fmt, _len, _max, _offset = struct.unpack_from("<HHIII", data, 20 + i * 16)
        start = key_table + key_offset
        end = data.find(b"\x00", start)
        if end < 0:
            continue
        if data[start:end] != b"ATTRIBUTE2":
            continue
        return struct.unpack_from("<I", data, data_table + _offset)[0]
    return None


artifacts = [{"path": str(p.relative_to(root)), "bytes": p.stat().st_size, "sha256": sha256(p)}
             for p in sorted(output.iterdir()) if p.is_file() and not p.name.endswith("-build.json")]
package_contents = []
for path in sorted(output.glob("*.vpk")):
    with zipfile.ZipFile(path) as package:
        package_contents.append({
            "path": path.relative_to(root).as_posix(),
            "files": [{"path": entry.filename, "bytes": entry.file_size,
                       "sha256": hashlib.sha256(package.read(entry)).hexdigest()}
                      for entry in sorted(package.infolist(), key=lambda entry: entry.filename)
                      if not entry.is_dir()],
        })
tools = {}
for name in ["arm-vita-eabi-gcc", "arm-vita-eabi-strip", "vita-elf-create", "vita-make-fself", "vita-mksfoex", "vita-pack-vpk"]:
    path = Path(subprocess.check_output(["which", name], text=True).strip()).resolve()
    tools[name] = {"path": str(path), "sha256": sha256(path)}
sources = []
for base in (root / 'knife/knife', root / 'knife/knife-render', root / 'knife/knife-core',
             root / 'knife/knife-audio', root / 'knife/knife-render-api', root / 'knife/knife-perf',
             root / 'knife/knife-platform-vita', root / 'knife/vita'):
    sources.extend(p for p in base.rglob('*') if p.is_file()
                   and (p.name == 'CMakeLists.txt' or p.suffix in ('.rs', '.c', '.h', '.toml', '.cg', '.gxp', '.gxpinc', '.sh', '.def', '.inc'))
                   and not any(part in ('target', '.work', '.git') for part in p.relative_to(base).parts))
# Embedded tables and filenames affect the binary identity too.
sources.extend(p for p in (root / "knife/knife/data").rglob("*") if p.is_file())
# PNG/XML files affect the VPK identity even when no Rust or C source changes.
sources.extend(p for p in (root / 'knife/vita/sce_sys').rglob('*') if p.is_file())
sources += [root / 'knife/Cargo.toml', root / 'knife/Cargo.lock',
            root / 'knife/rust-toolchain.toml', root / 'tools/build-vita.py',
            root / 'tools/build-vita.sh', root / 'tools/vita-build-receipt.py', root / 'tools/check-vita-package.py',
            root / 'tools/sanitize-vita-elf.py',
            root / 'tools/generate-runtime-shaders.py', root / 'tools/compile-vita-offline-shaders.py',
            root / 'doc/evidence/offline-shaders.json', root / 'tools/test_offline_shaders.py']
# Asset regeneration is independent of compiling the checked-in metadata. Its
# tools are recorded when present, never required as hidden packaging inputs.
sources.extend(root / 'tools' / name for name in (
    'vita_image_metadata.py',
    'migrate-vita-native-color.py', 'native-color-blocks.c', 'generate_vita_asset_profile_540.py',
    'repair-tsukihime-assets.py', 'compact_media.py',
    'make-tsukihime-ja-zc.py', 'test_tsukihime_bilingual.py', 'verify-tsukihime-runtime-assets.py',
    'stabilize-tsukihime-assets.py', 'test_tsukihime_stability.py',
    'prepare_vita_ui_ranges.py', 'test_prepare_vita_ui_ranges.py',
    'generate-ps-operation-shaders.py', 'generate-material-variants.py',
    'build-tsukihime-display-tier.py', 'verify-tsukihime-display-tier.py',
    'test_tsukihime_display_tier.py', 'apply-tsukihime-quality.py',
    'rebuild-tsukihime-quality.py', 'restore_tsukihime_quality.py',
    'split-vita-mrg.py', 'generate-vita-live-alpha-coverage.py', 'compile-vita-normal-multiply.py',
    'export-tsukihime-images.py', 'image-export-gxt.rs',
    'test_rebuild_tsukihime_quality.py', 'test_export_tsukihime_images.py',
) if (root / 'tools' / name).is_file())
sources.extend(p for p in (root / 'vita_asset_pipeline').glob('*')
               if p.is_file() and p.suffix in ('.py', '.txt'))
asset_entrypoint = root / 'prepare-tsukihime-vita.py'
if asset_entrypoint.is_file():
    sources.append(asset_entrypoint)
sources.extend(p for p in (root / "knife/vita/vendor").rglob("*") if p.is_file())
source_files = [{"path": p.relative_to(root).as_posix(), "bytes": p.stat().st_size, "sha256": sha256(p)}
                for p in sorted(set(sources))]
cache_abi = int(re.search(r"CACHE_ABI = ([0-9]+)", (root / "knife/vita/runtime_shaders.c").read_text()).group(1))
compiler_policy = int(re.search(r"KV_SHADER_COMPILER_POLICY ([0-9]+)", (root / "knife/vita/shader_extensions.h").read_text()).group(1))
optimization_source = (root / "knife/knife-perf/src/optimizations.rs").read_text()
optimization_bits = {
    name.lower().replace("_", "-"): int(bit)
    for name, bit in re.findall(r"pub const ([A-Z0-9_]+)\s*:\s*u64\s*=\s*1u64\s*<<\s*([0-9]+)", optimization_source)
}
optimization_values = {name.upper().replace("-", "_"): 1 << bit
                       for name, bit in optimization_bits.items()}
# Derive both presets from the Rust definitions instead of maintaining a second
# feature list in the receipt. Accept only these symbolic OR expressions.
for name in ("IMPLEMENTED", "HARDWARE_TEST"):
    expression = re.search(r"pub const " + name + r"\s*:\s*u64\s*=\s*(.*?);",
                           optimization_source, re.DOTALL).group(1)
    value = 0
    for term in re.sub(r"//[^\n]*", "", expression).split("|"):
        value |= optimization_values[term.strip()]
    optimization_values[name] = value
hardware_test_profile = re.search(r'pub const HARDWARE_TEST_PROFILE: &str = "([^"]+)"',
                                 optimization_source).group(1)
features_source = re.search(r"pub const FEATURES:.*?=\s*&\[(.*?)\];", optimization_source, re.DOTALL).group(1)
optimization_features = [(name, optimization_values[symbol]) for name, symbol in
                         re.findall(r'\("([a-z0-9-]+)",\s*([A-Z][A-Z0-9_]+)\)', features_source)]
feature_values = dict(optimization_features)
default_profile = os.environ.get("KNIFE_VITA_OPTIMIZATIONS", hardware_test_profile)
r6_shipped_profile = re.search(r'const R6_SHIPPED_PROFILE: &str = "([^"]+)";', optimization_source).group(1)
r7_suffix = re.search(r'const R7_PROFILE_SUFFIX: &str = "([^"]+)";', optimization_source).group(1)
r8_suffix = re.search(r'const R8_PROFILE_SUFFIX: &str = "([^"]+)";', optimization_source).group(1)
r9_suffix = re.search(r'const R9_PROFILE_SUFFIX: &str = "([^"]+)";', optimization_source).group(1)
r10_suffix = re.search(r'const R10_PROFILE_SUFFIX: &str = "([^"]+)";', optimization_source).group(1)
r7_shipped_profile = r6_shipped_profile + r7_suffix
r8_shipped_profile = r7_shipped_profile + r8_suffix
r9_shipped_profile = r8_shipped_profile + r9_suffix
legacy_profiles = []
if default_profile.strip() == hardware_test_profile:
    legacy_profiles = ["all", "all ps-all-operations", "all ps-full-material"]
elif default_profile.strip() == r7_shipped_profile:
    legacy_profiles = [r6_shipped_profile]
elif default_profile.strip() == r8_shipped_profile:
    legacy_profiles = [r6_shipped_profile, r7_shipped_profile]
elif default_profile.strip() == r9_shipped_profile:
    legacy_profiles = [r6_shipped_profile, r7_shipped_profile, r8_shipped_profile]
elif default_profile.strip() == r9_shipped_profile + r10_suffix:
    legacy_profiles = [r6_shipped_profile, r7_shipped_profile, r8_shipped_profile, r9_shipped_profile]
default_mask = 0
for token in filter(None, re.split(r"[\s,]+", default_profile)):
    if token == "baseline":
        default_mask = 0
    elif token == "all":
        default_mask = optimization_values["IMPLEMENTED"]
    elif token == hardware_test_profile:
        default_mask = optimization_values["HARDWARE_TEST"]
    else:
        remove = token.startswith("-")
        name = token[1:] if remove else token
        if name not in feature_values:
            raise ValueError("unknown optimization " + name)
        default_mask = default_mask & ~feature_values[name] if remove else default_mask | feature_values[name]
if default_mask & feature_values["rt-scenes-2"] and default_mask & feature_values["rt-scenes-4"]:
    raise ValueError("rt-scenes-2 and rt-scenes-4 are mutually exclusive")
if default_mask & (feature_values["async-submit"] | feature_values["compact-stream"]) and not default_mask & feature_values["batch-arena"]:
    raise ValueError("async-submit and compact-stream require batch-arena")
if default_mask & (feature_values["dependency-graph"] | feature_values["source-rename"]) and (
        default_mask & (feature_values["batch-arena"] | feature_values["async-submit"]) !=
        feature_values["batch-arena"] | feature_values["async-submit"]):
    raise ValueError("dependency-graph and source-rename require batch-arena and async-submit")
receipt = {"built_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
           "target": target, "rust_toolchain": toolchain,
           "build_tag": os.environ.get("KNIFE_BUILD_TAG"),
           "performance_sink": "sceClibPrintf",
           "performance_transport": {"writer": "bounded background worker", "queue_batches": 3,
               "queue_bytes": 196608, "max_batch_bytes": 98304,
               "banks": "changed cumulative; full every6 windows or after observed transport failure",
               "loss": "whole-window drops counted; cumulative counters recover, histograms/hotspots do not"},
           "vita_cache_policy": {"newlib_heap_bytes": 268435456,
               "cpu_source_owner_bytes": 67108864, "cpu_graded_bytes": 33554432,
               "cpu_grade_base_bytes": 3145728, "cpu_sound_prepare_reserve_bytes": 41943040,
               "cpu_sound_prepared_bytes": 16777216, "cpu_ui_pass_cache_bytes": 262144,
               "gpu_deferred_bytes": 58720256, "gpu_text_bytes": 4194304 if tsukihime else 12582912,
               "gpu_text_entries": 16 if tsukihime else 32, "gpu_target_ring_bytes": 0 if tsukihime else 6291456,
               "gpu_group_bytes": 4194304 if tsukihime else 12582912, "gpu_movie_frame_bytes": 3145728,
               "gpu_total_with_jpeg_bytes": 109051904,
               "admission": "physical storage reservation; typed bounded native retry and game cache escalation; pinned frame owners",
               "text_cache": "exact quad signatures, typing segments then finished-run promotion; native540p bbox, extra RGBA8 rounding may differ slightly",
               "fixed_language_id": 2 if native540 and not tsukihime else None,
               "default_language_id": 2 if tsukihime else None,
               "selectable_language_ids": [2, 0] if tsukihime else None,
               "cpu_sound_cache_bytes": 16777216,
               "language_png_decode": "selected rows; unchanged 960x1080 output / 4.25MiB working bounds",
               "movie_owner": "one persistent native owner; bounded nonblocking main commands, GPU-completed native-frame leases",
               "gpu_stage_prefix_bytes": 0 if tsukihime else 3145728,
               "resource_demand": "STCH poll/PC-preserving; 10s request deadline; legacy waits bounded",
               "glyph_upload": "whole message prewarm to cropped immutable R8 pages, normally256px wide,2MiB native-charge pool/font",
               "cpu_pressure_headroom_bytes": 33554432, "cpu_target_headroom_bytes": 50331648,
               "cpu_hot_ui_soft_priority_bytes": 25165824,
               "gpu_optional_cache_spare_bytes": 8388608 if tsukihime else 1048576,
               "gpu_pressure_headroom_bytes": 16777216 if tsukihime else 8388608,
               "story_rgba_pitch_limit_bytes": 524288 if tsukihime else None,
               "audio_stream_channels": 8, "audio_stream_queued_blocks": 10,
               "audio_bgm_queued_blocks": 50, "audio_bgm_pool_blocks": 52,
               "audio_bgm_prefetch_ms": 1000, "audio_bgm_pcm_pool_bytes": 399360,
               "audio_stream_pcm_pool_ceiling_bytes": 3194880},
           "optimization_profile": {"default": default_profile,
               "default_mask": default_mask,
               "default_features": [name for name, bit in optimization_features if default_mask & bit],
               "file": "optional optimization-profile.txt in external data root",
               "features": [name for name, _ in optimization_features],
               "legacy_stock_profiles": legacy_profiles,
               "batch_dependencies": ["async-submit", "compact-stream"],
               "graph_and_rename_dependencies": ["batch-arena", "async-submit"]},
           "runtime_shader_cache": {"root": (None if tsukihime else "ux0:/data/knife-vita/shader-cache"), "abi": cache_abi, "entry_abi": 2,
               "color_contract": "encoded-unorm8-uchar4", "asset_gxt_codec": 9,
               "compiler_policy": compiler_policy, "extensions_archive_sha256": sha256(root / "knife/vita/vendor/shacccg-ext/libSceShaccCgExt.a"),
               "source_sha256": re.search(r'SOURCE_SHA256 "([a-f0-9]{64})"',
                   (root / "knife/vita/shaders/generated/runtime_source.h").read_text()).group(1),
               "execution": "embedded-offline-gxp" if tsukihime else "startup-compiler-cache",
               "normal_multiply_offline": tsukihime and
                   (root / "knife/vita/shaders/generated/normal_multiply.h").is_file(),
               "runtime_compilation": not tsukihime,
               "compiler_module_bundled": mode == "game" and not tsukihime,
               "compiler_module": ({"source": str(Path(os.environ.get("KNIFE_VITA_SHADER_COMPILER", str(root / "knife/vita/vendor/shacccg/libshacccg.suprx"))).relative_to(root))
                                     if Path(os.environ.get("KNIFE_VITA_SHADER_COMPILER", str(root / "knife/vita/vendor/shacccg/libshacccg.suprx"))).is_relative_to(root)
                                     else os.environ["KNIFE_VITA_SHADER_COMPILER"],
                   "path_in_vpk": "sce_module/libshacccg.suprx", "bytes": 1776523,
                   "sha256": "0c58b5d3e1cc47d9837b8c59ab6f3c299bfe7adf55a83f547d553f9fbb776552"} if mode == "game" and not tsukihime else None),
               "capability_validation_required": True},
           "performance_console_default": os.environ.get("KNIFE_PERF_CONSOLE") == "1",
           "quiet_build": os.environ.get("KNIFE_VITA_QUIET") == "1",
           "performance_console_forced_off": os.environ.get("KNIFE_VITA_QUIET") == "1",
           "build_kind": "release" if release else "dev",
           "diagnostics_enabled": os.environ.get("KNIFE_VITA_DEV_DIAGNOSTICS") == "1",
           "rustc": subprocess.check_output(["rustc", "+" + toolchain, "-vV"], text=True),
           "scope": ("Unbounded actual Game/Ui entry, direct GXM, code-fixed native 540p scene/composite; 960x544 scanout; hardware testing pending"
                     if release else "DEV actual Game/Ui native entry with a finite frame limit; not a final release"
                     if mode == "game" else f"DEV {mode} probe; runtime checks require actual Vita execution"),
           **({"feature": "vita-gxm", "features": ["vita-gxm"] + (["assets-540p"] if native540 else []) + (["tsukihime"] if tsukihime else []),
               "frame_limit": os.environ.get("KNIFE_VITA_DEV_MAX_FRAMES"),
               "asset_manifest_sha256": manifest_sha,
               "assets": f"external {data_root}/assets; no game assets in VPK",
               "resource_error_file": f"{data_root}/resource-error.json",
               "save_namespace": os.environ.get("KNIFE_VITA_SAVE_NAMESPACE", "development")}
              if mode == "game" else {}),
           **({"manifest": "knife/probes/vita-movie/Cargo.toml",
               "package": "knife-vita-movie-probe", "binary": "vita-movie-probe",
               "title_id": "KNIF00011",
               "target_cache": os.environ.get("CARGO_TARGET_DIR"),
               "assets": "external ux0:data/knife-woh/assets; exactly three existing MP4s; no game assets in VPK",
               "input_authority": "doc/vita-movie-probe-verification.json",
               "runtime_timeout_seconds": 60,
               "runtime_requirements": "strict single RESULT PASS, actual three active-stage captures, native teardown and requested renderer identity"}
              if mode == "movie" else {}),
           **({"title_id": os.environ.get("KNIFE_VITA_TITLE_ID", "KNIF00540"),
               "physical_canvas": [960, 540],
               "fixed_render_resolution": {"source": "code", "configuration_read": False,
                                           "scene": [960, 540] if native540 else [480, 270],
                                           "composite": [960, 540]},
               "scene_pixels": [int(v) for v in os.environ.get("KNIFE_VITA_SCENE_PIXELS", "960,540").split(",")],
               "composite_pixels": [960, 540], "display": [960, 540],
               "script_coordinates": [1920, 1080],
               **({"param_sfo": {"path": str((output / "param.sfo").relative_to(root)),
                                 "sha256": sha256(output / "param.sfo"),
                                 "attribute2": sfo_attribute2(output / "param.sfo")}}
                  if (output / "param.sfo").is_file() else {})} if release else {}),
           "entrypoint": "tools/build-vita.sh", "tools": tools, "artifacts": artifacts,
           "package_contents": package_contents,
           "source_files": source_files,
           "runtime_verified": False, "hardware_verified": False}
variant_suffix = "-tsukihime-540p" if title_id == "KNIF00541" else "-540p" if title_id == "KNIF00540" else ""
path = output / f"vita-{mode}{'-release' if release else ''}{variant_suffix}-build.json"
path.write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print("Build receipt:", path)
