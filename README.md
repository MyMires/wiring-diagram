# 测试治具接线图

从器件模板和工程 JSON 生成测试治具接线图。`part` 查询模板和端子，`validate` 检查网表与排版，`render` 输出 SVG 或 PDF。发布记录与对应源码见 [GitHub Releases](https://github.com/MyMires/wiring-diagram/releases)。

## 从源码运行

在源码仓库根目录运行，保留 `wiring.py`、`wiring_version.py`、`library/` 和 `native/assets/` 下的字体。源码版使用 Python 3.11+ 和 `pymupdf-lite`。[PDF 引擎](https://pypi.org/project/pymupdf-lite/2.1/)

```sh
python -m pip install -r requirements.txt
python wiring.py --version
python wiring.py part
python wiring.py part 串口转换器
python wiring.py part 串口转换器@1 --parameters '{"left":"USB","right":"TTL"}'
python wiring.py validate projects/serial-converter/project.json
python wiring.py render projects/serial-converter/project.json projects/serial-converter/wiring.svg
python wiring.py render projects/serial-converter/project.json projects/serial-converter/wiring.pdf
```

## Windows 单文件版

从发行页下载 `wiring.exe`，放到工程目录里即可运行，适用于 Windows 10 和 11 x64。原生版内置出图引擎、中文字体和构建时的器件库。工程 JSON 与它引用的实物照片随工程目录保存。[下载 wiring.exe](https://github.com/MyMires/wiring-diagram/releases/latest/download/wiring.exe)

在仓库根目录运行以下命令。可用 `part` 查看 EXE 内置的模板及其版本，也可按下方命令从当前源码构建。

```powershell
.\wiring.exe --version
.\wiring.exe part
.\wiring.exe validate .\projects\serial-converter\project.json
.\wiring.exe render .\projects\serial-converter\project.json .\wiring.svg
```

修改器件库后可以重建单文件。以下命令适用于装有 Rust 和 MinGW-w64 的 Linux 构建机。产物位于 `native/target/x86_64-pc-windows-gnu/release/wiring.exe`。第三方许可声明随发行下载，也可通过 `wiring.exe --licenses` 查看。

```sh
rustup target add x86_64-pc-windows-gnu
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-C target-feature=+crt-static" \
  cargo build --locked --release --manifest-path native/Cargo.toml --target x86_64-pc-windows-gnu
```

## 工具版本

当前源码版本为 `0.8.1`。本版修复单位前缀和网名下标缺失、连续空格合并、1BXRR16 引线压字、实物接点标记重叠及中盛继电器结束通道默认值错误。工程格式仍为 v1 和 v2。

工具版本采用 `主版本.次版本.修订号`。发布时同步更新 `wiring_version.py`、`native/Cargo.toml` 和锁文件。重新构建后，核对源码版和 Windows 版的 `--version`、EXE 文件属性及代表性工程出图。Git 标签 `v<版本号>` 指向已经验证的发布提交。[源码版本](wiring_version.py) · [原生构建配置](native/Cargo.toml)

当前工具读取 v1 和 v2 工程 JSON。模块与网名样式、引线组、组合元件缩放、实例旋转、尺寸及管脚间距等配置使用 `"version": 2`。`型号@版本` 选定器件模板版本。[工程格式](skills/test-wiring/references/projects.md) · [模板格式](skills/test-wiring/references/templates.md)

## 出图与校验提示

- 核对 [电感和电容示例](projects/模块接元件/常用元件等宽接线/wiring.svg) 中的 `10 µH`、`47 µF` 和网名中的数字下标，如 `U₁`、`U₂`。工具使用随仓库提供的 [Noto 字体](native/assets/THIRD-PARTY-NOTICES.txt)。若工程文字缺字，`validate` 和 `render` 会报告字符和 Unicode 码位，停止出图。请按原始资料确认可替代的标记。
- 网名中的连续空格会保留。仅空格数量不同的网名仍属不同网络，工具会提示复核。避免依靠空格数区分端点。
- 固定 `module_scale` 低于模板自动缩放下限时保留指定比例，提示复核可读性。实物图按接点间距缩小标记圈，仍放不下时报告相邻端子。优先放大模块或拆页，保持真实锚点位置。
- 以上警告写到标准错误，正常结果仍以 JSON 写到标准输出。校验失败的退出码为 2。旧图请用原工程重新生成并核对，尤其是微量单位和网名。

在仓库根目录运行以下回归检查。最后一行在 Linux 上使用同一批用例检查原生版，可将 `WIRING_EXE` 设置为其他构建产物路径。

```sh
cargo test --locked --manifest-path native/Cargo.toml
cargo build --locked --manifest-path native/Cargo.toml
python -m unittest discover -s tests
WIRING_EXE=native/target/debug/wiring python -m unittest discover -s tests
```

## 器件库

用 `part` 查询当前可用模板。每个版本的 `library/型号/版本/README.md` 介绍用途、接线端子、配置方法和使用限制，附工程实例示例。新增模板或改变接口、参数和视图时，同步更新对应版本的说明。[器件文档约定](skills/test-wiring/references/templates.md#维护器件文档)

按钮、电阻、电容和二极管可在同一类模板中配置触点或符号类型。常开与常闭用 `contact` 选择，有无极性用 `polarized` 选择，功率电阻和 LED 用各自的 `kind` 选择。网表使用所选配置的端子。[按钮](library/按钮/1/README.md) · [电阻](library/电阻/1/README.md) · [电容](library/电容/1/README.md) · [二极管](library/二极管/1/README.md)

中盛电压采集模块第 2 版支持电压、电流、电阻和电压电流混合采集。用 `wiring` 选择双端或公共端接法，用 `first_channel` 设置起始通道序号。标题下方可同时显示通道数、量程和站号。[模板说明](library/中盛电压采集模块/2/README.md) · [新版 SVG 端子对照](projects/zhongsheng-voltage/wiring-acquisition-modes.svg) · [预览工程](projects/zhongsheng-voltage/project-acquisition-modes.json)

所有器件都可用 `part` 查询当前配置的推荐位号前缀 `reference_prefix`。新实例采用前缀加序号，完整位号填入 `reference`，同一工程跨页校验重复位号。[完整位号表](skills/test-wiring/references/projects.md#器件位号)

## 示例工程

`library/` 存可复用的器件模板，`projects/` 存接线工程和生成图。模板目录使用中文名称，保留实际型号和接口缩写。模板目录名与 `part.json` 的 `id` 一致，工程可用 `"template": "气阀控制"` 选最高数字版本，或用 `"template": "气阀控制@1"` 固定第 1 版。实例的 `name` 可单独设置显示名称。仍在库中且设有兼容映射的模板，可用旧标识加载。

串口转换器示例使用同一个 `串口转换器@1` 模板，通过 `parameters.left` 和 `parameters.right` 选择接口。图上的设备位号为 `TFC1`、`TFC2`、`TFC3`，小字分别显示「USB 转 TTL」「RS232 转 RS485」「RS422 转 RS485」。[工程 JSON](projects/serial-converter/project.json) · [SVG 预览](projects/serial-converter/wiring.svg) · [模块文档](library/串口转换器/1/README.md)

`part` 返回可编辑字段、端子和支持的图面。带实物照片的模板可用 `view: "photo"`，符号和照片共用端子 ID。器件库保留灯板、旧 USB 转 TTL 和四模块历史工程所用的原版模板，旧工程可用原 JSON 重新出图。[灯板单页 SVG](projects/lamp/wiring-one-page.svg) · [USB 转 TTL 旧图](projects/usb-ttl/wiring.svg) · [四模块旧图](projects/four-modules/wiring.svg)

中盛综合示例由 16 入 16 出继电器板和 8 通道电压采集模块组成。继电器按 1–8 路、9–16 路分两页，使用模板原尺寸，45 个网络跨页沿用原网名。若参考图只给出本工程内的一个端子及外部网名，在该网络设置 `"external": true`，并保留本工程已知的端子。[工程](projects/zhongsheng-voltage/project.json) · [第 1 页](projects/zhongsheng-voltage/wiring-p01.svg) · [第 2 页](projects/zhongsheng-voltage/wiring-p02.svg) · [两页 PDF](projects/zhongsheng-voltage/wiring.pdf) · [历史单页 SVG](projects/zhongsheng-voltage/wiring.svg)

- 中盛继电器的输入、输出通道数和图面小字共用一组参数。零通道对应的端子和字样会省略。[六种配置工程](projects/zhongsheng-voltage/project-relay-variants.json) · [纯输入与纯输出](projects/zhongsheng-voltage/wiring-relay-variants-p01.svg) · [混合配置](projects/zhongsheng-voltage/wiring-relay-variants-p02.svg)
- 中盛继电器支持最多 64 路输入和输出，并通过 `segments` 将同一模块按指定范围拆到不同图页；`has_nc` 可控制常闭触点。四页示例将 `module_scale` 设为 1.5，以便查看端子编号。[64 路示例](projects/中盛继电器64路/project-64.json) · [第一页](projects/中盛继电器64路/wiring-64-p01.svg) · [配置说明](library/中盛继电器模块/1/README.md)
- 通用 USB HUB 支持 1～16 个下行接口，可选择有源或无源。示例使用位号 `HUB1`。[模板说明](library/USB-HUB/1/README.md) · [示例图](projects/USB集线器示例/wiring.svg)
- 中盛参数化工程展示站号和通道数设置。[工程](projects/zhongsheng-voltage/project-channels.json) · [接线图](projects/zhongsheng-voltage/wiring-channels.svg) · [继电器用法](library/中盛继电器模块/1/README.md) · [采集模块用法](library/中盛电压采集模块/1/README.md)
- 中盛继电器串联示例将 100 Ω 和 1 kΩ 电阻画在模块两侧的端子引线上。[工程](projects/zhongsheng-voltage/project-inline.json) · [接线图](projects/zhongsheng-voltage/wiring-inline.svg)
- 多配件示例在同一页展示开关电源、中盛继电器、电压采集模块、串联电阻和独立电容。[工程](projects/zhongsheng-voltage/project-multi-part.json) · [接线图](projects/zhongsheng-voltage/wiring-multi-part.svg)
- 反馈滤波示例从电压采集模块的 1、2 通道直出。跨接电容的规格文字位于上下两只串联电阻之间，与它们共列。[工程](projects/zhongsheng-voltage/project-feedback-filter.json) · [接线图](projects/zhongsheng-voltage/wiring-feedback-filter.svg)
- 行程开关与中间继电器工程展示重复开关和多组转换触点。中间继电器可用 `has_nc` 选择转换触点或常开触点。[S2、S3 串接工程](projects/limit-switch/project.json) · [四组触点工程](projects/中间继电器/project.json) · [四组触点接线图](projects/中间继电器/wiring.svg) · [中间继电器配置](library/中间继电器/1/README.md)
- 气阀控制和治具供电工程展示组合线路及其可配置的开关位号。[气阀控制工程](projects/air-valve-control/project.json) · [治具供电工程](projects/治具供电/project.json) · [治具供电接线图](projects/治具供电/wiring.svg)
- 常用电路元件工程展示独立符号及串画到继电器引线上的功率电阻。在元件实例填写 `inline_at` 选择组合端子，接线仍由 `nets` 定义。[工程](projects/常用电路元件/project.json) · [继电器与功率电阻接线](projects/常用电路元件/wiring-p01.svg) · [元件符号一览](projects/常用电路元件/wiring-p02.svg) · [组合绘制规则](skills/test-wiring/references/projects.md#独立或组合绘制)
- 串联和跨接元件可用 `component_scale` 设置符号比例。气阀控制示例对照默认 40% 与显式 60% 的电阻本体，外接导线保持等宽。[工程 JSON](projects/模块接元件/气阀检测串联/project-60.json) · [尺寸对照](projects/模块接元件/气阀检测串联/元件尺寸对照.svg) · [六种元件接线](projects/模块接元件/常用元件等宽接线/wiring.svg)

可重排模块优先让引线从端子直出。出图器根据网名标签、串联元件和跨接元件的净空自动拉开管脚，无需为普通引线配置引线组。固定模板在原有间距足够时也可直出。[管脚间距与直出](skills/test-wiring/references/projects.md#调整符号尺寸和管脚间距)

独立模块默认随页面自动缩放。在 v2 工程的实例上设置 `module_scale` 可固定模块比例，SVG 和 PDF 使用同一设置。[模块缩放配置](skills/test-wiring/references/projects.md#模块缩放)

配置引线组时，串联元件和其他行的网名可以共用横向空间。跨接元件只为它跨过的引线预留空间。左右直出引线组的竖向跨接按文字和接点净空计算管脚跨度，符号沿接线方向适应可用高度。如果跨接规格能放入串联元件的列宽，出图器将文字排在上下元件之间，共用同一列并按实际文字高度留净空。较长的横排规格可分行并利用跨接符号一侧的空位。[跨接组排版](skills/test-wiring/references/projects.md#自动排版跨接组)

`render` 根据扩展名出图。多页 SVG 使用 `wiring-p01.svg`、`wiring-p02.svg` 等文件名。SVG 文字以矢量轮廓输出，以保持显示一致，原文保存在图的描述元素中。

首版使用 A4 横向、按工程指定图页排版。配件实物模板随实例放置，图页还可通过 `photo` 附一张说明照片。达到可读尺寸下限仍放不下时，校验会指出需要拆分的图页。同一工程中，标有同一网络名的端子属于同一个网络，适用于同页和跨页接线。`validate` 输出每个网络的完整成员。

## 工程配色

v2 工程可用 `module_style` 设置模块默认外观，并在 `instances[].module_style` 按实例覆盖。同一个器件模板可以生成不同形状、颜色和标题框。[模块样式配置](skills/test-wiring/references/projects.md#模块样式) · [示例工程](projects/器件样式预览/project-module-style.json) · [工具生成的 SVG](projects/器件样式预览/01-模块本体.svg)

中盛继电器与电压采集模块使用同一套端子和网络，展示三种配色和标签样式。[浅黄直角](projects/中盛模块样式/浅黄直角/wiring.svg) · [浅蓝圆角](projects/中盛模块样式/浅蓝圆角/wiring.svg) · [黑白线框](projects/中盛模块样式/黑白线框/wiring.svg)

v2 工程支持给测试网络名加框。可在工程级设置默认标签，并按网络覆盖形状、填充色、边框色、文字色、圆角、边框宽度和内边距。[标签样式配置](skills/test-wiring/references/projects.md#测试网络标签样式) · [示例工程](projects/网络标签/project.json) · [SVG 预览](projects/网络标签/wiring.svg)

在工程 JSON 顶层填写 `colors`。`internal` 控制模块内导线、端点、端子文字和照片接点标记，`external` 控制外部引线和网名。两项都接受 `#RRGGBB`，也都可以单独省略。缺省项使用蓝色 `#1C5C94`，省略整个 `colors` 时两类线路均用该蓝色。接头和普通端子使用同一内部颜色。

四模块旧图展示了仅设置外部配色的效果。图中模块内部使用默认蓝色，外部引线和网名使用深橙色 `#9A4A16`。[查看生成的 SVG](projects/four-modules/wiring.svg)

## 测试接线 Skill

可以单独复制 `skills/test-wiring/` 目录使用。接线时提供可用的工具和工程路径，Skill 按当前工具支持的格式工作。器件用法由各版本目录的文档维护，工具发布和器件更新可按各自节奏进行。[测试接线 Skill](skills/test-wiring/SKILL.md)
