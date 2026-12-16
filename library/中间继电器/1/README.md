# 中间继电器@1

提供符号视图，用一组线圈联动多组常开触点或转换触点。图符显示线圈未吸合时的触点位置。根据实物配置触点组数和常闭触点，实物针脚编号和线圈规格以所用型号的资料为准。

## 参数与端子

`channels` 为触点组数，支持 1–9，默认 2。`has_nc` 为布尔值，默认 `true`。所有触点组使用同一种配置。

| 配置 | 每组有效端子 |
|---|---|
| `has_nc: true` | 公共端 `COMn`、常开端 `NOn`、常闭端 `NCn` |
| `has_nc: false` | 常开触点的两端 `NOn-A` 和 `NOn-B` |

`n` 从 1 开始。两种配置都保留线圈端子 `COIL-A`、`COIL-B`。旧工程引用 `中间继电器-双常开@1` 时，默认使用两组常开触点，沿用原来的端子 ID。

## 图面文字

标题使用实例位号和模板名称「中间继电器」。有常闭触点时，小字按 `{channels}组转换触点` 生成。仅常开时，小字按 `{channels}NO` 生成。图符内标出当前配置的端子 ID 和「线圈」。

## 工程示例

两组常开触点的实例如下。图上标题为 `K12 中间继电器`，小字为 `2NO`。第一组接线引用 `relay.NO1-A` 和 `relay.NO1-B`。

```json
{"id":"relay","reference":"K12","template":"中间继电器@1","sheet":"P01","parameters":{"channels":2,"has_nc":false}}
```

用同一组参数查询有效端子。

```sh
python wiring.py part 中间继电器@1 --parameters '{"channels":2,"has_nc":false}'
```

[默认端子定义](part.json) · [触点配置](channel-layout.json) · [转换触点符号](symbol.svg) · [常开触点符号](symbol-no.svg)
