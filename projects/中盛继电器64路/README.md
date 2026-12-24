# 中盛继电器配置示例

- `project-8.json` 配置 8 路输出、无输入，`has_nc: false` 表示只显示 COM 和 NO。`wiring-8.svg` 是实际生成的接线图。
- `project-64.json` 展示 64 路的端子和网络配置。该工程通过 `segments` 将同一个 K1 按每页 16 路拆分到四页；`wiring-64-p01.svg` 至 `wiring-64-p04.svg` 是实际生成的图纸。

- `project-64-two.json` 将 64 路拆为两页，每页 32 路；`wiring-64-two-p01.svg` 和 `wiring-64-two-p02.svg` 是实际图纸，采用常开触点配置。

可通过原生程序查询 64 路端子：

```sh
wiring part 中盛继电器模块@1 --parameters '{"inputs":0,"outputs":64,"has_nc":false}'
```

如需包含常闭端子，将 `has_nc` 改为 `true`。实际接线时需核对设备的端子编号和接口。
