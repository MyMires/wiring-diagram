# USB HUB（USB-HUB@1）

通用 USB 集线器符号，按整口表示一个上行 USB 和多个下行 USB，不指定具体型号、接口形状、USB 版本、引脚或供电电压。实际设备的接口类型、供电规格和接线须以设备资料为准。

## 参数与接口

- `ports`：下行 USB 接口数量，支持 1～16，默认 4。端子为 `USB1` 至所配置的编号。
- `power`：`无源`（默认）或 `有源`。有源时显示外接电源整口 `PWR`；无源时不显示。此处“无源”表示不另接电源，并非断言内部无电子器件。
- `UP`：连接上位机的上行 USB 整口。`PWR` 为外接电源整口，不表示正负极或电压。

实例位号优先遵循项目规则；没有既有规则时，可参考 [IEC 81346-2:2019](https://www.iteh.us/catalog/standards/iec/40b9789e-7182-4e6f-8919-05dbe70f117b/iec-81346-2-2019) 中处理输入信号并产生输出的信息处理类 `K`，采用 `K1`、`K2` 等，并与同类器件共用编号序列。USB HUB 没有在此假定唯一强制代号。标题由位号和名称组成，小字由下行口数量及供电方式生成；填写 `note` 时追加在小字后。例如下面显示 `K1 USB HUB` 和 `4 口 · 有源`。

```json
{"id":"hub","reference":"K1","template":"USB-HUB@1","sheet":"P01","parameters":{"ports":4,"power":"有源"}}
```

查询同一配置：

```sh
wiring part USB-HUB@1 --parameters '{"ports":4,"power":"有源"}'
```

[端子定义](part.json) · [布局配置](channel-layout.json) · [示例工程](../../../projects/USB集线器示例/project.json) · [示例接线图](../../../projects/USB集线器示例/wiring.svg)
