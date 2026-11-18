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

## 打包

在 Linux、macOS 或 Windows 的 WSL 环境准备 VitaSDK、Python 3、CMake 和 Ninja，然后从仓库根目录运行：

```sh
python3 tools/build-vita.py --variant tsukihime540 game release
```

Windows 也可用 `py -3 tools/build-vita.py` 启动 WSL，或运行 `./tools/build-vita.ps1`。脚本会查找 VitaSDK 并在需要时安装固定版本的 Rust 工具链。生成的 VPK 位于 `release/knife-vita-tsukihime-540p.vpk`，应用 ID 为 `KNIF00541`。

引擎采用 [MPL 2.0](knife/LICENSE)，上游来源记录在 [UPSTREAM.txt](knife/UPSTREAM.txt)，第三方许可证随 VPK 分发。游戏素材归原权利人所有。
