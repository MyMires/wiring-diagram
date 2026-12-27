---
name: test-wiring
description: 根据接线参考图、接口资料或实物照片制作测试接线图。适用于测试台架、设备、模块和治具的接线，支持构建配件模板、录入命名网络、校验端子及自动排版输出 SVG 或 PDF。
---

# 测试接线

使用任务指定或环境已配置的接线工具，以该工具的命令帮助、模板查询结果和支持的工程格式为准。下文用 `part`、`validate`、`render` 分别指查件、校验和出图。涉及写入器件库时，选择能读取所编辑模板的工具入口。工程文件路径由任务指定。

1. 用 `part` 查询当前工具可用的模板。用 `part 型号` 查最新模板，或用 `part 型号@版本` 查询固定版本。工程实例带 `parameters` 时，用同一组 `--parameters` 查询有效端子。选定模板后，必须查阅对应版本的器件 `README.md`，并用模板文件和实例参数核对器件文档规定的文字与接口。[器件文档约定](references/templates.md#维护器件文档)
2. 建立或修改模板时，根据参考资料确认型号、端子、次序、方向和视图，在该版本的 README 中建立或维护[实例位号规范](references/templates.md#维护器件文档)。先让模板通过 `part` 检查，再引用到工程。[制作器件模板](references/templates.md)
3. 在工程 JSON 录入实例、图页和网络。沿用已确认的位号。分配新位号时，用 `part` 返回的 `reference_prefix` 加工程内尚未使用的序号，再按[模块各位置的文字](references/projects.md#模块各位置的文字)核对图面。模板与实物的差异、推断和待确认事项只写在图外交付说明中。元件可独立、串接或跨接绘制。按图面要求设置器件方向和文字方向。网名可独立选择跟随引线末段。将同一网络的端子填到同一个 `members` 列表。网名使用可核对的 `设备标识-实际点位`，优先取供电端，其次取 DUT 端，其他单向信号取上游输出端。[器件位号](references/projects.md#器件位号) · [引线组](references/projects.md#引线组) · [文字方向](references/projects.md#调整符号尺寸和管脚间距) · [网名方向](references/projects.md#网名方向) · [网络命名优先级](references/projects.md#网络命名优先级)
4. 按用户指定的样式出图。v2 工程用 `module_style` 配置模块外框及标题，用 `net_label_style` 配置网名外框，也可逐实例或逐网覆盖。用 `colors` 分别设置模块内部和外部引线颜色。独立模块默认自动缩放，指定比例时用 `module_scale`。串联或跨接元件用 `component_scale` 指定比例。[模块样式](references/projects.md#模块样式) · [网名样式](references/projects.md#测试网络标签样式) · [模块比例](references/projects.md#模块缩放) · [元件比例](references/projects.md#独立或组合绘制)
5. 执行 `validate 工程.json`，逐项对照网络端点，并检查标准错误中的网名和缩放警告。执行 `render 工程.json 输出.svg` 或 `.pdf`，打开成图，核对标题、小字、内部标签、端子和网名。检查引线与端子对齐、可重排模块直出、元件两端导线等宽，以及网名框和元件文字的净空。有跨接组时核对接点。有实物图面时核对照片锚点和标记圈间距。放大检查单位前缀、网名下标和端子文字，确认引线未遮挡文字。[图面复核](references/projects.md#图面复核)发现差异时调整工程配置并重新出图。[管脚间距](references/projects.md#调整符号尺寸和管脚间距) · [跨接组排版](references/projects.md#自动排版跨接组)

以资料确认的端子和接线为准。碰到不明确的针脚、信号或图像锚点时，把具体位置和待确认内容记录下来，先完成已能确认的部分。交付工程 JSON、用户所需的生成图，以及为本次任务新增或修改的模板。后续接线和分页从工程 JSON 维护并重新出图。
