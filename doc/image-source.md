# 540p 可编辑图片工程

[素材与配套](assets.md) · [工具索引](../tools/README.md)

按魔夜的命名形式，图片工程位于：

```text
dist/
├── TSUKIHIME-RE/assets/                       # Vita 实际读取的数据包
└── TSUKIHIME-RE-540p-Compact-image-source/      # 本次导出的图片工程
    ├── allpachd/
    ├── parts/
    ├── w_allpac/
    ├── w_allpaccg/
    ├── w_allpacml/
    ├── w_allui/
    ├── loose/
    ├── fonts/
    ├── manifest.json
    └── README-解包说明.md
```

普通图片按原条目名命名，UI 图集按“图集名__成员名”拆出图片；Windows 文件名不允许的字符替换为下划线，重名增加原条目编号。每个归档的 manifest 保留真实名称、编号、逻辑/物理尺寸、语言条带数量、源格式和输出 SHA，定位时以索引为准。

## 图片来源与清晰度

2026-11-14 已对三个剧情/CG归档进行[原图同尺寸重建](same-size-image-quality.md)，更新 22,510 张 PNG。它们由新的运行纹理通过生产解码器导出，仍与设备使用的像素对应。初次导出收据仅描述更新前版本；当前身份以顶层及各归档 manifest 和本轮重建收据为准。双语条带的工程元数据也已修正，游戏语言 ID 和条带排列未改变。

后续[显示层提升](display-tier-quality.md)使符合条件的图片拥有较高物理分辨率，仍使用原有大小的DXT存储。工程PNG导出较高清显示层；`cpu_fallback_physical`和`cpu_fallback_sha256`记录原CPU回退层，回退像素保留在运行归档内，不另存一套PNG。

此目录是当前实际显示纹理的可编辑导出，**不是Switch原始美术恢复工程**。CPU回退仍满足最坏RGBA 512 KiB策略；较高清显示层只供原生DXT路线使用，不能拿它直接替换需要CPU展开的低层。960×540指游戏画布，不要求所有立绘、遮罩或UI图集恰好是这个尺寸。

- GXT/DXT 使用项目正式 Rust CPU 解码器解码成 PNG；只导出有效物理区域，不导出纹理存储补齐区域，不改变 gamma、alpha 或颜色精度。
- 已有 PNG/JPEG 直接保留编码字节；GXT 转 PNG 后逐张重新打开，与解码 RGBA（包括透明像素 RGB）核对。
- 原生 BNTX 使用本地 kdu 导出；临时缓存以源归档 SHA 和导出 PNG SHA 绑定，防止误混旧包。
- 日文/简中条带保持整张，拆分数量由归档 manifest 标注。语言 ID 不改变。
- 4×4 等原始占位图保留，不解释为正常剧情美术。空槽和非图像标记在清单中记录；MZP 辅助容器另存原字节。
- loose 收录散装图片，fonts 收录 BFFNT 补充字形位图页；不额外复制字体文件、音频、视频和脚本。

导出目录独立保存，不与运行素材建立硬链接。编辑这里的 PNG 不会改变游戏；修改后还需通过对应资源转换/打包流程生成运行归档、更新清单与索引。不要把这个目录直接放到 Vita 充当 assets。

## 重新导出

已有图片工程可能含人工修改，导出器默认拒绝覆盖。需要重做时用 `--output` 指定一个空的新目录，并自行核对版本；完成后只保留所需的一套。

Windows 在仓库根使用本地 kdu 准备 BNTX 和补充字体页：

```powershell
python -B tools/export-tsukihime-images.py --prepare-cache --bntx-cache .work/image-export/bntx-ready
```

Linux/WSL 准备 Rust（支持 edition 2024）、Python 和 Pillow，编译一个独立的宿主解码库，无需 Cargo 全项目构建或 VitaSDK：

```sh
mkdir -p .work/image-export
rustc --edition=2024 --crate-type cdylib -O tools/image-export-gxt.rs -o .work/image-export/libgxt_export.so
python3 -B tools/export-tsukihime-images.py \
  --decoder .work/image-export/libgxt_export.so \
  --bntx-cache .work/image-export/bntx-ready
```

默认最多四个 worker、八个待处理图像，逐批写文件，不同时保留整套解码像素。`--scan` 只核对源归档并统计图片，不生成图片树。导出完成后可以用仓库清理工具回收 .work 中的 decoder、BNTX 缓存和日志，dist 图片工程会保留。

顶层 manifest 的 `complete:true`、`errors:0` 是完整导出的必要条件，具体文件数和体积见生成目录中的 README 与本次[导出收据](evidence/image-source-export.json)。离线像素回读不是实机 GPU 渲染验收。
