# 月姬 Vita 素材转换

把整个 `vita_asset_pipeline` 文件夹复制到任意目录，从其上一级目录运行。Windows x64 建议使用 CPython 3.11–3.14，以便自动安装固定版本的 Python wheel。提取游戏时需要从自己的 Switch 导出的 `prod.keys`。

```powershell
python -m vita_asset_pipeline --setup
python -m vita_asset_pipeline "游戏.xci" "输出目录" --keys "prod.keys"
```

`--setup` 只准备依赖。正常转换也会自动准备缺少的依赖。程序优先使用显式传入或已在 `PATH` 中可用的 hactool 和 FFmpeg，然后尝试包内缓存。Windows x64 缺少可用工具时会下载固定版本的发行包，通过 SHA-256 校验后存入 `.runtime`。缺少的 Python 包也安装到这个目录。其他平台可从 `PATH` 或用 `--hactool` 和 `--ffmpeg` 提供工具。FFmpeg 需要包含 `libx264`。

输入也可以是 NSP。转换结果写到指定的输出目录。需要把构建索引写入 Vita 项目时，额外传入 `--bind-project --project-dir "项目目录"`。

包内的独立子命令可以通过 `python -m vita_asset_pipeline.<模块名> --help` 查看。

| 模块 | 用途 |
| --- | --- |
| `nsp_tool` | 查看或提取 NSP 的 PFS0 条目 |
| `extract_tsukihime` | 提取已合并本体和更新的 NSP |
| `audio_bank` | 从现成音频构建或验证 MRG |
| `atlas_index`、`stream_index`、`asset_profile` | 生成或校验 Vita 构建元数据 |
| `pack_volumes` | 将已转换的 `assets/` 生成三个不压缩分卷，或对分卷做全量 SHA-256 校验 |
