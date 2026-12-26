# 串口转换器@1

用于绘制两种不同接口之间的单口串行转换。模板提供符号视图。两侧均可从 USB、RS232、RS422、RS485 和 TTL 中选择。

## 参数与端子

在工程实例的 `parameters` 中填写 `left` 和 `right`，分别控制图符左侧和右侧。两个值必须不同，默认左侧 USB、右侧 RS485。仅所选接口的端子可用于网表。两侧的位置表示符号布局，信号方向由各端子的定义决定。

| 接口 | 图符标签 | 工程端子 ID |
|---|---|---|
| USB | `USB` | `L-USB` 或 `R-USB`，按整口接线 |
| RS232 | `TXD`、`RXD`、`GND` | `L-RS232-TXD` 等 |
| RS422 | `TX+`、`TX-`、`RX+`、`RX-` | `L-RS422-TX+` 等 |
| RS485 | `A`、`B` | `L-RS485-A`、`L-RS485-B` 等 |
| TTL | `TXD`、`RXD`、`GND` | `L-TTL-TXD` 等 |

右侧端子使用 `R-` 前缀。RS485 接口按两线制表示。RS232、RS422、RS485 和 TTL 的端子是信号名，具体插头、针脚编号、A/B 标记对应关系、TTL 电平以及供电脚以实物和厂家资料为准。TTL 的供电脚需要按实际器件另行定义。需要画实物照片或具体连接器针号时，使用对应实物的模板。

## 图面文字

标题使用实例位号和模板名称「串口转换器」。小字由两侧接口按 `左侧接口 转 右侧接口` 生成。图符端子显示信号名，USB 显示整口名称。

## 工程示例

示例按 IEC 81346-2 的有线信号转换类别使用 `TFC` 位号。`part` 返回推荐前缀 `TFC`。已有工程采用其设备位号规则。

```json
{"id":"converter","reference":"TFC1","template":"串口转换器@1","sheet":"P01","parameters":{"left":"USB","right":"TTL"}}
```

上例标题显示 `TFC1 串口转换器`，小字显示 `USB 转 TTL`。用同一组参数查询端子。

```sh
python wiring.py part 串口转换器@1 --parameters '{"left":"USB","right":"TTL"}'
```

[完整示例工程](../../../projects/serial-converter/project.json) · [SVG 预览](../../../projects/serial-converter/wiring.svg) · [端子定义](part.json) · [图面配置](channel-layout.json)
