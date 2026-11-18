#!/usr/bin/env python3
"""Build filename-only stream metadata for loose and banked assets."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath


def generate(manifest):
    data = manifest.read_bytes()
    inventory = json.loads(data)
    names = [row['path'] for row in inventory['files'] if row['path'].startswith('stream/')]
    names.extend(inventory.get('packed_streams', ()))
    for name in names:
        parts = PurePosixPath(name).parts
        if len(parts) != 2 or parts[0] != 'stream' or '..' in parts or any(c in name for c in '\\:\n\r'):
            raise ValueError(f'unsafe stream name: {name!r}')
    if len(names) != len(set(names)):
        raise ValueError('duplicate stream name')
    if len(names) > 32768:
        raise ValueError('stream index exceeds the Vita resolver bound')
    digest = hashlib.sha256(data).hexdigest()
    text = f'# knife-stream-index-v1 {digest}\n' + ''.join(f'{name}\n' for name in sorted(names))
    return text, len(names), digest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('manifest', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    text, count, digest = generate(args.manifest)
    data = text.encode('utf-8')
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(data)
    print(f'{count} filename entries; {len(data)} bytes; manifest {digest}')


if __name__ == '__main__':
    main()
