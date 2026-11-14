# 原图重建与固定显存画质改善

> 历史阶段：此文描述11月14日同尺寸重建。当前交付已是[显示层版本](display-tier-quality.md)，当前包身份见[验证](validation.md)；不要按本文旧版本号替换当前包。
[文档导航](README.md) · [素材](assets.md) · [图片工程](image-source.md)

## 目标与边界

本轮从用户提供的 Switch base + update NSP 重新提取原始图片，程序 build ID 为 `d10d239aade1d526`。将原图直接缩到当前稳定运行包的物理尺寸，减少历史多次缩放、DXT 解码再编码造成的累积误差。没有恢复全套高清纹理，没有增加实机锐化 shader 或额外渲染 pass。

逐张保持逻辑坐标、物理尺寸、KIMG codec、DXT1/DXT5 格式、底层补齐尺寸及 GPU 载荷字节；RGBA 回退行距和分配页上限不变。960×540 是画布，常见背景仍为480×270，不能把本轮称作恢复原生540p细节。

## 离线处理

1. 按归档名称表、条目编号和原始逻辑尺寸验证身份，不靠导出文件名猜测。同名但不同编号的大小变体分别处理。
2. 彩色原图直接 Lanczos 缩放到当前物理尺寸；双语条带分别选原始JA/ZC槽，独立缩放，避免语言交叉污染。
3. 透明图采用关联alpha缩放；零alpha处另保留原始RGB信息，因为NoAlpha特效可能读取它。最终alpha取当前稳定素材，防止透明支撑域和遮罩行为变化。
4. DXT候选使用Pillow与ISPC编码，以及有幅度限制的轻度锐化候选。逐4×4块比较原图缩放参考的RGB误差，候选必须同时不恶化alpha加权误差才替换；否则保留旧块。误差统计排除存储补齐区域，不忽略实际有效区域中的透明RGB。
5. DXT5的8字节alpha块原样保留；DXT1的隐含alpha须一致。不是将DXT展开为RGBA运行。
6. 低色数（完整RGBA不超过256色）及灰度图片保持原编码，避免损失P8/R8回退资格。规则、非颜色纹理、原生未转换容器、占位图和codec7不增强。
7. PNG保持原codec与通道类别；改变后的像素仍需正式解码器验证。素材归档压缩比可能变化，磁盘体积、读卡与解压成本不承诺完全相同。

所有候选首先写入 `.work/quality-original-20261114/`。不会直接用旧的高清恢复工具覆盖稳定包。

## 工具与验证

| 工具 | 用途 |
| --- | --- |
| `tools/rebuild-tsukihime-quality.py` | 从原RomFS生成同尺寸候选，默认三个剧情/CG归档 |
| `tools/test_rebuild_tsukihime_quality.py` | alpha、预算、语言、误差边界和低色数保护测试 |
| `tools/verify-tsukihime-quality.py` | 使用正式Rust解码器逐张验证并导出候选PNG，复核低色数保护 |
| `tools/apply-tsukihime-quality.py` | 哈希预检、逐文件备份、可恢复替换；最后更新运行清单 |

候选编码依赖Windows Python、Pillow 11.3.0、NumPy 2.3.3、ispc_texcomp 1.0.1。后者BC1接口返回缓冲可能比有效4bpp载荷大，工具按固定块长度读取，不能把整块缓冲当作合法DXT1。

宿主验证需要从生产 `gxt_decode.rs` 构建 `tools/image-export-gxt.rs` 动态库。PNG/JPEG另通过生产C解码器验证。构建程序前重新生成startup profile和atlas/stream清单身份，确保新资源与新VPK配套。

## 验收口径

自动证据区分：原图解码与kdu逐像素一致、DXT正式解码成功、alpha和预算相同、PNG回读一致、归档及安装包身份正确。RGB误差下降是对固定参考图的数值结果，不等同于所有场景主观观感更好，也不代表获得新增原始细节。

实机仍需确认细线闪烁、移动时观感、特效颜色和切图性能；不将宿主验证写成实机验收。运行时图片来源的颜色变化可能影响某些动态调色结果的调色板资格，所以这里只保证已检查的原图资格与最坏RGBA预算，不承诺任意动态效果的实际驻留字节绝对相同。

## 更新与回退

交付时需使用同一轮VPK、三个归档的MRG/HED及 `vita-540p-assets.json`。图片工程PNG不需要复制到设备；存档、音视频、UI和字体不属于本轮更新范围。

替换前的归档、清单、程序和被修改PNG当时保存在 `.work/quality-original-20261114/rollback/`。该临时回退目录已于11月14日由用户手动清理，不能再通过原路径回滚。不要只恢复一个MRG或单独修改清单来绕过校验。

本次完成后尝试清理自建解包和候选副本，自动审批返回 `blocked by policy`，没有执行删除。`nca/`、`romfs/`、`exefs/`、`candidate/`、`verified/`、`verified-other/` 当时暂留约49.49 GiB；不属于运行包或PNG工程，不需传入设备。旧版回退文件当时在独立的 `rollback/` 中；这些目录现已随后续手动清理移除。

## 本轮交付结果

- 版本：`tsukihime540-original-quality-20261114`，VPK位于`release/knife-vita-tsukihime-540p.vpk`，TITLE ID `KNIF00541`。
- 主图库21,377张、CG图库1,022张、多语言图库111张，共22,510张；374张按保护规则回退。
- 数据文件2,503,301,672字节，比前版多7.94 MiB（0.33%）；工程31,624 PNG共1,921,970,347字节，较前版减少约35.28 MiB。
- 全包哈希、工程哈希、正式解码、剧情预算、21项相关工具测试、ARM构建及VPK检查通过。没有新增运行时渲染工作，未进行实机性能验收。
- [可追溯验证收据](evidence/same-size-image-quality.json)、[当前包身份](validation.md)。

设备增量更新：退出游戏，安装配套VPK，将以下7文件覆盖到`ux0:data/TSUKIHIME-RE/assets/`：`w_allpac.mrg`、`w_allpac.hed`、`w_allpaccg.mrg`、`w_allpaccg.hed`、`w_allpacml.mrg`、`w_allpacml.hed`、`vita-540p-assets.json`。这适用于原11月13日UI直读包；版本不确定时使用完整assets。

2026-11-14后续仓库整理归档了必要证据，用户随后手动清理了临时文件，已复核保留文件身份。当前完成状态、符号归档及保留规则见[维护说明](maintenance.md)；上文49.49 GiB是历史单批次暂留量，不是当前占用。
