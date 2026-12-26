# 电阻@1

提供普通电阻和功率电阻的符号视图，用于独立放置或串画在引线上。

## 参数与端子

`kind` 默认是 `"standard"`。设为 `"power"` 时使用功率电阻的较宽符号。两种配置都用逻辑端子 `1` 和 `2`。旧模板名 `功率电阻@1` 对应 `"power"`。

## 图面文字

显示名称随配置使用「电阻」或「功率电阻」。用 `note` 填实际阻值和额定功率，例如 `20 Ω / 100 W`。

## 工程示例

普通电阻和功率电阻共用 `R` 编号序列，例如 `R1`、`R2`。

下例的图面标注为 `R6 功率电阻 20 Ω / 100 W`。网表可引用 `load.1` 和 `load.2`。

```json
{"id":"load","reference":"R6","template":"电阻@1","sheet":"P01","parameters":{"kind":"power"},"note":"20 Ω / 100 W"}
```

```sh
python wiring.py part 电阻@1 --parameters '{"kind":"power"}'
```

[端子定义](part.json) · [类型配置](channel-layout.json) · [普通电阻符号](symbol.svg) · [功率电阻符号](symbol-power.svg)
