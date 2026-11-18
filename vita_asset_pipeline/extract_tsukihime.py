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
from .switch import hactool, write_json

def extract_ncas(nsp, work, run):
    nca_dir = work / "nca"
    nca_dir.mkdir(parents=True, exist_ok=True)
    print("=== hactool: extracting PFS0 entries (NCAs) ===", flush=True)
    run(["-t", "pfs0", "-x", "--outdir=nca", str(nsp)], "pfs0-extract.log")


def nca_info(work, run):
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
        record["title_id"] = title.group(1) if title else None
        record["content_type"] = kind.group(1).strip() if kind else None
        record["program_id"] = program_id.group(1) if program_id else None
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


def choose_programs(records):
    programs = [r for r in records if (r["content_type"] or "").lower().startswith("program")]
    if not programs:
        raise SystemExit("no program NCA found")
    programs.sort(key=lambda r: r["bytes"], reverse=True)
    base = programs[0]
    update = programs[1] if len(programs) > 1 else programs[0]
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


def build_id(exefs_dir):
    main = exefs_dir / "main"
    if not main.is_file():
        return None
    with main.open("rb") as stream:
        header = stream.read(0x60)
    if header[:4] != b"NSO0":
        return None
    return header[0x40:0x48].hex()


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
        "exefs_build_id_base": build_id(work / "exefs-base"),
        "exefs_build_id_update": build_id(work / "exefs-update"),
        "knife_overseas_build_id": "d10d239aade1d526",
        "romfs_files": len(files),
        "romfs_bytes": total,
        "romfs_top": entries[:80],
        "has_w_allpac_nam": (romfs / "w_allpac.nam").is_file(),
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
    parser.add_argument("input", type=Path, help="merged base and update NSP")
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
        manifest = inventory(nsp, work, records, base, update)
        print(json.dumps({key: manifest[key] for key in
                          ("exefs_build_id_base", "exefs_build_id_update",
                           "knife_overseas_build_id", "romfs_files", "romfs_bytes",
                           "has_w_allpac_nam")}, indent=2), flush=True)
        print("done", flush=True)
    except (OSError, ValueError, RuntimeError) as error:
        parser.exit(1, f"Extraction failed: {error}\n")


if __name__ == "__main__":
    main()
