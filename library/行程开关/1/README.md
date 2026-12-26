# 行程开关@1

用于绘制一只或多只同型行程开关。每只有独立的 1、2、3 端子，其中 2 为公共端。触点状态和实际串并接关系按参考图录入。

## 使用方法

单只行程开关或成组绘制的同型号开关用 `LS` 加序号，例如 `LS1`。已有工程可沿用原位号 `S2-S3`。

`count` 支持 1–9，默认 1。`start` 支持 1–999，默认 1。下例生成 S2 和 S3，网络可分别引用 `switches.S2-2` 和 `switches.S3-2`。

```json
{"id":"switches","reference":"LS1","template":"行程开关@1","sheet":"P01","parameters":{"count":2,"start":2}}
```

## 图面文字

上例标题显示 `LS1 行程开关`，小字显示 `2只`，符号内显示 `S2` 和 `S3`。

```sh
python wiring.py part 行程开关@1 --parameters '{"count":2,"start":2}'
```

[端子定义](part.json) · [单只开关符号](symbol.svg) · [重复配置](channel-layout.json)
