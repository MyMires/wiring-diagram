# 电容@1

提供无极性和有极性电容的符号视图。

## 参数与端子

`polarized` 默认是 `false`，图符为无极性电容，网表端子为 `1` 和 `2`。设为 `true` 时，图符标出极性，网表端子为 `+`（正端）和 `-`（负端）。旧模板名 `极性电容@1` 对应 `true`。

## 图面文字

显示名称为「电容」或「极性电容」。无极性配置默认显示小字「无极性」。可用 `note` 标注实际电容量和额定电压。

## 工程示例

有极性和无极性电容共用 `C` 编号序列，例如 `C1`、`C2`。

下例的图面标注为 `C2 极性电容 100 μF / 25 V`。网表可引用 `capacitor.+` 和 `capacitor.-`。

```json
{"id":"capacitor","reference":"C2","template":"电容@1","sheet":"P01","parameters":{"polarized":true},"note":"100 μF / 25 V"}
```

```sh
python wiring.py part 电容@1 --parameters '{"polarized":true}'
```

[端子定义](part.json) · [极性配置](channel-layout.json) · [无极性符号](symbol.svg) · [有极性符号](symbol-polarized.svg)
