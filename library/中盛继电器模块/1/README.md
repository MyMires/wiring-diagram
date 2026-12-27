# 中盛继电器模块@1

本版本提供符号视图，用于绘制该型号的数字输入、继电器输出和通信接线。`Xn` 是数字输入，`COM` 是数字输入公共端。每组输出有 `COMn`、`NOn` 和 `NCn`。固定接口包括 `A/H`、`B/L`、`DC+` 和 `DC-`。

## 使用方法

`inputs` 和 `outputs` 均支持 0–64，默认各 16，至少有一项大于 0。`has_nc` 默认为 `true`，设为 `false` 时输出仅包含 COM 和 NO。减少通道数会移除超出配置的编号端子。`inputs: 0` 时省去全部 `Xn` 和输入公共端 `COM`。`outputs: 0` 时省去全部输出触点。

`channel_start` 和 `channel_end` 可指定单个符号显示的通道范围，端子保留原通道号。省略起点时从 1 开始，省略终点时以输入数和输出数中的较大值为准。`part` 返回的 `parameters.channel_end.default` 同步反映这一规则。默认 16 入 16 出时为 16，8 入 8 出时为 8，64 是板型上限。改变通道数时建议省略终点或按新参数重新查询。显式填写的范围须在实际通道内。需要显示全部通道的分页工程使用 `segments`。

`show_interfaces` 默认为 `true`，供电、通信和输入公共端随符号显示。设为 `false` 时，查件和出图同时隐藏这些端子，网表仅接受当前配置可用的端子。`station` 用文本填写以保留前导零。新工程使用 `DC+` 和 `DC-`，旧工程的 `V+` 和 `V-` 仍可解析。旧模板 ID `中盛16入16出继电器模块` 和 `zhongsheng-relay-16in16out` 也可解析。

```json
{"id":"relay","reference":"RB1","template":"中盛继电器模块@1","sheet":"P01","station":"01","parameters":{"inputs":8,"outputs":8}}
```

查询配置后可用的端子。

```sh
python wiring.py part 中盛继电器模块@1 --parameters '{"inputs":8,"outputs":8}'
```

## 实例位号规范

新工程的整块继电器板用 `RB` 加序号，例如 `RB1`，单颗继电器使用 `K` 系列。`part` 返回整板的推荐前缀 `RB`。每个前缀从 1 起编号，已有位号和项目编号规则优先。板上的端子通过通道号区分，通信站号填 `station`。

## 图面文字

- 标题由实例位号和模板名称「中盛继电器模块」组成。上例显示 `RB1 中盛继电器模块`。
- 小字显示 `inputs`、`outputs` 配置的整块板通道数，省略数量为零的类型。有站号时追加 ` · 站号 {station}`。上例显示 `8 入 / 8 出 · 站号 01`。纯输出实例使用 `{"inputs":0,"outputs":16}`，有 02 站号时显示 `16 出 · 站号 02`。通过修改通道参数更新小字，工程实例省略 `note`。
- 图符内的端子字样采用当前配置的端子定义。

[端子定义](part.json) · [默认符号](symbol.svg) · [通道配置](channel-layout.json)

[六种配置示例](../../../projects/zhongsheng-voltage/project-relay-variants.json) · [纯输入与纯输出 SVG](../../../projects/zhongsheng-voltage/wiring-relay-variants-p01.svg) · [混合配置 SVG](../../../projects/zhongsheng-voltage/wiring-relay-variants-p02.svg)

## 分页显示

在一个实例设置 `segments`，每项指定 `sheet`、`start`、`end`，首项的图页需与实例 `sheet` 一致。各范围须互不重叠并覆盖全部通道。启用 `show_interfaces` 时，供电、通信和输入公共端只显示在首个分段。各页共用同一个实例 ID，网表仍使用 `relay.NO64` 等端点。分段实例可配置 `module_scale`。下方 64 路示例每页显示 16 路，四页均使用 1.5 倍比例。组合元件、引线组和 `layout` 适用于未分段的实例。[模块缩放](../../../skills/test-wiring/references/projects.md#模块缩放)

[64 路工程](../../../projects/中盛继电器64路/project-64.json) · [第 1 页](../../../projects/中盛继电器64路/wiring-64-p01.svg) · [第 2 页](../../../projects/中盛继电器64路/wiring-64-p02.svg) · [第 3 页](../../../projects/中盛继电器64路/wiring-64-p03.svg) · [第 4 页](../../../projects/中盛继电器64路/wiring-64-p04.svg)
