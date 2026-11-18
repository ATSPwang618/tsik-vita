# 交付身份与验证

[文档导航](README.md) · [证据索引](evidence/README.md) · [迁移记录](mofa-sync-20261113.md)

## 当前本地 VPK：2026-11-14

| 项目 | 值 |
| --- | --- |
| 路径 | release/knife-vita-tsukihime-540p.vpk |
| build tag | tsukihime540-display-tier-20261114 |
| 大小 | 5,500,217 字节（约 5.25 MiB） |
| TITLE ID / APP_VER / ATTRIBUTE2 | KNIF00541 / 00.01 / 12 |
| 目标 | armv7-sony-vita-newlibeabihf，ELF32 ARM |
| 默认 profile | hardware-test；44 项已知开关中启用 41 项 |
| 离线程序 | 166；无运行时 shader compiler / cache IO |
| 身份检查 | 372 个源码/工具输入 hash；20 个包成员 SHA/CRC；LiveArea 与源码字节一致 |

~~~text
VPK SHA-256:
602b1279da18a09d3d35785c0030357a5161ec469ecaf7204c265458e768359c
eboot SHA-256:
2f5f0e0d40988f80342e011ed8204085abb5f442af505277ed9fea333e74e051
assets/vita-540p-assets.json SHA-256:
88ba4bba039def635cdbb0fe31ceaf5613094498b171e4b47cbd0f5540aa9dfa
~~~

[构建收据](evidence/current-build.json)记录实际输入、编译参数及包成员。[当前验证 JSON](evidence/current-validation.json)保存检查统计及临时日志 hash；临时路径清理后仅用于追溯。

## 本轮显示层验证

13,775张提升图片通过正式Archive/compact解析、生产Rust GXT像素解码、低层原字节、同DXT载荷和alpha误差检查。全包16,764文件哈希、31,624工程记录哈希与813次生产C图片解码通过。游戏157、core55、renderer208、显示层7、导出5、重建9项测试通过。源身份、ELF32 ARM、20个包成员SHA/CRC、LiveArea和独立EBOOT一致性通过。

未重新执行历史音频/perf/render-api及原生shader数学套件；宿主像素验证不能代替GXM实机渲染。详见[本轮收据](evidence/display-tier-quality.json)；[上轮同尺寸构建](evidence/original-quality-build-20261114.json)与[验证](evidence/original-quality-validation-20261114.json)保留历史身份。

## 2026-11-14工具维护

用户手动清理临时文件后，已复核`.work`和两处Python缓存不存在，`knife/target`为空。dist的48,415个文件完整内容指纹及VPK、符号、审计归档SHA均与清理前一致，详见[维护收据](evidence/repository-maintenance-20261114.json)。本次文档更新未重新构建或进行实机测试。

本轮只删除工具中的无用导入/绑定并明确hashlib依赖，未改引擎或重打包。构建收据372项中的5个工具输入因维护变化，367项仍匹配；原收据不重写，差异和新跑工具测试见[维护收据](evidence/repository-maintenance-20261114.json)。当前VPK、素材和PNG工程身份保持。

## 历史仓库维护

2026-11-13 仓库整理删除无引用常量及失效交付脚本，当时保留迁移 VPK 和素材原字节，没有重新打包。构建收据 361 项是打包时身份；该维护阶段的 gallery.rs、prepare_vita_ui_ranges.py 两项因删除死常量与收据不同，其余 359 项一致。差异和新跑的游戏 157 项、工具回归及包身份检查见[维护收据](evidence/repository-maintenance-20261113.json)。下表仍是迁移阶段的完整测试，不冒充此次重新运行全部测试。

## 迁移阶段实际通过的检查

| 范围 | 结果 |
| --- | --- |
| 稳定配置 Rust | 465 通过 / 0 失败 / 0 忽略，游戏 157、音频 29、core 53、perf 9、renderer 208、render-api 9 |
| 非稳定 renderer | 208 通过，验证共享配置 |
| 原生拷贝与路由 | 69 案例 / 8,901 检查 |
| 压缩上传 | 95 / 1,343；负向突变按预期失败 |
| 特效输入 | 933 / 2,799；5 个预期失败负向控制 |
| 新候选输入 | 普通材质 746、模糊 22、全源 PsOp 11,144 检查；内部 ID 越界负向控制 |
| 纹理池、真实预留、无损存储 | 5/89、12/154、39/587（案例/检查） |
| 非月姬 runtime cache | 58 / 3,159 |
| 公共离线程序 | 85 个真实 GXP 通过生产 C validator；驱动 program check 为 double |
| 全 24 PsOp 数学 | 1,969,593 个源公式 F32 案例、121 个独立 RGBA8 锚点，含负向控制 |
| 材质、有序 7/7 链 | 各 400,000 案例；材质另有 1,170 个 C 输入检查 |
| Python | shader 4、月姬素材 23、UI ranges 7、GPU replay 15 |
| 离线 shader | 166 个程序各编译两次字节一致，生成器/头/输入身份通过 |
| 素材 | 16,764 数据文件完整 SHA；14 个转换图集的 304 成员字节相同，其他文件记录不变 |
| ARM 与包 | release 构建、ELF32 ARM、包结构、完整输入与成员身份核对通过 |

原始结果摘要见[测试记录](evidence/mofa-sync-tests.txt)。原生测试使用 ASan/UBSan 与 SDK doubles，后者不执行 GXM GPU。最终构建前只恢复未改源码行的原换行格式，测试源码的规范化内容不变。

旧 stable 5 项预算假设问题已修正并重跑：零预算路径验证不分配及保持命令，过大分组验证提前回退，余量依据配置。没有为测试扩大预算。恢复存档回归覆盖 Witch/Tsukihime 两种布局，包括月姬 CONTINUE 位置和失败写入回滚。

## 复现入口

从仓库根执行，临时输出放 .work，不复制 dist：

~~~sh
python3 -B -m unittest discover -s tools -p 'test_offline_shaders.py'
python3 -B -m unittest discover -s tools -p 'test_tsukihime_*.py'
python3 -B -m unittest discover -s tools -p 'test_prepare_vita_ui_ranges.py'
python3 -B -m unittest discover -s tools -p 'test_vita_gpu_replay.py'
python3 tools/compile-vita-offline-shaders.py --check
python3 -m vita_asset_pipeline.asset_profile --assets dist/TSUKIHIME-RE/assets --output knife/knife-platform-vita/src/asset_profile_tsukihime_540p.rs --check
python3 -m vita_asset_pipeline.atlas_index dist/TSUKIHIME-RE/assets knife/knife/data/vita_atlas_index_tsukihime_540p.rs --archive w_allui --check
python3 tools/check-vita-package.py release/knife-vita-tsukihime-540p.vpk KNIF00541 --release
bash tools/test-vita-reservation.sh
bash tools/test-vita-lossless.sh
bash tools/test-vita-compressed.sh
bash tools/test-vita-gxm-copy.sh
bash tools/test-vita-effects-inputs.sh
bash tools/test-vita-offline-programs.sh
~~~

Linux/WSL 宿主 Rust，进入 knife 后执行：

~~~sh
cargo test --locked --offline -p knife-render -p knife-perf -p knife-core -p knife-render-api -p knife-audio -p knife --features tsukihime -- --test-threads=1
cargo test --locked --offline -p knife-render -- --test-threads=1
~~~

Rust/SDK、GStreamer 开发依赖等需事先安装。全局 mask 测试采用单线程。[构建依赖](build.md) · [工具](../tools/README.md)。

## 历史证据与边界

- [11 月 6 日构建](evidence/offline-build-20261106.json)、[验证](evidence/offline-validation-20261106.json)保留原 109 程序和 stable 5 项失败事实。
- [11 月 2 日素材验证](evidence/stable-assets-validation.json)记录旧包的解码、布局和历史48 MiB压力夹具。本轮重新执行全包校验与813次PNG/语言分片解码，但没有重跑历史压力夹具。
- CPU低层512 KiB策略和原字节保持；原生高层提升物理尺寸、重采样alpha，DXT载荷不变；UI沿用11月13日容器。离线文件和像素校验不等于实机渲染验证。

实机待验收：双语言 title/菜单/鉴赏；CONTINUE 与恢复档；原失败点 scene=1、pc=5309；重场景音频；half 像素、tiled 目标、混合链和 blur 的 GPU 对比；长时间运行及内存峰值。

hardware_verified、gpu_timing_verified、gpu_pixel_equivalence_verified 均为 false。魔夜实机成绩、宿主通过数和静态指令缩短均不能直接换算成本版月姬 FPS、全路线兼容或永久零显存失败保证。
