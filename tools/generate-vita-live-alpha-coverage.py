"""Generate conservative coverage plans for selected Vita BC3 archive entries."""

import argparse
import hashlib
import json
import re
import struct
import zlib
from pathlib import Path

import numpy as np

from vita_image_metadata import ArchiveVolumes, image_info, native_display


HALO = 2
GRID_SIZES = (16, 32)
MAX_RECTS = 96
MAX_COVERAGE = 0.8
TABLE = "knife/knife-render/src/vita_live_alpha_data.rs"


def read_envelope(source, hed, index):
    sector, sectors, _ = struct.unpack_from("<IHH", hed, index * 8)
    assert sectors and (sector + sectors) * 2048 <= source.size
    source.seek(sector * 2048)
    raw = source.read(sectors * 2048)
    if raw[:4] in (b"NXCX", b"NXGX"):
        decoded, stored = struct.unpack_from("<II", raw, 4)
        assert 0 < decoded <= 32 * 1024 * 1024 and 0 < stored <= len(raw) - 16
        decoder = zlib.decompressobj(31 if raw[:4] == b"NXGX" else 15)
        raw = decoder.decompress(raw[16:16 + stored], decoded + 1)
        assert len(raw) == decoded and decoder.eof and not decoder.unconsumed_tail and not decoder.unused_data
    display, size = native_display(raw)
    info = image_info(display)
    if info["codec"] != 9 or info["format"] != "dxt5":
        raise ValueError("coverage requires a native BC3 KIMG")
    return raw[:size], display, info


def alpha_support(gxt, width, height):
    offset, _, _, _, layout, fmt, gx, gy, mips = struct.unpack_from("<6IHHB", gxt, 32)
    assert gxt[:4] == b"GXT\0" and (layout, fmt, gx, gy, mips) == (0xa0000000, 0x87000000, width, height, 1)
    bx, by = (max(4, 1 << (n - 1).bit_length()) // 4 for n in (width, height))
    y, x = np.indices((by, bx), dtype=np.int32)
    morton = np.zeros_like(x)
    shift = 0
    for bit in range(max(bx, by).bit_length() - 1):
        for axis, extent in ((y, by), (x, bx)):
            if 1 << bit < extent:
                morton |= ((axis >> bit) & 1) << shift
                shift += 1
    blocks = np.frombuffer(gxt, np.uint8, count=bx * by * 16, offset=offset).reshape(-1, 16)[morton.ravel()]
    a, b = blocks[:, :2].T
    interpolated = (a | b) != 0
    # Positivity of the exact BC3 rational palette, before any u8 rounding.
    palette = np.stack([a != 0, b != 0, *([interpolated] * 4),
                        (a > b) & interpolated, (a <= b) | interpolated], axis=1)
    codes = sum(blocks[:, i].astype(np.uint64) << (8 * (i - 2)) for i in range(2, 8))
    selectors = np.stack([(codes >> (3 * i) & 7).astype(np.int32) for i in range(16)], axis=1)
    visible = np.take_along_axis(palette, selectors, axis=1)
    return visible.reshape(by, bx, 4, 4).transpose(0, 2, 1, 3).reshape(by * 4, bx * 4)[:height, :width]


def dilate(mask, guard):
    h, w = mask.shape
    padded = np.pad(mask, guard)
    return np.logical_or.reduce([
        padded[y:y + h, x:x + w]
        for y in range(2 * guard + 1) for x in range(2 * guard + 1)
    ])


def mesh(halo, grid):
    h, w = halo.shape
    aligned = np.pad(halo, ((0, -h % grid), (0, -w % grid)))
    cells = aligned.reshape((h + grid - 1) // grid, grid, (w + grid - 1) // grid, grid).any(axis=(1, 3))
    completed, open_spans = [], {}
    for y, row in enumerate(cells):
        spans = np.flatnonzero(np.diff([False, *row, False])).reshape(-1, 2)
        next_spans = {}
        for l, r in spans.tolist():
            rect = open_spans.pop((l, r), [l * grid, y * grid, min(w, r * grid), 0])
            rect[3] = min(h, (y + 1) * grid)
            next_spans[l, r] = rect
        completed.extend(open_spans.values())
        open_spans = next_spans
    return completed + list(open_spans.values())


def generate(assets, requested, stage_region, extended):
    manifest = json.loads((assets / "vita-540p-assets.json").read_bytes())
    lines = ["// Generated from exact asset bytes by tools/generate-vita-live-alpha-coverage.py.",
             "const LIVE_PLANS: &[LivePlan] = &["]
    for archive in sorted(requested):
        nam = (assets / f"{archive}.nam").read_bytes()
        hed = (assets / f"{archive}.hed").read_bytes()
        names = [nam[i:i + 32].split(b"\0", 1)[0].split(b"\r", 1)[0].decode("ascii")
                 for i in range(0, len(nam), 32)]
        volumes = manifest.get("story_archive_volumes", {}).get(archive, 1)
        with ArchiveVolumes(lambda path: assets / path, archive, volumes) as source:
            for index in sorted(set(requested[archive])):
                entry = names[index]
                wire, display, info = read_envelope(source, hed, index)
                width, height = info["physical"]
                halo = dilate(alpha_support(display[32:], width, height), HALO)
                for grid in GRID_SIZES:
                    rects = mesh(halo, grid)
                    area = sum((r - l) * (b - t) for l, t, r, b in rects)
                    if 0 < len(rects) <= MAX_RECTS and area <= MAX_COVERAGE * width * height:
                        break
                else:
                    continue  # Retain the complete draw.
                lines.extend([
                    "    LivePlan {",
                    f"        archive: {json.dumps(archive)}, index: {index}, entry: {json.dumps(entry)},",
                    f"        logical: {info['logical']}, physical: {info['physical']}, bytes: {len(wire)},",
                    f"        sha256: b\"{hashlib.sha256(wire).hexdigest()}\",",
                    f"        extended: {str(extended).lower()}, stage_region: {str(stage_region).lower()},",
                    "        rects: &[",
                    *(f"            {rect}," for rect in rects),
                    "        ],",
                    "    },",
                ])
    return "\n".join(lines + ["];", ""])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--entry", action="append", required=True, metavar="ARCHIVE:INDEX")
    parser.add_argument("--extended", action="store_true")
    parser.add_argument("--stage-region", action="store_true")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    requested = {}
    for loc in args.entry:
        archive, found, ordinal = loc.partition(":")
        if not found or not re.fullmatch(r"[A-Za-z0-9_]+", archive) or not ordinal.isdecimal():
            parser.error(f"expected ARCHIVE:INDEX, got {loc}")
        requested.setdefault(archive, []).append(int(ordinal))
    table = generate(args.assets, requested, args.stage_region, args.extended)
    output = Path(__file__).resolve().parents[1] / TABLE
    if args.check:
        if output.read_text(encoding="utf-8") != table:
            raise SystemExit("live coverage table changed")
    else:
        output.write_text(table, encoding="utf-8", newline="\n")
