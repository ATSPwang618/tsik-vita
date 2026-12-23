# 月姬 R Vita 数据包提取指南

[English](asset-extraction.en.md) · [日本語](asset-extraction.ja.md)

本指南说明项目当前确认过的数据来源、版本边界和提取步骤。请先阅读“版本支持范围”，再准备输入文件。

## 版本支持范围

本地 Vita 数据包的生成记录对应以下组合：

| 项目 | 已确认信息 |
| --- | --- |
| 游戏 | *TSUKIHIME -A piece of blue glass moon-* 海外多语言版 |
| Program Title ID | `010057a01e4d4000` |
| 本体 NSO Build ID | `b825b1746fa69a0a` |
| 必需更新版本 | `65536` |
| 更新后 NSO Build ID | `d10d239aade1d526` |
| RomFS 语言资源 | 日语、简体中文、繁体中文；另含英文影片 |

这里的“海外多语言版”描述的是已检查到的语言资源。现有构建记录无法确认具体销售 SKU 是北美版还是欧洲版；Title ID 相同也不能单独证明两个地区包或重打包版本兼容。因此，支持边界以表中的 Title ID、Build ID 和更新版本为准。其他更新版本、其他区域变体以及只有本体的镜像都尚未验证。

## 准备文件

- 从自己的 Switch 导出 `prod.keys`。
- NSP：准备同一发行版的本体和 `65536` 更新。诊断提取器要求两者位于同一个 NSP。
- XCI：游戏卡带镜像本身不含本项目要求的更新。当前没有可靠的一步式 XCI + 更新合并流程；不要只把卡带 XCI 交给数据包转换器。
- 保留来源一致的 NCA、更新票据和容器结构。不要混用不同地区、不同版本或不同来源的文件。

> 当前常规 `vita_asset_pipeline` 转换入口尚未实现此项目所需的 BKTR 更新合并和 Build ID 配对。下面的诊断命令用于检查版本和合并 RomFS，**不会生成最终 Vita `assets/` 数据包**。不要将它的结果直接当作完整数据包。

## 检查 NSP 和更新版本

在仓库根目录运行：

```powershell
python -m vita_asset_pipeline.extract_tsukihime "本体+65536更新.nsp" `
  --work-dir ".work/tsukihime-extract" --keys "prod.keys"
```

命令会在工作目录保存 NCA、ExeFS、日志和 `inventory.json`。成功记录应包含：

```text
program_id              010057a01e4d4000
update_version          65536
exefs_build_id_base     b825b1746fa69a0a
exefs_build_id_update   d10d239aade1d526
```

并在 `language_assets` 中显示 `japanese`、`simplified_chinese`、`traditional_chinese` 和 `english_movie` 均为 `true`。关键游戏档案也必须存在。出现 Title ID、Build ID、缺少更新或 RomFS 检查错误时，请停止；不要靠重命名文件或替换单个 NCA 绕过检查。

该步骤需要可用的 hactool 和本机 `prod.keys`。密钥不会复制到输出目录；不要公开分享 `prod.keys`、提取日志、NCA 或 RomFS。

## 生成和安装 Vita 数据包

诊断通过只表示输入与合并 RomFS 符合当前检查条件。常规转换器尚未自动消费这份已验证的合并 RomFS，因此目前还不能通过单条公开转换命令保证重建结果与项目已生成的数据包一致。需要重建完整资源时，应等待资源管线加入并验证正式的 BKTR 合并入口；请勿把普通 XCI/NSP 转换输出称作已验证版本。

完整数据包生成后，把整个 `assets/` 复制到 Vita 的：

```text
ux0:data/TSUKIHIME-RE/assets/
```

`assets/` 同级的 `saves/` 是存档目录。更新资源前先备份自己的存档，不要将测试存档和个人存档混在一起。

## 当前管线限制

- 区域 SKU（北美或欧洲）尚未从现有证据中确定。
- 其他更新版本、其他地区版本和来源不明的重打包镜像未验证。
- 独立提取器是诊断工具，不是 Vita 数据包生成器。
- 常规资源转换入口尚未完成项目需要的 BKTR 更新合并；此项完成前不要用通用转换命令替换现有官方数据包。
