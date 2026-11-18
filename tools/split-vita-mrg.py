#!/usr/bin/env python3
"""Prepare a Vita asset pack with the same archive offsets in 1 GiB MRG volumes."""
import argparse
import hashlib
import json
import re
import shutil
from pathlib import Path, PurePosixPath
from tempfile import TemporaryDirectory

from vita_image_metadata import VOLUME_BYTES, volume_name

MARKER = "vita-540p-assets.json"
CHUNK_BYTES = 4 * 1024 * 1024


def split_archive(source, destination, archive, original):
    digest = hashlib.sha256()
    parts = []
    remaining = original["bytes"]
    with source.open("rb") as stream:
        while remaining:
            name = volume_name(archive, len(parts))
            size = min(remaining, VOLUME_BYTES)
            volume_digest = hashlib.sha256()
            with (destination / name).open("xb") as part:
                pending = size
                while pending:
                    block = stream.read(min(pending, CHUNK_BYTES))
                    if not block:
                        raise ValueError(f"truncated archive: {source}")
                    part.write(block)
                    volume_digest.update(block)
                    digest.update(block)
                    pending -= len(block)
            parts.append(dict(path=name, bytes=size, sha256=volume_digest.hexdigest()))
            remaining -= size
        if stream.read(1) or digest.hexdigest() != original["sha256"]:
            raise ValueError(f"archive differs from its manifest: {source}")
    return parts


def split_pack(assets, output, names):
    assets, output = assets.resolve(), output.resolve()
    if output.exists() or output.is_relative_to(assets):
        raise ValueError("output must be a new directory outside the source pack")
    manifest = json.loads((assets / MARKER).read_bytes())
    if manifest["schema"] != "knife-540p-assets-v1":
        raise ValueError("expected a Vita 540p asset manifest")
    files = manifest["files"]
    by_path = {row["path"]: row for row in files}
    if len(by_path) != len(files):
        raise ValueError("duplicate file in asset manifest")
    volumes = manifest.setdefault("story_archive_volumes", {})
    selected = {}
    for name in names:
        if not re.fullmatch(r"[A-Za-z0-9_]+", name) or name in volumes:
            raise ValueError(f"invalid or already split archive: {name}")
        path = volume_name(name, 0)
        row = by_path.get(path)
        if not row or not VOLUME_BYTES < row["bytes"] <= 128 * VOLUME_BYTES:
            raise ValueError(f"missing archive or size outside split bounds: {path}")
        selected[path] = name
    output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=output.parent, prefix=".vita-mrg-") as pending:
        staged = Path(pending) / "assets"
        staged.mkdir()
        rows = []
        for relative, original in by_path.items():
            pure = PurePosixPath(relative)
            if pure.is_absolute() or ".." in pure.parts or "\\" in relative or ":" in relative:
                raise ValueError(f"invalid asset path: {relative}")
            source = assets / pure
            if relative in selected:
                name = selected[relative]
                parts = split_archive(source, staged, name, original)
                volumes[name] = len(parts)
                rows.extend(parts)
            else:
                target = staged / pure
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source, target)
                rows.append(original)
        manifest["files"] = sorted(rows, key=lambda row: row["path"])
        manifest["statistics"]["bytes"] = sum(row["bytes"] for row in rows)
        (staged / MARKER).write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n",
                                    encoding="utf-8", newline="\n")
        staged.rename(output)
    return {name: volumes[name] for name in names}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("assets", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--archive", action="append", required=True)
    args = parser.parse_args()
    print(json.dumps(split_pack(args.assets, args.output, args.archive)))
