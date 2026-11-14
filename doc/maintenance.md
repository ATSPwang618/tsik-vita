# 仓库维护与空间管理

[文档导航](README.md) · [工具索引](../tools/README.md) · [本轮维护收据](evidence/repository-maintenance-20261114.json)

## 当前维护状态：2026-11-14

当前可运行版本仍为`tsukihime540-display-tier-20261114`。本轮整理文档和图片工具中的无用代码，没有修改引擎、shader、运行资源或PNG像素，也没有重新打包。VPK身份继续以[验证记录](validation.md)为准。

已完成：

- 检查全部48,415个dist文件，记录路径、长度和SHA组成的完整内容指纹。
- 将当前ELF、map、架构身份及构建收据压缩到`release/symbols/tsukihime540-display-tier-20261114.zip`，约5.08 MiB，供崩溃地址定位。
- 将候选/验证清单、原图提取身份、测试及构建日志整理到[画质审计归档](evidence/quality-audit-20261114.zip)，约1.39 MiB。
- 将画质对比图保存在`release/quality-comparison.jpg`，不再只依赖临时目录。
- 五个图片工具文件移除无用导入和未使用返回值绑定；hashlib改为直接依赖，避免借用另一个模块的导入属性。保留仍被调用的旧转换函数与跨平台运行路径。
- 图片工具21项通过；Windows清理工具3项通过、1项因宿主不允许创建符号链接而跳过；另在WSL实际执行4项全部通过，包括目录链接隔离。

**临时文件已由用户手动清理，并于2026-11-14复核。** `.work`和两处Python缓存目录已不存在，`knife/target`仅剩空目录，文件数为0。此前自动删除在创建进程前被审批以`blocked by policy`拦截；该历史事件保留在收据中，不再表示当前清理待办。

以下是删除前清单，合计67,761,163,129字节，约63.11 GiB：

| 路径 | 逻辑大小 | 内容 |
| --- | ---: | --- |
| `.work/` | 63,770,684,861字节 | 原图解包、候选归档、旧资源备份、PNG验证副本和构建中间件 |
| `knife/target/` | 3,990,139,846字节 | Cargo编译缓存 |
| `tools/__pycache__/` | 323,839字节 | Python缓存 |
| `tools/hactool/__pycache__/` | 14,583字节 | Python缓存 |

准确清单见[删除前预览](evidence/cleanup-preview-20261114.json)。该数字是已移除文件的历史逻辑大小，不是实测磁盘可用空间增量。临时旧资源回退副本已经移除，无法再用原路径直接回滚；当前运行资源、PNG工程、调试符号和审计证据继续保留。清理后重新校验dist全部48,415个文件的路径、长度和SHA，完整内容指纹与清理前一致；VPK、符号归档和画质审计归档的SHA也一致。

## 目录约定

| 路径 | 保留内容 |
| --- | --- |
| `knife/` | 引擎、原生后端、生成索引/shader、探针与许可证 |
| `tools/` | 构建、转换、验证及回归；不按单一平台的未使用警告删除公共代码 |
| `doc/` | 当前技术手册；旧阶段结论标明历史范围 |
| `doc/evidence/` | 小型身份和诊断证据，原构建收据不因后续整理而重写 |
| `项目截图/` | README实机截图 |
| `dist/TSUKIHIME-RE/assets/` | 唯一运行素材树 |
| `dist/TSUKIHIME-RE-540p-Compact-image-source/` | 用户保留的独立PNG工程 |
| `release/` | 当前VPK、画质对比图及`symbols/`内配套压缩调试符号；不长期保留重复EBOOT和旧VPK |
| `.work/`、Cargo target、Python cache | 可再生成的临时输出，不放唯一源码、密钥或存档 |

SDK、Rust工具链、密钥和原始NSP位于仓库外。本轮不操作其他项目或WSL外部缓存。删除WSL文件也不等同于Windows VHDX自动缩小。

## 后续维护清理入口

本次清理已完成。以后构建/转换重新生成临时文件时，可关闭相关任务后在本项目根目录的本机终端运行：

```powershell
python -B tools/clean-project.py
python -B tools/clean-project.py --apply
```

第一条只预览；核对清单后第二条删除。工具保护dist、release、Git、doc/evidence、源码和vendor，拒绝越界父路径；选中的链接仅移除链接，不递归外部目标。`--keep-work NAME`可保留一个工作中的直接子目录。工具还会选择嵌套Cargo target、旧doc日志和已解压工具下载ZIP；执行时以最新预览为准。

## 文档与身份规则

1. 中英README同步当前安装范围、版本、控制和验证边界；详细实现集中到技术文档。
2. 优化机制见`optimizations.md`，预算见`performance.md`，shader见`shaders.md`；历史收据不伪装成新实机结果。
3. 只改文档/工具不重打VPK。本轮五个工具输入与打包时hash不同，差异记录于维护收据；引擎输入保持一致。
4. 素材变化必须生成配套profile/atlas/stream身份并构建VPK；不能手改清单绕过检查。
5. 检查文档链接、相关回归及保留文件身份。清理失败、测试跳过均如实记录。
6. 默认本地修改，不自动提交、推送或发布；当前分支`codex/mofa-vita-sync-20261113`。

历史维护：[11月13日](evidence/repository-maintenance-20261113.json)、[11月6日](evidence/repository-maintenance-20261106.json)。历史释放量不累计冒充本轮结果。
