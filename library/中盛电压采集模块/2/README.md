# 中盛电压采集模块@2

提供电压、电流、电阻及电压电流混合采集的符号视图，沿用第 1 版的固定接口。实际器件的采集能力、端子和量程以实物资料为准。[第 1 版](../1/README.md)

## 参数与端子

`channels` 支持 1–8，默认 8。`first_channel` 设置首个通道序号，接受 0–999 的整数，默认 1。通道号 `n` 从该值连续递增。`wiring` 设置接线方式，默认 `differential`（双端），可设为 `common`（公共端）。公共端模式在采集端子上方显示一个由整块模块共用的 `COM`。省略模板版本时工具选择库中最高版本，省略 `mode` 时本版使用 `legacy`。

| `parameters.mode` | 双端模式的每通道端子 | 公共端模式的每通道端子 | 推荐位号前缀 |
|---|---|---|---|
| `legacy`（默认，沿用第 1 版端子） | `An+`、`An-` | `An` | `VM` |
| `voltage`（电压采集） | `Vn+`、`Vn-` | `Vn` | `VM` |
| `current`（电流采集） | `In+`、`In-` | `In` | `IM` |
| `voltage_current`（电压电流混合采集） | `Vn+`、`Vn-`、`In+`、`In-` | `Vn`、`In` | `VIM` |
| `resistance`（电阻采集） | `Rn+`、`Rn-` | `Rn` | `RM` |

各模式都保留 `DC+`、`DC-` 供电端子、`A/H`、`B/L` 通信端子和 `PE` 接地端子。端子标签与端子 ID 一致，按通道从上往下排列。工程通过实例 ID 和有效端子 ID 引用端点，例如 `meter.V1+`、`meter.R0`、`meter.COM`。修改采集模式、接线方式或起始通道序号后，工程网表须使用新配置下的端子 ID。已有工程省略 `wiring` 和 `first_channel` 时，沿用从 1 开始的双端配置。

## 实例位号规范

新工程按表中的采集模式选择 `reference`，例如 `VM1`、`IM1`、`VIM1` 和 `RM1`。同一前缀从 1 开始编号，位号需在工程内唯一。`part` 的 `reference_prefix` 返回当前模式的推荐前缀，完整对应关系见 `parameters.mode.reference_prefixes`。已有位号和项目编号规则优先。位号、通道序号和站号各自独立。

## 图面文字和示例

标题使用实例位号加模块名称，可用 `name` 指定图面名称。标题下方依次显示 `{channels}通道`、`note` 中的量程文字和 `station` 中的站号。只填写已核对的量程，混合采集分别写明电压和电流量程。站号以文本填写，保留前导零。以下量程为演示值。

```json
[
  {"id":"v","reference":"VM1","template":"中盛电压采集模块@2","sheet":"P01","parameters":{"mode":"voltage","channels":2},"note":"电压 0–10 V","station":"01"},
  {"id":"i","reference":"IM1","name":"中盛电流采集模块","template":"中盛电压采集模块@2","sheet":"P01","parameters":{"mode":"current","channels":2},"note":"电流 4–20 mA","station":"02"},
  {"id":"vi","reference":"VIM1","name":"中盛电压电流采集模块","template":"中盛电压采集模块@2","sheet":"P01","parameters":{"mode":"voltage_current","channels":2},"note":"电压 0–10 V / 电流 4–20 mA","station":"03"},
  {"id":"r","reference":"RM1","name":"中盛电阻采集模块","template":"中盛电压采集模块@2","sheet":"P01","parameters":{"mode":"resistance","wiring":"common","first_channel":0,"channels":3},"note":"电阻 0–1 kΩ","station":"04"}
]
```

电阻实例的标题显示 `RM1 中盛电阻采集模块`，小字显示 `3通道 · 电阻 0–1 kΩ · 站号 04`，右侧端子依次为 `COM`、`R0`、`R1`、`R2`。用相同参数查询有效端子。

```sh
python wiring.py part 中盛电压采集模块@2 --parameters '{"mode":"resistance","wiring":"common","first_channel":0,"channels":3}'
```

[新版 SVG 端子对照](../../../projects/zhongsheng-voltage/wiring-acquisition-modes.svg) · [预览工程](../../../projects/zhongsheng-voltage/project-acquisition-modes.json) · [端子定义](part.json) · [通道布局](channel-layout.json)
