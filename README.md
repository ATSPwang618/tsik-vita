# 月姬 Vita

**简体中文** · [English](README.en.md) · [日本語](README.ja.md)

《月姬 -A piece of blue glass moon-》的 PS Vita／PS TV 移植，基于 [AuroraWright/knife](https://github.com/AuroraWright/knife) 和 [mofa-vita](https://github.com/ATSPwang618/mofa-vita)。使用原生 GXM 渲染，支持日语、简体中文和 Vita 触摸操作，默认简体中文。

## 发布与致谢

- **主策划**：阡陌
- **研发**：@Sprite-Lisen
- **测试**：@漫宿之外、@mamamamaaaaaa

月姬 R 的 PS Vita 移植版现已正式发布！这个项目由我和 @Sprite-Lisen 合作开发和移植，历时两个月。期间也得到了 @漫宿之外 和 @mamamamaaaaaa 的帮助，特别感谢两位朋友抽出空闲时间参与测试。

如果遇到问题，欢迎到 [GitHub Issues](https://github.com/ATSPwang618/tsik-vita/issues) 反馈。谢谢大家！(๑>؂<๑)

- **项目官网**：[月姬 R · PS Vita 移植](https://atspwang618.github.io/myvita.github.io/tsik-vita/)
- **开源仓库**：[ATSPwang618/tsik-vita](https://github.com/ATSPwang618/tsik-vita)
- **数据包**：可按下方说明自行整合，也可关注作者的 Telegram 群、互联网档案馆（Internet Archive）或 PSVitaLive 自制商店的相关信息。
- **PSVitaAlive 商店**：[月姬 R · 商店页面](https://vegettosan.github.io/PSVitaAlive/app.html?title_id=KNIF00541)（现已上架）。
- **视频演示**：[哔哩哔哩](https://b23.tv/PBUEnS1)

## 项目截图

| Vita 主屏幕 | LiveArea |
| --- | --- |
| ![Vita 主屏幕上的月姬应用气泡](项目截图/2026-12-16-183359.jpg) | ![月姬的 LiveArea 启动界面](项目截图/2026-12-16-183414.jpg) |

| 标题画面 | CG 画廊 |
| --- | --- |
| ![月姬标题画面](项目截图/2026-12-16-183509.jpg) | ![CG 画廊](项目截图/2026-12-16-183542.jpg) |

| 简体中文旁白 | 简体中文对白 |
| --- | --- |
| ![学校场景中的简体中文旁白](项目截图/2026-12-16-183630.jpg) | ![教室场景中的简体中文对白](项目截图/2026-12-16-183652.jpg) |

## 安装

1. 使用 VitaShell 安装 Release 提供的 `tsukihime-vita.vpk`。
2. 自备 Switch 游戏镜像和主机导出的 `prod.keys`。当前支持版本、资源提取步骤及管线限制见[数据包提取指南](docs/asset-extraction.zh-CN.md)。
3. 将完整 `assets/` 目录复制到 `ux0:data/TSUKIHIME-RE/assets/`；替换资源前请备份同级 `saves/`。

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

Windows 也可用 `py -3 tools/build-vita.py` 启动 WSL，或运行 `./tools/build-vita.ps1`。脚本会查找 VitaSDK 并在需要时安装固定版本的 Rust 工具链。正式版默认打包仓库中的方正金陵 Bold，只生成 `release/knife-vita-tsukihime-540p-jinling.vpk`（应用 ID 为 `KNIF00541`）。GitHub Actions 发布的 `tsukihime-vita.vpk` 也是金陵版。

金陵字体用于简中剧情、动态系统文字和等待提示，缺字由原字体链补足；日文和已绘在贴图里的界面文字不变。打包时字体文件缺失、不可读或为空会直接报错，不会生成无字体的正式版。


## 致谢与许可证

感谢主策划阡陌、研发 @Sprite-Lisen，以及测试 @漫宿之外、@mamamamaaaaaa 对项目的投入和帮助。项目基于 [AuroraWright/knife](https://github.com/AuroraWright/knife)，并参考 [mofa-vita](https://github.com/ATSPwang618/mofa-vita)；相关上游版本和改动说明见 [knife/UPSTREAM.txt](knife/UPSTREAM.txt)。

引擎代码按 [Mozilla Public License 2.0](knife/LICENSE) 授权。VitaSDK 依赖库及其他第三方组件的版权和许可证见 [第三方许可证目录](knife/vita/vendor/dependencies/licenses/) 与 VPK 内附的许可证文件。方正金陵 Bold 字体按项目获得的非商业免费授权随金陵版 VPK 提供；该授权不转让字体版权，也不涵盖其他用途。月姬及游戏素材的版权归各自权利人所有，本项目不主张拥有这些内容。
