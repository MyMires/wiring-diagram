# USB HUB（USB-HUB@1）

通用 USB 集线器符号，按整口表示一个上行 USB 和多个下行 USB，不指定具体型号、接口形状、USB 版本、引脚或供电电压。实际设备的接口类型、供电规格和接线须以设备资料为准。

## 参数与接口

- `ports`：下行 USB 接口数量，支持 1～16，默认 4。端子为 `USB1` 至所配置的编号。
- `power`：`无源`（默认）或 `有源`。有源时显示外接电源整口 `PWR`；无源时不显示。此处“无源”表示不另接电源，并非断言内部无电子器件。
- `UP`：连接上位机的上行 USB 整口。`PWR` 为外接电源整口，不表示正负极或电压。

## 实例位号规范

新工程的 USB 集线器用 `HUB` 加序号，例如 `HUB1`。`part` 返回推荐前缀 `HUB`，已有工程沿用其项目位号规则。

标题由位号和名称组成，小字由下行口数量及供电方式生成，填写 `note` 时追加在小字后。例如下面显示 `HUB1 USB HUB` 和 `4 口 · 有源`。

```json
{"id":"hub","reference":"HUB1","template":"USB-HUB@1","sheet":"P01","parameters":{"ports":4,"power":"有源"}}
```

查询同一配置：

```sh
wiring part USB-HUB@1 --parameters '{"ports":4,"power":"有源"}'
```

[端子定义](part.json) · [布局配置](channel-layout.json) · [示例工程](../../../projects/USB集线器示例/project.json) · [示例接线图](../../../projects/USB集线器示例/wiring.svg)
