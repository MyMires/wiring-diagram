# 按钮@1

提供按钮触点的符号视图，图符显示按钮松开时的状态。

## 参数与端子

`contact` 默认是 `"NO"`。常开按钮使用 `COM`（公共端）和 `NO`（常开端）。设为 `"NC"` 时显示常闭符号，使用 `COM` 和 `NC`（常闭端）。旧模板名 `常开按钮@1`、`常闭按钮@1` 分别对应这两种配置。

## 图面文字

显示名称随触点配置使用「常开按钮」或「常闭按钮」。实例 `note` 可注明按钮用途或型号，默认省略说明小字。

## 工程示例

常开和常闭按钮共用 `S` 编号序列，例如 `S1`、`S2`。

下例显示 `S3 常闭按钮`，并在图上标出「停止按钮」。网表可引用 `button.COM` 和 `button.NC`。

```json
{"id":"button","reference":"S3","template":"按钮@1","sheet":"P01","parameters":{"contact":"NC"},"note":"停止按钮"}
```

```sh
python wiring.py part 按钮@1 --parameters '{"contact":"NC"}'
```

[端子定义](part.json) · [触点配置](channel-layout.json) · [常开符号](symbol.svg) · [常闭符号](symbol-nc.svg)
