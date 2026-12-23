#!/usr/bin/env python3
"""Extract the user's own TSUKIHIME NSP into NCAs, update exefs and merged romfs.

Run with python -m vita_asset_pipeline.extract_tsukihime INPUT --work-dir DIR.

The NSP is a merged base+update PFS0. hactool handles the update BKTR through
`--basenca=<base program NCA>` while extracting the update program's romfs, which
is the merged base+update romfs. Keys are read from the Ryujinx installation and
are only passed on the hactool command line; they are never copied or logged.
"""
from __future__ import annotations

import argparse
from functools import partial
import json
import re
import time
from pathlib import Path

from .cli import default_keys
from .dependencies import tool_path
from .switch import PROGRAM_ID, hactool, write_json

BASE_BUILD_ID = "b825b1746fa69a0a"
UPDATE_BUILD_ID = "d10d239aade1d526"
UPDATE_VERSION = 65536


def extract_ncas(nsp, work, run):
    nca_dir = work / "nca"
    nca_dir.mkdir(parents=True, exist_ok=True)
    print("=== hactool: extracting PFS0 entries (NCAs) ===", flush=True)
    run(["-t", "pfs0", "-x", "--outdir=nca", str(nsp)], "pfs0-extract.log")


def nca_info(work, run):
    """Read NCA metadata and inspect each Program NSO before pairing updates."""
    records = []
    for path in sorted((work / "nca").glob("*")):
        if path.suffix not in (".nca", ".tik", ".cert"):
            continue
        if path.suffix != ".nca":
            continue
        text = run(["-t", "nca", "-i", f"nca/{path.name}"], f"nca-info-{path.name[:16]}.log")
        record = {"file": path.name, "bytes": path.stat().st_size,
                  "sha256": sha256(path)}
        title = re.search(r"Title ID:\s*([0-9a-fA-F]{16})", text)
        kind = re.search(r"Content Type:\s*(.+)", text)
        program_id = re.search(r"Program Id:\s*([0-9a-fA-F]{16})", text, re.IGNORECASE)
        record["title_id"] = title.group(1).lower() if title else None
        record["content_type"] = kind.group(1).strip() if kind else None
        record["program_id"] = program_id.group(1).lower() if program_id else None
        if (record["content_type"] or "").strip().lower() == "program":
            exefs_name = "nca-exefs-" + Path(record["file"]).stem
            run(["-t", "nca", "--exefsdir=" + exefs_name,
                 f"nca/{record['file']}"], f"exefs-{Path(record['file']).stem[:16]}.log")
            record["build_id"] = read_build_id(work / exefs_name)
        records.append(record)
        print(record, flush=True)
    return records


def sha256(path):
    import hashlib
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(8 * 1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def read_build_id(exefs_dir):
    """Read the NSO Build ID from an NCA's extracted ExeFS."""
    executable = exefs_dir / "main"
    if not executable.is_file():
        raise ValueError(f"missing extracted Program main: {executable}")
    with executable.open("rb") as stream:
        header = stream.read(0x60)
    if len(header) < 0x48 or header[:4] != b"NSO0":
        raise ValueError(f"Program main is not a valid NSO: {executable}")
    return header[0x40:0x48].hex()


def choose_programs(records):
    """Select the verified base/update pair by Title ID and executable identity."""
    programs = [r for r in records
                if (r["content_type"] or "").strip().lower() == "program"]
    target = [r for r in programs if (r["title_id"] or "").lower() == PROGRAM_ID]
    if not target:
        found = ", ".join(sorted({r["title_id"] or "unknown" for r in programs})) or "none"
        raise ValueError(f"no TSUKIHIME Program NCA for Title ID {PROGRAM_ID}; found {found}")
    if len(target) > 2:
        raise ValueError(f"expected one base and at most one update Program NCA; found {len(target)}")

    by_build = {}
    for record in target:
        build = record.get("build_id")
        if not build:
            raise ValueError(f"could not read NSO main Build ID from {record['file']}")
        if build in by_build:
            raise ValueError(f"duplicate Program NCA Build ID {build}: {by_build[build]['file']} and {record['file']}")
        by_build[build] = record

    base = by_build.get(BASE_BUILD_ID)
    update = by_build.get(UPDATE_BUILD_ID)
    if base is None:
        found = ", ".join(sorted(by_build)) or "none"
        raise ValueError(f"unsupported base program Build ID; expected {BASE_BUILD_ID}, found {found}")
    if update is None:
        found = ", ".join(sorted(by_build)) or "none"
        raise ValueError(f"required update {UPDATE_VERSION} is missing; expected Build ID {UPDATE_BUILD_ID}, found {found}")
    return base, update


def extract_exefs(program, name, work, run):
    out = work / name
    if out.exists():
        print(f"{name} already exists; reusing (delete to refresh)", flush=True)
        return out
    out.mkdir(parents=True, exist_ok=True)
    run(["-t", "nca", "--exefsdir=" + name, f"nca/{program['file']}"], f"exefs-{name}.log")
    return out


def extract_romfs(base, update, work, run):
    romfs = work / "romfs"
    romfs.mkdir(parents=True, exist_ok=True)
    print(f"=== merged romfs: update program {update['file']} + base {base['file']} ===", flush=True)
    run(["-t", "nca", "--basenca=" + f"nca/{base['file']}",
         "--romfsdir=romfs", f"nca/{update['file']}"], "romfs-merge.log")


def inventory(nsp, work, records, base, update):
    romfs = work / "romfs"
    files = [p for p in romfs.rglob("*") if p.is_file()]
    entries = []
    total = 0
    for path in files:
        size = path.stat().st_size
        total += size
        entries.append({"path": path.relative_to(romfs).as_posix(), "bytes": size})
    entries.sort(key=lambda e: e["bytes"], reverse=True)
    manifest = {
        "nsp": str(nsp),
        "nsp_bytes": nsp.stat().st_size,
        "ncas": records,
        "base_program": base,
        "update_program": update,
        "exefs_build_id_base": base.get("build_id"),
        "exefs_build_id_update": update.get("build_id"),
        "program_id": PROGRAM_ID,
        "update_version": UPDATE_VERSION,
        "knife_overseas_build_id": "d10d239aade1d526",
        "romfs_files": len(files),
        "romfs_bytes": total,
        "romfs_top": entries[:80],
        "has_w_allpac_nam": (romfs / "w_allpac.nam").is_file(),
        "language_assets": {
            "japanese": (romfs / "ja").is_dir(),
            "simplified_chinese": (romfs / "zc").is_dir(),
            "traditional_chinese": (romfs / "zt").is_dir(),
            "english_movie": any(romfs.joinpath("movie").glob("*_en.mp4")),
        },
    }
    write_json(work / "inventory.json", manifest)
    return manifest


def logged_hactool(executable, keys, work, args, log_name):
    started = time.monotonic()
    result = hactool(executable, keys, work, Path("logs") / log_name, *args)
    print(f"[{log_name}] elapsed={time.monotonic() - started:.1f}s", flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path, help="the supported TSUKIHIME base + required update NSP")
    parser.add_argument("--work-dir", type=Path, required=True)
    parser.add_argument("--keys", type=Path)
    parser.add_argument("--hactool")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--nca-only", action="store_true")
    modes.add_argument("--romfs-only", action="store_true")
    args = parser.parse_args()
    work = args.work_dir.resolve()
    nsp = args.input
    if nsp.suffix.lower() != ".nsp" or not nsp.is_file():
        parser.error("input must be a local NSP file")

    try:
        keys = (args.keys or default_keys()).expanduser().resolve(strict=True)
        executable = tool_path(args.hactool, "hactool")
        (work / "logs").mkdir(parents=True, exist_ok=True)
        run = partial(logged_hactool, executable, keys, work)
        nsp = nsp.resolve()
        if not args.romfs_only:
            extract_ncas(nsp, work, run)
        records = nca_info(work, run)
        base, update = choose_programs(records)
        print(f"base program   = {base['file']} ({base['bytes']:,} B)")
        print(f"update program = {update['file']} ({update['bytes']:,} B)")
        if not args.nca_only:
            extract_exefs(base, "exefs-base", work, run)
            extract_exefs(update, "exefs-update", work, run)
            extract_romfs(base, update, work, run)
        romfs = work / "romfs"
        required = ("w_allpac.mrg", "w_allui.mrg", "script_text.mrg", "allscr.mrg")
        missing = [name for name in required if not (romfs / name).is_file()]
        if missing:
            raise ValueError("merged RomFS is missing required game resources: " + ", ".join(missing))
        language_assets = {
            "japanese": (romfs / "ja").is_dir(),
            "simplified_chinese": (romfs / "zc").is_dir(),
            "traditional_chinese": (romfs / "zt").is_dir(),
            "english_movie": any(romfs.joinpath("movie").glob("*_en.mp4")),
        }
        missing_languages = [name for name, found in language_assets.items() if not found]
        if missing_languages:
            raise ValueError("source RomFS is missing expected language assets: " + ", ".join(missing_languages))
        manifest = inventory(nsp, work, records, base, update)
        print(json.dumps({key: manifest[key] for key in
                          ("program_id", "update_version", "exefs_build_id_base",
                           "exefs_build_id_update", "romfs_files", "romfs_bytes",
                           "has_w_allpac_nam", "language_assets")}, indent=2), flush=True)
        print("done", flush=True)
    except (OSError, ValueError, RuntimeError) as error:
        parser.exit(1, f"Extraction failed: {error}\n")


if __name__ == "__main__":
    main()
