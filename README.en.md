# TSUKIHIME Vita

[简体中文](README.md) · **English** · [日本語](README.ja.md)

A PS Vita and PS TV port of *TSUKIHIME -A piece of blue glass moon-*, based on [AuroraWright/knife](https://github.com/AuroraWright/knife) and [mofa-vita](https://github.com/ATSPwang618/mofa-vita). It uses native GXM rendering and supports Vita touch controls. The game supports Japanese and Simplified Chinese, with Simplified Chinese selected by default.

## Release and acknowledgments

- **Project lead:** 阡陌
- **Development:** @Sprite-Lisen
- **Testing:** @漫宿之外 and @mamamamaaaaaa

The PS Vita port of TSUKIHIME is out! @Sprite-Lisen and I spent two months developing the port. Special thanks to @漫宿之外 and @mamamamaaaaaa for taking the time to test it.

If you run into a problem, please report it on [GitHub Issues](https://github.com/ATSPwang618/tsik-vita/issues). Thank you all! (๑>؂<๑)

- **Project website:** [TSUKIHIME for PS Vita](https://atspwang618.github.io/myvita.github.io/tsik-vita/)
- **Source repository:** [ATSPwang618/tsik-vita](https://github.com/ATSPwang618/tsik-vita)
- **Asset pack:** Build your own using the instructions below, or check the author's Telegram group, the Internet Archive, or the PSVitaLive homebrew store for information.
- **PSVitaAlive store:** [TSUKIHIME store page](https://vegettosan.github.io/PSVitaAlive/app.html?title_id=KNIF00541) (now available).
- **Video demo:** [Bilibili](https://b23.tv/PBUEnS1)

## Screenshots

| Vita home screen | LiveArea |
| --- | --- |
| ![TSUKIHIME app bubble on the Vita home screen](项目截图/2026-12-16-183359.jpg) | ![TSUKIHIME LiveArea launch screen](项目截图/2026-12-16-183414.jpg) |

| Title screen | CG gallery |
| --- | --- |
| ![TSUKIHIME title screen](项目截图/2026-12-16-183509.jpg) | ![CG gallery](项目截图/2026-12-16-183542.jpg) |

| Simplified Chinese narration | Simplified Chinese dialogue |
| --- | --- |
| ![Simplified Chinese narration in a school scene](项目截图/2026-12-16-183630.jpg) | ![Simplified Chinese dialogue in a classroom scene](项目截图/2026-12-16-183652.jpg) |

## Installation

1. Install the released `tsukihime-vita.vpk` with VitaShell.
2. Prepare your own Switch dump and console-exported `prod.keys`. See the [asset extraction guide](docs/asset-extraction.en.md) for the verified version, extraction steps, and current pipeline limitations.
3. Copy the complete `assets/` directory to `ux0:data/TSUKIHIME-RE/assets/`. Back up the sibling `saves/` directory before replacing assets.

### Optional: Three-volume asset pack (TSIKPAK1)

This format requires a VPK with TSIKPAK1 support. You can pack assets you have already converted without extracting, decoding, or transcoding them again:

```powershell
python -m vita_asset_pipeline.pack_volumes build dist/TSUKIHIME-RE/assets dist/TSUKIHIME-RE-packed/assets
python -m vita_asset_pipeline.pack_volumes verify dist/TSUKIHIME-RE-packed/assets --assets dist/TSUKIHIME-RE/assets
```

Copy `tsik-assets.001.pak`, `tsik-assets.002.pak`, and `tsik-assets.003.pak` together to `ux0:data/TSUKIHIME-RE/assets/`. Keep the checksum manifest `tsik-assets.sha256.json` on your computer; the launcher does not need it. Loose assets are still supported. If the launcher finds any volume, it requires all three and will not fall back to loose files. To switch back, remove all three volumes from the directory and keep a complete set of loose assets. There is no need to move `saves/`.

The launcher only performs quick checks at startup. To verify every byte after transferring the files, mount the Vita as a drive and run `Get-FileHash -Algorithm SHA256 -LiteralPath 'E:/data/TSUKIHIME-RE/assets/tsik-assets.001.pak'`. Repeat for the other two volumes, using your actual drive letter, and compare the results with the `sha256` fields in the manifest. If a volume does not match, transfer just that volume again. The format cannot prevent USB disconnections.

## Building the VPK

Install VitaSDK, Python 3, CMake, and Ninja on Linux, macOS, or Windows via WSL, then run this from the repository root:

```sh
python3 tools/build-vita.py --variant tsukihime540 game release
```

On Windows, you can also use `py -3 tools/build-vita.py` to launch the build in WSL, or run `./tools/build-vita.ps1`. The script locates VitaSDK and installs the pinned Rust toolchain when needed. Release builds bundle FangZheng Jinling Bold and produce only `release/knife-vita-tsukihime-540p-jinling.vpk` (title ID `KNIF00541`). The `tsukihime-vita.vpk` artifact from GitHub Actions is also the Jinling edition.

Jinling is used for Simplified Chinese story text, dynamically rendered system text, and loading notices. Missing glyphs fall back to the original fonts. Japanese text and lettering baked into textures are unchanged. If the font file is missing, unreadable, or empty, the build stops instead of producing a fontless release.


## Acknowledgments and licenses

Thanks to project lead 阡陌, developer @Sprite-Lisen, and testers @漫宿之外 and @mamamamaaaaaa for their work and support. This project is based on [AuroraWright/knife](https://github.com/AuroraWright/knife) and also refers to [mofa-vita](https://github.com/ATSPwang618/mofa-vita). See [knife/UPSTREAM.txt](knife/UPSTREAM.txt) for upstream versions and modification notes.

The engine code is licensed under the [Mozilla Public License 2.0](knife/LICENSE). Copyright and license texts for VitaSDK libraries and other bundled third-party components are available in the [third-party license directory](knife/vita/vendor/dependencies/licenses/) and inside the VPK. FangZheng Jinling Bold is included in the Jinling edition under the project's non-commercial, royalty-free authorization; this does not transfer ownership of the font or extend permission to other uses. TSUKIHIME and its game assets remain the property of their respective rights holders; this project claims no ownership of them.
