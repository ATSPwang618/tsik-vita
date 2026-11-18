#!/usr/bin/env python3
"""Prepare TSUKIHIME Vita assets from a local XCI or NSP."""
from pathlib import Path

from vita_asset_pipeline.cli import main

if __name__ == '__main__':
    raise SystemExit(main(default_project=Path(__file__).resolve().parent))
