# 离线 shader 与像素运算精简

[文档导航](README.md) · [优化总表](optimizations.md) · [迁移记录](mofa-sync-20261113.md) · [验证](validation.md)

## 当前默认

2026-11-13 月姬构建使用 `offline_shaders.c`，将 **166 个 GXM 程序**嵌入 eboot；不加载运行时 shader 编译器，不读写磁盘 shader cache。默认 `hardware-test`，玩家无需 TXT 开关文件。

| 程序组 | 数量 |
| --- | ---: |
| quad 顶点 / 片元 | 2 |
| 基础特效：顶点入口 + 17 个片元入口 | 18 |
| 公共可选程序：快速入口、17 种混合链、全源 PsOp、材质变体 | 83 |
| 月姬原有专用程序：图片 8、文字 4、模糊 3、快照混合 24、fetch 混合 24 | 63 |
| 合计 | 166 |

GXP 总计 **309,264 字节**。每个程序各编译两次并比较字节，输入、宏、反射、大小及静态指令数见[清单](evidence/offline-shaders.json)。覆盖的是引擎 shader 入口与全部 24 种 PsOp，不代表已逐段验收全部游戏演出。

## 本轮减少的像素工作

- 全源材质按 24 种 PsOp 编译专用入口，避免运行时完整操作分派；原有月姬 24 个快照与 24 个 fetch 变体继续保留。
- 简单材质 OP1/6/13、OP7、有序 7/7 混合链、普通和分组材质变体减少不适用的采样、波纹、裁剪及分支。路由须同时满足输入与程序准入条件。
- 分组保守边界减少透明区域及最终合成绘制面积。未知覆盖、历史内容和失效源须回退，不能只按截图裁切资源。
- 33 项 FP32 模糊权重在 CPU 计算并上传复用，采样数、边界处理和归一化保留。
- `half-color` 为选定颜色输出的精度候选，当前默认启用；不是全 shader 改为 half，也不能视为已证明逐像素无损。tiled RGBA8 目标先做实际 GPU 写入/采样模式探测，失败回退；目标场景容量 2 失败回退 1。

编译参数保持 `-O3 -bestprecision -nofastmath -nofastint`。静态指令数包含分支体，不能直接换算 GPU 时间或 FPS。half-color、tiled-targets、rt-scenes-2 和全操作候选的本版实机收益尚未测量。

## ID、准入与内存

公共程序 ID 保持魔夜 0–107。月姬私有程序移至 128–191（143 空缺）；总槽数 192，避免原月姬 32–95 与魔夜新程序冲突。`shader-specialization` 开关移到 bit 43；C/Rust mask 同为 u64，**程序仍是 ELF32 ARMv7**。

基础必需程序先注册和链接，再尝试可选程序。缺失、校验失败、链接失败或输入不适用时回退到对应通用路径。快照与目标颜色读取不能互相误替代。公共 provider 和月姬 provider 共享一套内嵌数组，不另复制二进制。

192 槽的 ARM32 程序表相较上游原 64 槽增加 42,496 字节 MAIN 元数据，不是 CDRAM 纹理缓存；稳定文字/分组预算和零目标轮换预算保持原值。见[内存手册](performance.md)。

## 生成与校验

生成头是正式构建输入，常规打包无需 shader 编译器。从仓库根执行：

~~~sh
python3 tools/generate-ps-operation-shaders.py --check
python3 tools/generate-material-variants.py --check
python3 tools/compile-vita-offline-shaders.py --compiler /path/to/psp2cgc
python3 tools/generate-runtime-shaders.py
python3 tools/compile-vita-offline-shaders.py --check
python3 -B -m unittest discover -s tools -p 'test_offline_shaders.py'
bash tools/test-vita-offline-programs.sh
~~~

修改 PS/材质源变体时先运行对应生成器，再统一编译 GXP。唯一完整二进制生成入口是 `compile-vita-offline-shaders.py`；共享非月姬 runtime 源由 `generate-runtime-shaders.py` 维护。编译器和 Sony 模块不随仓库提供。

原生离线 validator 测试读取 85 个公共真实 GXP（含两个已有基础程序），使用生产反射检查；SDK doubles 不执行 GPU。数学回归、负向突变与实际包验证见[验证记录](validation.md)。

## 可选开发者 A/B

正常玩家无需操作。若只关闭月姬原有 63 个变体，在数据根自定义 `optimization-profile.txt` 写入 `hardware-test -shader-specialization`；删除覆盖文件恢复编译默认。`all` 是已准入基线的解析名，不等同于全部 44 个已知开关；旧的纯 `all` 覆盖有兼容扩展规则，带显式排除的覆盖仍保留。

启动日志应有 `mode=offline runtime_compile=0 cache_io=0`，结合执行计数和 capabilities 确认实际使用。默认允许不代表该场景已命中；零预算 stage-prefix/target-ring 仍不分配可选目标。
