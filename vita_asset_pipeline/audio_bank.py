"""Pack the Vita stream inventory into two indexed, raw Ogg archives."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import tempfile
import zlib


HEADER = struct.Struct("<8sII")
RECORD = struct.Struct("<32sII")
MAGIC = b"KAUDMRG1"
# Stay within positive signed 32-bit seeks on both Vita and desktop.
LIMIT = 0x7fffffff
TRACK = re.compile(r"(?:M[0-9]{2}s?|MOON02_(?:BGM|SONG)[0-9]{2})\.ogg")
BANK_NAME = re.compile(r"[A-Za-z0-9_.-]{1,31}")


def member_key(name):
    """Fit long or punctuated stream names in the existing KAUDMRG1 field."""
    if BANK_NAME.fullmatch(name):
        return name
    suffix = ".bgmstart.mrg" if name.endswith(".bgmstart.mrg") else ".ogg"
    if suffix != ".ogg":
        raise ValueError(f"unsupported long BGM sidecar name: {name}")
    digest = 0xcbf29ce484222325
    for byte in name.encode("utf-8"):
        digest = ((digest ^ byte) * 0x100000001b3) & 0xffffffffffffffff
    return f"__k{digest:016x}{suffix}"


def inventory(marker):
    banks = {"voice.mrg": [], "bgm.mrg": []}
    for row in json.loads(marker.read_bytes())["files"]:
        directory, _, name = row["path"].partition("/")
        if directory != "stream":
            continue
        if not re.fullmatch(r"[A-Za-z0-9_.-]{1,31}", name):
            continue  # Names outside the v1 wire format remain loose under stream/.
        lead = name == "M10.bgmstart.mrg"
        if not (lead or name.endswith(".ogg")):
            raise ValueError(f"unsupported audio member: {name}")
        bank = "bgm.mrg" if lead or TRACK.fullmatch(name) else "voice.mrg"
        banks[bank].append((name, row["bytes"], row["sha256"]))
    for name, rows in banks.items():
        rows.sort()
        if not 1 <= len(rows) <= 32_768 or len({row[0] for row in rows}) != len(rows):
            raise ValueError(f"invalid member count or duplicate names: {name}")
    return banks


def index_for(rows):
    offset = HEADER.size + RECORD.size * len(rows)
    records = []
    for name, size, _ in rows:
        if not 0 < size <= LIMIT - offset:
            raise ValueError(f"invalid length for {name}")
        records.append(RECORD.pack(name.encode("ascii"), offset, size))
        offset += size
    index = b"".join(records)
    header = HEADER.pack(MAGIC, len(rows), zlib.crc32(index))
    return header + index


def source_member(name, base, overlay):
    relative = Path("stream") / name
    if overlay is not None and (overlay / relative).is_file():
        return overlay / relative
    return base / relative


def verify_bank(path, rows):
    expected_index = index_for(rows)
    sha = hashlib.sha256()
    with path.open("rb") as bank:
        actual = bank.read(len(expected_index))
        if actual != expected_index:
            raise ValueError(f"wrong bank index: {path}")
        sha.update(actual)
        for name, expected_size, expected_sha in rows:
            data = bank.read(expected_size)
            if len(data) != expected_size or hashlib.sha256(data).hexdigest() != expected_sha:
                raise ValueError(f"member failed SHA-256: {path.name}/{name}")
            sha.update(data)
        if bank.read(1):
            raise ValueError(f"trailing bank data: {path}")
    return {"members": len(rows), "bytes": path.stat().st_size, "sha256": sha.hexdigest()}


def build(base, destination, marker, overlay=None, check=False):
    banks = inventory(marker)
    if not check:
        destination.mkdir(parents=True, exist_ok=True)
        for name in banks:
            if (destination / name).exists():
                raise FileExistsError(destination / name)
    results = {}
    for name, rows in banks.items():
        path = destination / name
        if not check:
            pending = None
            try:
                with tempfile.NamedTemporaryFile(dir=destination, prefix=f".{path.name}.",
                                                 delete=False) as packed:
                    pending = Path(packed.name)
                    packed.write(index_for(rows))
                    for member, size, expected in rows:
                        raw = source_member(member, base, overlay).read_bytes()
                        magic = b"OggS" if member.endswith(".ogg") else b"KBGMST1\0"
                        if len(raw) != size or not raw.startswith(magic) or hashlib.sha256(raw).hexdigest() != expected:
                            raise ValueError(f"source failed validation: {member}")
                        packed.write(raw)
                results[name] = verify_bank(pending, rows)
                pending.rename(path)
            finally:
                if pending is not None:
                    pending.unlink(missing_ok=True)
        else:
            results[name] = verify_bank(path, rows)
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path, required=True, help="base assets directory")
    parser.add_argument("--output", type=Path, required=True, help="destination assets directory")
    parser.add_argument("--manifest", type=Path, required=True, help="original logical asset manifest")
    parser.add_argument("--overlay", type=Path, help="optional assets directory with newer audio members")
    parser.add_argument("--check", action="store_true", help="verify both output banks against the manifest")
    args = parser.parse_args()
    print(json.dumps(build(args.assets, args.output, args.manifest, args.overlay, args.check), indent=2))


if __name__ == "__main__":
    main()
