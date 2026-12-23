# 月姬 Vita 素材转换工具

请先阅读专门的[简体中文数据包提取指南](../docs/asset-extraction.zh-CN.md)，了解已验证版本、区域边界、提取步骤和当前管线限制。该指南也提供 [English](../docs/asset-extraction.en.md) 和 [日本語](../docs/asset-extraction.ja.md) 版本。

本工具入口为 `python -m vita_asset_pipeline`，可用 `--help` 查看命令行参数。需要从自己的 Switch 导出 `prod.keys`。本项目当前的常规转换入口尚未完成指南中说明的 BKTR 更新合并，因此不要仅凭命令接受 XCI/NSP 就认为输入版本及重建结果已受支持。

独立诊断命令 `python -m vita_asset_pipeline.extract_tsukihime` 用于检查 NSP 的 Program Title ID、NSO Build ID 和合并 RomFS；它不会生成最终 Vita `assets/` 数据包。
