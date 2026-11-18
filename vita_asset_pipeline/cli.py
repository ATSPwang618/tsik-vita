#!/usr/bin/env python3
"""Prepare a TSUKIHIME overseas Switch XCI/NSP for tsik-vita.

Requires Python 3.11+ and the keys from your own Switch. Missing dependencies
are cached locally. Use --setup to prepare dependencies without a game image.
Use --bind-project to generate the three inputs for the matching Vita build.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import sys

from .asset_profile import MARKER, bind_project
from .dependencies import ensure_python, tool_path
from .switch import extract_nsp, identity, source_nsp, write_json


def default_keys():
    appdata = Path(os.environ['APPDATA']) if 'APPDATA' in os.environ else Path.home() / '.config'
    return appdata / 'Ryujinx/system/prod.keys'


def main(default_project=None):
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog='Missing hactool and FFmpeg builds are downloaded automatically on Windows x64.',
    )
    parser.add_argument('input', nargs='?', type=Path, help='TSUKIHIME overseas base XCI or NSP')
    parser.add_argument('output', nargs='?', type=Path, help='directory for the NSP and Vita assets/')
    parser.add_argument('--setup', action='store_true', help='resolve and cache dependencies, then exit')
    parser.add_argument('--keys', type=Path, help='local prod.keys path')
    parser.add_argument('--hactool', help='override the hactool executable')
    parser.add_argument('--ffmpeg', help='override the FFmpeg executable')
    parser.add_argument('--work-dir', type=Path,
                        help='extraction cache and scratch space (defaults to .work beside output)')
    parser.add_argument('--jobs', type=int, default=min(16, max(2, (os.cpu_count() or 4) - 4)),
                        help='parallel image/audio worker budget')
    parser.add_argument('--bind-project', action='store_true', help='regenerate the matching VPK metadata')
    parser.add_argument('--project-dir', type=Path,
                        help='checkout receiving VPK metadata when --bind-project is used')
    args = parser.parse_args()
    if not 2 <= args.jobs <= 48:
        parser.error('--jobs must be between 2 and 48')
    if args.setup and (args.input is not None or args.output is not None or args.bind_project):
        parser.error('--setup does not take an input, output or --bind-project')
    if not args.setup and (args.input is None or args.output is None):
        parser.error('input and output are required unless --setup is used')

    try:
        if args.setup:
            ensure_python()
            print(f'hactool: {tool_path(args.hactool, "hactool")}', flush=True)
            print(f'FFmpeg: {tool_path(args.ffmpeg, "ffmpeg")}', flush=True)
            return 0

        source = args.input.resolve(strict=True)
        if not source.is_file() or source.suffix.lower() not in {'.xci', '.nsp'}:
            raise ValueError('input must be a local XCI or NSP file')
        output = args.output.resolve()
        output.mkdir(parents=True, exist_ok=True)
        stamp = identity(source)
        work = (args.work_dir or output.parent / '.work/vita_asset_pipeline' / stamp['edges'][:20]).resolve()
        work.mkdir(parents=True, exist_ok=True)
        assets = output / 'assets'
        cached_assets = assets.exists()
        if not cached_assets:
            keys = None
            hactool = None
            if not (work / 'romfs-source.json').is_file():
                keys = (args.keys or default_keys()).expanduser().resolve(strict=True)
                hactool = tool_path(args.hactool, 'hactool')
            ffmpeg = tool_path(args.ffmpeg, 'ffmpeg')
            ensure_python()
            from .package import assemble

        nsp = source_nsp(source, output, work)
        nsp_stamp = identity(nsp)
        receipt = work / 'completed-pack.json'
        if cached_assets:
            digest = hashlib.sha256((assets / MARKER).read_bytes()).hexdigest()
            value = {'input': nsp_stamp, 'manifest_sha256': digest}
            if not receipt.is_file() or json.loads(receipt.read_text(encoding='utf-8')) != value:
                raise ValueError(f'existing assets were not produced by this conversion: {assets}')
        else:
            romfs = extract_nsp(nsp, work, hactool, keys)
            pending = output / f'.assets-{stamp["edges"][:12]}.partial'
            pending.mkdir(exist_ok=True)
            build_stamp = pending / '.source.json'
            if build_stamp.is_file() and json.loads(build_stamp.read_text(encoding='utf-8')) != stamp:
                raise ValueError(f'staging directory belongs to another source: {pending}')
            write_json(build_stamp, stamp)
            assemble(romfs, pending, work, args.jobs, ffmpeg)
            build_stamp.unlink()
            digest = hashlib.sha256((pending / MARKER).read_bytes()).hexdigest()
            write_json(receipt, {'input': nsp_stamp, 'manifest_sha256': digest})
            pending.rename(assets)
        if args.bind_project:
            bind_project(assets, (args.project_dir or default_project or Path.cwd()).resolve())
        print(f'Vita assets: {assets}', flush=True)
        print(f'Manifest SHA-256: {digest}', flush=True)
    except (ImportError, OSError, RuntimeError, ValueError) as error:
        print(f'Conversion failed: {error}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
