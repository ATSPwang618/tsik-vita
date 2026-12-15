# 月姬 Vita

《月姬 -A piece of blue glass moon-》的 PS Vita／PS TV 移植，基于 [AuroraWright/knife](https://github.com/AuroraWright/knife) 和 [mofa-vita](https://github.com/ATSPwang618/mofa-vita)。使用原生 GXM 渲染，支持日语、简体中文和 Vita 触摸操作，默认简体中文。

## 项目截图

| 主界面气泡 | LiveArea |
| --- | --- |
| ![主界面气泡](项目截图/2026-10-31-203113.jpg) | ![LiveArea](项目截图/2026-10-31-203123.jpg) |

| 标题画面 | 简体中文剧情 |
| --- | --- |
| ![标题画面](项目截图/2026-10-31-203203.jpg) | ![简体中文剧情](项目截图/2026-10-31-203307.jpg) |

## 安装

1. 使用 VitaShell 安装 GitHub Actions 或 Release 提供的 `tsukihime-vita.vpk`。
2. 用自己的 Switch 海外版游戏和 `prod.keys` 转换素材。输入可以是 XCI 或 NSP。

   ```powershell
   python -m vita_asset_pipeline "游戏.xci" "dist/TSUKIHIME-RE" --keys "prod.keys"
   ```

3. 将输出的整个 `assets` 目录复制到 `ux0:data/TSUKIHIME-RE/assets/`。存档位于同级的 `saves/`。

转换工具可以独立复制使用，详见[素材转换说明](vita_asset_pipeline/README.md)。

### 可选：三卷资源包（TSIKPAK1）

需要支持 TSIKPAK1 的新版 VPK。已转换好的散装资源可直接打包，不需要重新提取、解码或转码：

```powershell
python -m vita_asset_pipeline.pack_volumes build dist/TSUKIHIME-RE/assets dist/TSUKIHIME-RE-packed/assets
python -m vita_asset_pipeline.pack_volumes verify dist/TSUKIHIME-RE-packed/assets --assets dist/TSUKIHIME-RE/assets
```

把输出中的 `tsik-assets.001.pak`、`.002.pak`、`.003.pak` 一起放到 `ux0:data/TSUKIHIME-RE/assets/`。校验清单 `tsik-assets.sha256.json` 留在电脑即可，启动器不需要它。散装版仍可用；启动器只要发现任意一个分卷，就要求三卷齐全，不会用散装文件补缺。要切回散装版，请把三卷都移出该目录，并保留完整的散装资源。`saves/` 不需要移动。

启动时仅做快速检查。传输后如需确认各卷的全部字节，可把 Vita 挂载为磁盘，运行 `Get-FileHash -Algorithm SHA256 -LiteralPath 'E:/data/TSUKIHIME-RE/assets/tsik-assets.001.pak'`（依次校验三个卷，按实际盘符调整），与清单中相应的 `sha256` 对照。若发现某卷不匹配，只需重传该卷；此格式不能修复 USB 掉盘。

## 打包

在 Linux、macOS 或 Windows 的 WSL 环境准备 VitaSDK、Python 3、CMake 和 Ninja，然后从仓库根目录运行：

```sh
python3 tools/build-vita.py --variant tsukihime540 game release
```

Windows 也可用 `py -3 tools/build-vita.py` 启动 WSL，或运行 `./tools/build-vita.ps1`。脚本会查找 VitaSDK 并在需要时安装固定版本的 Rust 工具链。生成的 VPK 位于 `release/knife-vita-tsukihime-540p.vpk`，应用 ID 为 `KNIF00541`。

### 可选：简体中文金陵字体版

本项目的非商业金陵字体版可在 Linux／WSL 中显式选用仓库中的授权字体：

```sh
KNIFE_VITA_JINLING_FONT="$PWD/knife/vita/fonts/jinling-bold.ttf" bash tools/build-vita.sh game release
```

生成 `release/knife-vita-tsukihime-540p-jinling.vpk`，字体验证失败时使用原字体。简中剧情、动态系统文字和等待提示优先用金陵体，缺字由原字体链补足；日文和已绘在贴图里的界面文字不变。普通构建不附带该字体。


引擎采用 [MPL 2.0](knife/LICENSE)，上游来源记录在 [UPSTREAM.txt](knife/UPSTREAM.txt)，第三方许可证随 VPK 分发。游戏素材归原权利人所有。
