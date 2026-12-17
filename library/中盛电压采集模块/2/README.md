# 中盛电压采集模块@2

以[第 1 版](../1/README.md)的通道布局和固定接口为基础，提供按采集模式选择的端子组。实际器件的采集能力、端子和量程以实物资料为准。

## 参数与端子

`channels` 支持 1–8，默认 8。每个启用的通道对应一组采集端子，`n` 为通道号，从 1 开始。端子按表中顺序从上到下排列。每个实例仅使用一种采集模式。

| `parameters.mode` | 每个通道的有效端子 |
|---|---|
| `legacy`（默认，沿用第 1 版端子） | `An+`、`An-` |
| `voltage`（电压采集） | `Vn+`、`Vn-` |
| `current`（电流采集） | `In+`、`In-` |
| `voltage_current`（混合采集） | `Vn+`、`Vn-`、`In+`、`In-` |

各模式都保留 `DC+`、`DC-` 供电端子、`A/H`、`B/L` 通信端子和 `PE` 接地端子。工程通过实例 ID 和有效端子 ID 引用端点，例如 `meter.V1+`、`meter.I1-`。切换模式时，根据已确认的实物标识调整受影响的采集端点。

## 实例位号规范

新工程可用 `VM1`、`IM1` 和 `VIM1` 分别表示电压、电流和混合采集实例。序号从 1 开始，在工程内取唯一编号。已有位号和项目编号规则优先。通道和站号各自独立。

## 图面文字和示例

标题使用实例位号加模块名称。标题下方依次显示 `{channels}通道`、`note` 中的量程文字和 `station` 中的站号。只填写已核对的量程，混合采集分别写明电压和电流量程。站号以文本填写，保留前导零。下面三个实例中的量程为演示值。

```json
[
  {"id":"v","reference":"VM1","template":"中盛电压采集模块@2","sheet":"P01","parameters":{"mode":"voltage","channels":2},"note":"电压 0–10 V","station":"01"},
  {"id":"i","reference":"IM1","template":"中盛电压采集模块@2","sheet":"P01","parameters":{"mode":"current","channels":2},"note":"电流 4–20 mA","station":"02"},
  {"id":"vi","reference":"VIM1","template":"中盛电压采集模块@2","sheet":"P01","parameters":{"mode":"voltage_current","channels":2},"note":"电压 0–10 V / 电流 4–20 mA","station":"03"}
]
```

第三个实例的小字显示 `2通道 · 电压 0–10 V / 电流 4–20 mA · 站号 03`。用相同参数查询有效端子。

```sh
python wiring.py part 中盛电压采集模块@2 --parameters '{"mode":"voltage_current","channels":2}'
```

[端子定义](part.json) · [通道布局](channel-layout.json)
