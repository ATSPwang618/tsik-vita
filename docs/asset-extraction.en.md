# TSUKIHIME R Vita Asset Extraction Guide

[简体中文](asset-extraction.zh-CN.md) · [日本語](asset-extraction.ja.md)

This guide records the source and version boundary verified for the Vita data pack. Read the support scope before preparing an input image.

## Verified version scope

Local Vita asset-generation records identify this combination:

| Item | Verified information |
| --- | --- |
| Game | *TSUKIHIME -A piece of blue glass moon-* overseas multilingual release |
| Program Title ID | `010057a01e4d4000` |
| Base NSO Build ID | `b825b1746fa69a0a` |
| Required update version | `65536` |
| Updated NSO Build ID | `d10d239aade1d526` |
| RomFS language assets | Japanese, Simplified Chinese, Traditional Chinese, plus English movies |

“Overseas multilingual” describes the language files found in the inspected RomFS. The available build records do not establish whether the retail SKU is North American or European. A matching Title ID alone does not prove that two regional or repacked images are compatible. Treat the Title ID, both Build IDs, and update version above as the support boundary. Other updates, regional variants, and base-only images remain unverified.

## Prepare the input

- Export `prod.keys` from your own Switch.
- NSP: use a same-release NSP containing both the base game and update `65536`. The diagnostic extractor expects both Program NCAs in one NSP.
- XCI: the cartridge image alone does not contain the required update. There is currently no verified one-step XCI-plus-update merge workflow; do not feed a cartridge-only XCI to the asset converter.
- Keep NCAs, update tickets, and containers from the same source. Do not mix regions, versions, or unrelated files.

> The regular `vita_asset_pipeline` conversion entry point does not yet implement the BKTR update merge and Build ID pairing required by this project. The diagnostic command below checks the version and merged RomFS; **it does not produce the final Vita `assets/` data pack**. Do not treat its output as a complete data pack.

## Inspect the NSP and update

Run from the repository root:

```powershell
python -m vita_asset_pipeline.extract_tsukihime "base-plus-update-65536.nsp" `
  --work-dir ".work/tsukihime-extract" --keys "prod.keys"
```

The command stores NCAs, ExeFS, logs, and `inventory.json` in the work directory. A successful inventory should contain:

```text
program_id              010057a01e4d4000
update_version          65536
exefs_build_id_base     b825b1746fa69a0a
exefs_build_id_update   d10d239aade1d526
```

It should also report `true` for `japanese`, `simplified_chinese`, `traditional_chinese`, and `english_movie` under `language_assets`, and find the required game archives. Stop on a Title ID, Build ID, missing-update, or RomFS error. Do not bypass these checks by renaming files or swapping individual NCAs.

This step requires hactool and your local `prod.keys`. The key is not copied to the output directory. Do not publish `prod.keys`, extraction logs, NCAs, or RomFS contents.

## Build and install the Vita data pack

Passing the diagnostic only confirms that the input and merged RomFS satisfy its checks. The regular converter does not yet consume this verified merged RomFS, so there is no supported one-command recipe that guarantees rebuilding the same data pack as the existing project release. Wait for a validated BKTR merge entry point before rebuilding the complete assets. Do not describe output from the generic XCI/NSP command as a verified version.

After a complete data pack has been generated, copy the whole `assets/` directory to:

```text
ux0:data/TSUKIHIME-RE/assets/
```

The sibling `saves/` directory contains save data. Back up personal saves before replacing assets, and keep test saves separate.

## Current limitations

- The retail region SKU (North America or Europe) has not been established by the available evidence.
- Other updates, regions, and repacked images are unverified.
- The standalone extractor is diagnostic; it does not build the Vita data pack.
- The regular asset pipeline still needs the project's BKTR update merge. Until that is complete, do not replace the verified release assets using the generic conversion command.
