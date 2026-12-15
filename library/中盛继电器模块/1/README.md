# 中盛继电器模块@1

本版本提供符号视图，用于绘制该型号的数字输入、继电器输出和通信接线。`Xn` 是数字输入，`COM` 是数字输入公共端。每组输出有 `COMn`、`NOn` 和 `NCn`。固定接口包括 `A/H`、`B/L`、`DC+` 和 `DC-`。

## 使用方法

`inputs` 和 `outputs` 均支持 1–16，默认各 16。减少通道数会移除超出配置的编号端子。最小输入配置仍包含 `X1` 和输入公共端 `COM`。实物为纯输出板时，使用对应的纯输出模板。`station` 用文本填写以保留前导零。新工程使用 `DC+` 和 `DC-`，旧工程的 `V+` 和 `V-` 仍可解析。旧模板 ID `中盛16入16出继电器模块` 和 `zhongsheng-relay-16in16out` 也可解析。

```json
{"id":"relay","reference":"K1","template":"中盛继电器模块@1","sheet":"P01","station":"01","parameters":{"inputs":8,"outputs":8}}
```

查询配置后可用的端子。

```sh
python wiring.py part 中盛继电器模块@1 --parameters '{"inputs":8,"outputs":8}'
```

## 图面文字

- 标题由实例位号和模板名称「中盛继电器模块」组成。上例显示 `K1 中盛继电器模块`。
- 小字按 `{inputs} 入 / {outputs} 出` 生成。有站号时追加 ` · 站号 {station}`。上例显示 `8 入 / 8 出 · 站号 01`。
- 图符内的端子字样采用当前配置的端子定义。

[端子定义](part.json) · [默认符号](symbol.svg) · [通道配置](channel-layout.json)
