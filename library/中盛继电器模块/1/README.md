# 中盛继电器模块@1

本版本提供符号视图，用于绘制该型号的数字输入、继电器输出和通信接线。`Xn` 是数字输入，`COM` 是数字输入公共端。每组输出有 `COMn`、`NOn` 和 `NCn`。固定接口包括 `A/H`、`B/L`、`DC+` 和 `DC-`。

## 使用方法

`inputs` 和 `outputs` 均支持 0–64，默认各 16，至少有一项大于 0。`has_nc` 默认为 `true`；设为 `false` 时输出仅包含 COM 和 NO。超过 16 路的端子按现有编号规则扩展。大通道数模块可用 `segments` 按工程指定的通道范围拆到不同图页，范围必须不重叠且覆盖所有已配置的通道；供电、通信和输入公共端 COM 仅在首个分段显示，网络仍归属于同一模块。分段模块暂不支持组合元件、引线组和自定义 layout。减少通道数会移除超出配置的编号端子。`inputs: 0` 时省去全部 `Xn` 和输入公共端 `COM`。`outputs: 0` 时省去全部输出触点。`station` 用文本填写以保留前导零。新工程使用 `DC+` 和 `DC-`，旧工程的 `V+` 和 `V-` 仍可解析。旧模板 ID `中盛16入16出继电器模块` 和 `zhongsheng-relay-16in16out` 也可解析。

```json
{"id":"relay","reference":"K1","template":"中盛继电器模块@1","sheet":"P01","station":"01","parameters":{"inputs":8,"outputs":8}}
```

查询配置后可用的端子。

```sh
python wiring.py part 中盛继电器模块@1 --parameters '{"inputs":8,"outputs":8}'
```

## 实例位号规范

整块继电器板作为一个器件接线时，`reference` 推荐用 `K` 加序号，例如 `K1`，与同一工程的单颗继电器共用 `K` 编号序列。需要给整板和板上的继电器分别编号时，整板用 `RB` 加序号，例如 `RB1`，单颗继电器用 `K` 系列。每个前缀从 1 起编号，已有位号和项目编号规则优先。板上的端子通过通道号区分，通信站号填 `station`。

## 图面文字

- 标题由实例位号和模板名称「中盛继电器模块」组成。上例显示 `K1 中盛继电器模块`。
- 小字和端子都由 `inputs`、`outputs` 生成，小字仅显示大于 0 的通道数量。有站号时追加 ` · 站号 {station}`。上例显示 `8 入 / 8 出 · 站号 01`。纯输出实例使用 `{"inputs":0,"outputs":16}`，有 02 站号时显示 `16 出 · 站号 02`。通过修改通道参数更新小字，工程实例省略 `note`。
- 图符内的端子字样采用当前配置的端子定义。

[端子定义](part.json) · [默认符号](symbol.svg) · [通道配置](channel-layout.json)

[六种配置示例](../../../projects/zhongsheng-voltage/project-relay-variants.json) · [纯输入与纯输出 SVG](../../../projects/zhongsheng-voltage/wiring-relay-variants-p01.svg) · [混合配置 SVG](../../../projects/zhongsheng-voltage/wiring-relay-variants-p02.svg)

## 分页显示

在一个实例设置 `segments`，每项指定 `sheet`、`start`、`end`，首项的图页需与实例 `sheet` 一致。端子网络仍使用同一个实例 ID，例如 `relay.NO64`。

[64 路工程](../../../projects/中盛继电器64路/project-64.json) · [第 1 页](../../../projects/中盛继电器64路/wiring-64-p01.svg) · [第 2 页](../../../projects/中盛继电器64路/wiring-64-p02.svg) · [第 3 页](../../../projects/中盛继电器64路/wiring-64-p03.svg) · [第 4 页](../../../projects/中盛继电器64路/wiring-64-p04.svg)
