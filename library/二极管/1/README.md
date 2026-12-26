# 二极管@1

提供普通二极管和发光二极管的符号视图。符号横线表示阴极侧。

## 参数与端子

`kind` 默认是 `"standard"`。设为 `"led"` 时，图符增加外向的发光箭头。两种配置都用 `A`（阳极）和 `K`（阴极）。旧模板名 `发光二极管@1` 对应 `"led"`。

## 图面文字

显示名称随配置使用「二极管」或「发光二极管」。用 `note` 填实际型号、颜色或规格。

## 工程示例

普通二极管和 LED 共用 `D` 编号序列，例如 `D1`、`D2`。

下例的图面标注为 `D2 发光二极管 绿色指示灯`。网表可引用 `led.A` 和 `led.K`。

```json
{"id":"led","reference":"D2","template":"二极管@1","sheet":"P01","parameters":{"kind":"led"},"note":"绿色指示灯"}
```

```sh
python wiring.py part 二极管@1 --parameters '{"kind":"led"}'
```

[端子定义](part.json) · [类型配置](channel-layout.json) · [普通二极管符号](symbol.svg) · [发光二极管符号](symbol-led.svg)
