# 串口转接器-RS485转RS232@1

用于绘制此转接器的 RS485 A、B 接线，RS232 侧以 `DB9` 表示整口。

## 使用方法

默认使用符号视图。设置 `view: "photo"` 会使用模板随附的实物照片。两种视图均可引用 `converter.A`、`converter.B` 和 `converter.DB9`。

新实例用 `T` 加序号，例如 `T1`。已有灯板工程沿用原位号 `X1`。

```json
{"id":"converter","reference":"T1","template":"串口转接器-RS485转RS232@1","sheet":"P01","view":"photo"}
```

## 图面文字与接点

示例标题显示「T1 串口转接器」，小字显示「RS485 / RS232」。实物图在已接线的 A、B 和 DB9 接点显示端子标记。固定比例小于 0.55 时会有可读性警告。标记圈可自动缩小，接点过近时需增大 `module_scale` 或恢复自动缩放。

[端子定义](part.json) · [符号](symbol.svg) · [照片锚点](photo.json)
