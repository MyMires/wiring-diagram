# 中盛电压采集模块@1

本版本提供符号视图，用于绘制该型号的电压采集接线。每通道使用 `An+` 和 `An-`，固定接口为 `DC+`、`DC-`、`A/H`、`B/L` 和 `PE`。

## 使用方法

`channels` 支持 1–8，默认 8。图面和端子列表只显示已启用的通道。`station` 用文本填写以保留前导零。下例可引用 `meter.A4+` 等前四通道的端点。

```json
{"id":"meter","reference":"VM1","template":"中盛电压采集模块@1","sheet":"P01","station":"02","parameters":{"channels":4}}
```

用示例参数查询有效端子。

```sh
python wiring.py part 中盛电压采集模块@1 --parameters '{"channels":4}'
```

旧工程中的模板 ID `中盛8通道电压采集模块` 和 `zhongsheng-voltage-8ch` 仍可解析。

在 v2 工程中，`layout` 可设置符号的最小宽高和指定管脚的最小间距。使用 `lead_groups` 时，绘图器会按所需净空拉开管脚，使外部引线直出。[布局规则](../../../skills/test-wiring/references/projects.md#调整符号尺寸和管脚间距) · [跨接组排版](../../../skills/test-wiring/references/projects.md#自动排版跨接组) · [第 1、2 通道反馈滤波示例](../../../projects/zhongsheng-voltage/project-feedback-filter.json) · [示例 SVG](../../../projects/zhongsheng-voltage/wiring-feedback-filter.svg)

## 实例位号规范

此模板用于专用电压采集，`reference` 推荐用 `VM` 加序号，从 `VM1` 开始在工程内分配。已有工程使用 `M1` 等位号时沿用原编号，其他项目编号规则同样适用。一块模块使用一个位号，采集通道通过端子编号区分，通信站号填 `station`。

## 图面文字

- 标题由实例位号和模板名称「中盛电压采集模块」组成。上例显示 `VM1 中盛电压采集模块`。
- 小字按 `{channels}通道` 生成。有站号时追加 ` · 站号 {station}`。上例显示 `4通道 · 站号 02`。
- 图符内的端子字样采用当前配置的端子定义。

[端子定义](part.json) · [默认符号](symbol.svg) · [通道配置](channel-layout.json)

电压、电流、电阻和混合采集的端子配置，以及公共端接法与起始通道序号，见[第 2 版](../2/README.md) · [新版 SVG 端子对照](../../../projects/zhongsheng-voltage/wiring-acquisition-modes.svg)。
