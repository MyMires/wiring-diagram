from __future__ import annotations

import argparse
from copy import deepcopy
from dataclasses import dataclass, replace
from functools import cache
import itertools
import json
import math
from pathlib import Path
import re
import shutil
import sys
import tempfile
import xml.etree.ElementTree as ET

import pymupdf as pdf

from wiring_version import __version__


LIBRARY = Path(__file__).resolve().parent / "library"
LABEL_FONT_PATH = LIBRARY.parent / "native" / "assets" / "NotoSansCJKsc-Regular.otf"
EXTRA_FONT_PATH = LABEL_FONT_PATH.with_name("NotoSans-Regular.ttf")
LABEL_LINE_HEIGHT = 1.448
# Keep projects saved with the original template IDs loadable.
LEGACY_TEMPLATE_IDS = {
    "air-valve-control": "气阀控制",
    "limit-switch": "行程开关",
    "switching-power-supply": "开关电源",
    "zhongsheng-relay-16in16out": "中盛继电器模块",
    "zhongsheng-voltage-8ch": "中盛电压采集模块",
    "中盛8通道电压采集模块": "中盛电压采集模块",
    "中盛16入16出继电器模块": "中盛继电器模块",
    "中间继电器-双常开": "中间继电器",
    "常开按钮": "按钮",
    "常闭按钮": "按钮",
    "功率电阻": "电阻",
    "极性电容": "电容",
    "发光二极管": "二极管",
}
TOKEN = re.compile(r"[a-zA-Z0-9_-]+\Z")
TEMPLATE_TOKEN = re.compile(r"[\w-]+\Z")
PORT_TOKEN = re.compile(r"[a-zA-Z0-9_+/-]+\Z")
COLOR_TOKEN = re.compile(r"#[0-9a-fA-F]{6}\Z")
DEFAULT_WIRING_COLOR = "#1c5c94"
INK = (0.09, 0.16, 0.23)
MUTED = (0.31, 0.39, 0.47)
RULE = (0.75, 0.80, 0.84)
PAGE_ACCENT = (0.11, 0.36, 0.58)
PAPER = (0.97, 0.98, 0.99)
WHITE = (1, 1, 1)
SYMBOL_TEXT_COLORS = {
    "reference": "#172b3c",
    "description": "#465968",
    "emergency": "#a1273b",
}
SIDES = ("left", "right", "top", "bottom")
FIELDS = ("name", "reference", "note")
INSTANCE_FIELDS = {
    *FIELDS, "id", "sheet", "template", "view", "parameters", "layout", "rotation",
    "note_rotation", "reference_rotation", "name_rotation", "text_rotation", "station", "inline_at", "module_style",
    "component_scale", "module_scale", "segments",
}
PAGE_SIZE = (842, 595)
MODULE_GAP = 12
COMPONENT_SCALE = .4
WIRE_WIDTH = 1.05
TERMINAL_JOIN_OVERLAP = .25
COMPONENT_FONT = 9
COMPONENT_BASELINE = 7
SVG_NAMESPACE = "http://www.w3.org/2000/svg"
XLINK_NAMESPACE = "http://www.w3.org/1999/xlink"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def indexed(rows, key, subject, valid=TOKEN.fullmatch):
    result = {}
    for row in rows:
        ident = row[key]
        require(isinstance(ident, str) and valid(ident), f"{subject} {ident!r} 标识无效")
        require(ident not in result, f"{subject} {ident} 重复")
        result[ident] = row
    return result


def local_file(folder, name):
    root = folder.resolve()
    path = (root / name).resolve()
    require(path.is_relative_to(root) and path.is_file(), f"资源应是工程内的文件 {name}")
    return path


@dataclass
class Template:
    public: dict
    asset: Path | bytes
    size: tuple[float, float]
    anchors: dict[str, tuple[float, float, str]]
    view: str
    adjustable_pins: bool = False
    rotation: int = 0

    @property
    def minimum_scale(self):
        return .55 if self.view == "photo" else self.public["min_scale"]

    def component_anchors(self):
        if self.view != "symbol" or len(self.anchors) != 2:
            return None
        left, right = sorted(self.anchors, key=lambda pin: self.anchors[pin][0])
        lx, ly, ls = self.anchors[left]
        rx, ry, rs = self.anchors[right]
        if ls == "left" and rs == "right" and lx < rx and ly == ry:
            return left, right

    def has_component_terminals(self):
        if self.component_anchors() is not None:
            return True
        if self.view == "symbol" and self.rotation in (90, 270) and len(self.anchors) == 2:
            (ax, ay, a), (bx, by, b) = self.anchors.values()
            return ax == bx and ay != by and {a, b} == {"top", "bottom"}
        return False


def transform_symbol(asset, size, transform):
    root = ET.fromstring(asset)
    w, h = size
    root.set("viewBox", f"0 0 {w} {h}")
    root.set("width", str(w))
    root.set("height", str(h))
    contents = list(root)
    root[:] = []
    ET.SubElement(root, f"{{{SVG_NAMESPACE}}}g", {"transform": transform}).extend(contents)
    return ET.tostring(root, encoding="utf-8")


def rotate_template(template, rotation):
    if rotation == 0:
        return template
    w, h = template.size
    a, b, c, d, e, f = {
        90: (0, 1, -1, 0, h, 0),
        180: (-1, 0, 0, -1, w, h),
        270: (0, -1, 1, 0, 0, w),
    }[rotation]
    sides = ("top", "right", "bottom", "left")
    anchors = {pin: (a * x + c * y + e, b * x + d * y + f, sides[(sides.index(side) + rotation // 90) % 4])
               for pin, (x, y, side) in template.anchors.items()}
    size = (h, w) if rotation % 180 else (w, h)
    asset = template.asset
    if template.view == "symbol":
        asset = transform_symbol(asset, size, f"matrix({a} {b} {c} {d} {e} {f})")
    return replace(template, asset=asset, size=size, anchors=anchors, rotation=rotation)


def styled_template(template, style):
    body_style = module_body_style(style)
    if not body_style or template.view == "photo":
        return template
    root = ET.fromstring(template.asset)
    ns = f"{{{SVG_NAMESPACE}}}"
    body = root.find(ns + "rect") if template.public.get("module_body") or template.adjustable_pins else None
    if body is None:
        w, h = template.size
        body = ET.Element(ns + "rect", {"x": "0", "y": "0", "width": str(w), "height": str(h),
                                       "fill": "none", "stroke": "#6a879b"})
        root.insert(0, body)
    x, y, w, h = (float(body.get(field, "0")) for field in ("x", "y", "width", "height"))
    limit = min(w, h) / 2
    shape = body_style.get("shape", "template")
    if shape == "rect":
        body.set("rx", "0")
        body.attrib.pop("ry", None)
    elif shape == "rounded_rect" or "radius" in body_style:
        for line in root.iter(ns + "line"):
            for suffix in ("1", "2"):
                px, py = float(line.get("x" + suffix)), float(line.get("y" + suffix))
                if x <= px <= x + w and min(abs(py - y), abs(py - y - h)) < .001:
                    limit = min(limit, px - x, x + w - px)
                if y <= py <= y + h and min(abs(px - x), abs(px - x - w)) < .001:
                    limit = min(limit, py - y, y + h - py)
        body.set("rx", str(min(body_style.get("radius", 5), limit)))
        body.attrib.pop("ry", None)
    for field in ("fill", "stroke"):
        if field in body_style:
            body.set(field, body_style[field])
    if "stroke_width" in body_style:
        stroke_width = min(body_style["stroke_width"], min(w, h) / 2)
        body.set("stroke-width", str(stroke_width))
        if body.get("stroke") != "none":
            inset = stroke_width / 2
            for field, value in zip(("x", "y", "width", "height"), (x + inset, y + inset, w - 2 * inset, h - 2 * inset)):
                body.set(field, str(value))
            for field in ("rx", "ry"):
                if field in body.attrib:
                    body.set(field, str(max(0, float(body.get(field)) - inset)))
    return replace(template, asset=ET.tostring(root, encoding="utf-8"))


def module_body_style(style):
    return {field: value for field, value in style.items()
            if field != "title" and (field != "shape" or value != "template")}


def layout_model(layout, parameters):
    if "model_parts" in layout:
        segments = [pattern.format(**parameters) for name, pattern in layout["model_parts"].items()
                    if parameters[name] > 0]
        require(segments, "至少配置一个输入或输出通道")
        return " / ".join(segments)
    return layout["model"].format(**parameters)


def matches_parameters(when, parameters):
    require(isinstance(when, dict) and when.keys() <= parameters.keys(),
            "配置条件应为由已定义参数名组成的对象")
    return all(type(parameters[name]) is type(value) and parameters[name] == value
               for name, value in when.items())


def channel_symbol(layout, counts, ports, sizing=None, clearances=()):
    sizing = sizing or {}
    w = max(layout["width"], sizing.get("width", 0))
    pitch, first_y = layout["pitch"], layout["first_y"]
    gap = 7
    pins, dividers = [], []
    for side, sections in layout["sections"].items():
        y = first_y
        for section in sections:
            if not matches_parameters(section.get("when", {}), counts):
                continue
            if "when_nonzero" in section and not counts[section["when_nonzero"]]:
                continue
            number_from = section.get("number_from")
            groups = [section["pins"]]
            if "parameter" in section:
                count = counts[section["parameter"]]
                start = counts.get("channel_start", 1)
                end = min(count, counts.get("channel_end", count))
                half = start + (end - start + 2) // 2 - 1
                if number_from is not None:
                    first = counts[number_from]
                    numbers = range(first, first + count)
                elif section.get("half") == "upper":
                    numbers = range(half + 1, end + 1)
                elif section.get("half") == "lower":
                    numbers = range(half, start - 1, -1)
                else:
                    numbers = [n for n in section["numbers"] if n <= count]
                if "channel_start" in counts:
                    numbers = [n for n in numbers if counts["channel_start"] <= n <= counts["channel_end"]]
                groups = [[pin.format(n=n) for pin in section["pins"]
                           if matches_parameters(section.get("pin_conditions", {}).get(pin, {}), counts)]
                          for n in numbers]
            if not groups:
                continue
            if y != first_y:
                dividers.append((side, y - (pitch - gap) / 2, True))
                y += gap
            for index, group in enumerate(groups):
                if index and section.get("separate_channels"):
                    dividers.append((side, y - pitch / 2, False))
                for pin in group:
                    if number_from is not None:
                        require(PORT_TOKEN.fullmatch(pin), f"无效的参数化端子 {pin}")
                        ports.setdefault(pin, {"id": pin, "name": pin})
                    pins.append((side, pin, y))
                    y += pitch
            for pin in section.get("trailing", []):
                pins.append((side, pin, y))
                y += pitch

    if sizing.get("pin_spacing") or clearances:
        manual = sizing.get("pin_spacing", {})
        gaps = {after: (before, gap) for before, after, gap in clearances}
        coords = {}
        movements = {}
        adjusted = []
        for side, pin, y in pins:
            rows = movements.setdefault(side, [])
            position = y
            if rows:
                old, new = rows[-1]
                position = max(y + new - old, new + manual.get(pin, 0))
            else:
                require(pin not in manual, f"{pin} 前没有同侧管脚可调整间距")
            if pin in gaps:
                before, gap = gaps[pin]
                require(before in coords, f"重排端子 {before}、{pin} 的顺序不一致")
                position = max(position, coords[before] + gap)
            coords[pin] = position
            rows.append((y, position))
            adjusted.append((side, pin, position))
        require(manual.keys() <= coords.keys(), "layout.pin_spacing 引用了不存在的管脚")
        pins = adjusted

        def divider_y(side, y):
            for (a, first), (b, last) in zip(movements[side], movements[side][1:]):
                if a <= y <= b:
                    return first + (last - first) * (y - a) / (b - a)
            return y

        dividers = [(side, divider_y(side, y), section) for side, y, section in dividers]
    h = max(max(y for _, _, y in pins) + 6, sizing.get("height", 0))
    root = ET.Element("svg", xmlns=SVG_NAMESPACE, viewBox=f"0 0 {w:g} {h:g}")
    ET.SubElement(root, "rect", x="17", y="1", width=f"{w-34:g}", height=f"{h-2:g}",
                  rx="5", fill="#f2f7fa", stroke="#6a879b")

    def line(x1, y1, x2, y2, stroke, weight):
        ET.SubElement(root, "line", x1=f"{x1:g}", y1=f"{y1:g}", x2=f"{x2:g}", y2=f"{y2:g}",
                      stroke=stroke, **{"stroke-width": weight})

    middle = w / 2
    line(middle, 5, middle, h - 5, "#c7d7e1", ".6")
    for side, y, section in dividers:
        start, end = (18, middle) if side == "left" else (middle, w - 18)
        line(start, y, end, y, "#a9bdca" if section else "#d4e1e9", ".85" if section else ".55")
    for side, pin, y in pins:
        x, edge, tx, align = (2, 17, 24, "start") if side == "left" else (w-2, w-17, w-24, "end")
        line(x, y, edge, y, "#6a879b", ".8")
        ET.SubElement(root, "circle", cx=f"{x:g}", cy=f"{y:g}", r="1.65", fill="#fff", stroke="#285b7d",
                      **{"stroke-width": ".7", "data-port": pin, "data-side": side})
        label = ET.SubElement(root, "text", x=f"{tx:g}", y=f"{y+2.65:g}",
                             **{"text-anchor": align, "font-family": "DejaVu Sans, sans-serif", "font-size": "8.8"})
        label.text = pin
    return ET.tostring(root, encoding="utf-8")


def shift_symbol_y(element, offset):
    for node in element.iter():
        for coord in ("y", "y1", "y2", "cy"):
            if coord in node.attrib:
                node.set(coord, f"{float(node.get(coord)) + offset:g}")


def repeat_switch_symbol(symbol, ports, count, start):
    prototype = ET.parse(symbol).getroot()
    _, _, width, height = map(float, prototype.attrib["viewBox"].split())
    root = ET.Element(prototype.tag, viewBox=f"0 0 {width:g} {height * count:g}")
    expanded = {}
    for index in range(count):
        label = f"S{start + index}"
        offset = index * height
        for original in prototype:
            element = deepcopy(original)
            shift_symbol_y(element, offset)
            root.append(element)
            for node in element.iter():
                if (terminal := node.get("data-port")) is not None:
                    _, contact = terminal.split("-", 1)
                    pin = f"{label}-{contact}"
                    node.set("data-port", pin)
                    expanded[pin] = {**ports[terminal], "id": pin}
                if node.get("data-switch-label") is not None:
                    node.text = label
    ET.register_namespace("", SVG_NAMESPACE)
    return ET.tostring(root, encoding="utf-8"), expanded


def repeat_relay_symbol(symbol, ports, channels, pitch):
    root = ET.parse(symbol).getroot()
    _, _, width, height = map(float, root.attrib["viewBox"].split())
    rows = [node for node in root if node.get("data-relay-channel") is not None]
    coil = next((node for node in root if node.get("data-relay-coil") is not None), None)
    linkage = next((node for node in root if node.get("data-relay-linkage") is not None), None)
    outline = root.find(f"{{{SVG_NAMESPACE}}}rect")
    require(rows and rows[0].get("data-relay-channel") == "1" and all(node is not None for node in (coil, linkage, outline)),
            "继电器符号须包含第 1 组触点、线圈、联动线和外框")
    prototype = rows[0]
    prototype_pins = [node.get("data-port") for node in prototype.iter() if "data-port" in node.attrib]
    row_index = list(root).index(prototype)
    delta = (channels - len(rows)) * pitch
    root.set("viewBox", f"0 0 {width:g} {height + delta:g}")
    outline.set("height", f"{float(outline.attrib['height']) + delta:g}")
    link_x = linkage.attrib["data-x"]
    link_top = int(linkage.attrib["data-top"])
    link_bottom = int(linkage.attrib["data-bottom"]) + delta
    linkage.set("d", " ".join(f"M {link_x} {y} V {min(y + 3, link_bottom)}"
                              for y in range(link_top, link_bottom, 6)))
    shift_symbol_y(coil, delta)
    expanded = {pin: ports[pin] for node in coil.iter() if (pin := node.get("data-port")) is not None}
    for row in rows:
        root.remove(row)
    for channel in range(1, channels + 1):
        row = deepcopy(prototype)
        row.set("data-relay-channel", str(channel))
        shift_symbol_y(row, (channel - 1) * pitch)
        labels = {pin: pin.replace("1", str(channel), 1) for pin in prototype_pins}
        for node in row.iter():
            if (pin := node.get("data-port")) is not None:
                new_pin = labels[pin]
                node.set("data-port", new_pin)
                name = ports[pin]["name"].replace("第 1 组", f"第 {channel} 组", 1)
                expanded[new_pin] = {**ports[pin], "id": new_pin, "name": name}
            if node.text in labels:
                node.text = labels[node.text]
        root.insert(row_index + channel - 1, row)
    ET.register_namespace("", SVG_NAMESPACE)
    return ET.tostring(root, encoding="utf-8"), expanded


def label_symbol(symbol, formats, parameters):
    root = ET.parse(symbol).getroot()
    labels = {key: pattern.format(**parameters) for key, pattern in formats.items()}
    require(len(set(labels.values())) == len(labels), "模块内部的开关位号不能重复")
    for node in root.iter():
        if (key := node.get("data-parameter-label")) is not None:
            node.text = labels.pop(key)
    require(not labels, "模块图形缺少参数文字位置")
    ET.register_namespace("", SVG_NAMESPACE)
    return ET.tostring(root, encoding="utf-8")


def style_symbol(root, ports, pin_artwork, identity, internal_color, *, port_names=False):
    for node in pin_artwork:
        node.set("stroke", internal_color)
    circuit_paint = {"wire": "stroke", "junction": "fill"}
    for node in root.iter():
        if (role := node.get("data-circuit-role")) is not None:
            require(role in circuit_paint, f"{identity} 的电路图形角色无效 {role!r}")
            node.set(circuit_paint[role], internal_color)
    palette = {**SYMBOL_TEXT_COLORS, "terminal": internal_color, "interface": internal_color}
    for node in root.iter(f"{{{SVG_NAMESPACE}}}text"):
        role = node.get("data-text-role")
        port = ports.get((node.text or "").strip())
        if role is None and port is not None:
            role = "terminal"
        if port_names and port is not None:
            node.text = port["name"]
        if role is None:
            continue
        require(role in palette, f"{identity} 的文字角色无效 {role!r}")
        node.set("fill", palette[role])
    ET.register_namespace("", SVG_NAMESPACE)
    return ET.tostring(root, encoding="utf-8")


def load_template(identity, view=None, parameters=None, *, internal_color=DEFAULT_WIRING_COLOR,
                  sizing=None, clearances=()):
    model, sep, version = identity.partition("@")
    require(TEMPLATE_TOKEN.fullmatch(model) and (not sep or version.isdecimal()),
            f"模板引用应为 型号 或 型号@版本 {identity!r}")
    requested_model = model
    model_dir = LIBRARY / model
    if model in LEGACY_TEMPLATE_IDS and not model_dir.is_dir():
        model = LEGACY_TEMPLATE_IDS[model]
        model_dir = LIBRARY / model
    if not sep:
        versions = [path.parent.name for path in model_dir.glob("*/part.json")
                    if path.parent.name.isdecimal() and path.is_file()]
        require(versions, f"未找到模板 {model!r} 的任何版本")
        version = max(versions, key=lambda name: (int(name), name))
        identity = f"{model}@{version}"
    folder = model_dir / version
    public = read_json(folder / "part.json")
    require(public["id"] == model and str(public["version"]) == version, f"模板 ID 或版本与目录不一致 {identity}")
    ports = indexed(public["ports"], "id", "端子", PORT_TOKEN.fullmatch)
    specs = public.get("parameters", {})
    parameters = {} if parameters is None else parameters
    require(isinstance(parameters, dict) and parameters.keys() <= specs.keys(), f"{identity} 的模板参数无效")
    legacy_defaults = public.pop("legacy_defaults", {}).get(requested_model, {})
    counts = {key: parameters.get(key, legacy_defaults.get(key, spec["default"])) for key, spec in specs.items()}
    for key, value in counts.items():
        spec = specs[key]
        if "choices" in spec:
            choices = spec["choices"]
            require(isinstance(choices, list)
                    and all(isinstance(item, str) and item in choices for item in (spec["default"], value)),
                    f"{identity} 的 {key} 应为以下选项之一：{choices}")
            if (prefix := spec.get("reference_prefixes", {}).get(value)) is not None:
                public["reference_prefix"] = prefix
        elif spec.get("type") == "boolean":
            require(type(spec["default"]) is bool and type(value) is bool,
                    f"{identity} 的 {key} 应为布尔值 true 或 false")
        else:
            require(type(spec["default"]) is int and type(value) is int and spec["min"] <= value <= spec["max"],
                    f"{identity} 的 {key} 应为 {spec['min']}–{spec['max']} 的整数")
    if model == "中盛继电器模块":
        total = max(counts["inputs"], counts["outputs"])
        require(total > 0, "至少配置一个输入或输出通道")
        start = counts["channel_start"]
        # The static default describes the stock board. Other sizes follow the actual channel count.
        end = parameters.get("channel_end", total)
        require(start <= total and end <= total, f"显示通道范围应在 1–{total} 内")
        require(start <= end, "显示起始通道不能大于结束通道")
        counts["channel_end"] = end
        specs["channel_end"]["default"] = total
        for n in range(17, total + 1):
            for pin in (f"X{n}", f"NO{n}", f"COM{n}", f"NC{n}"):
                ports[pin] = {"id": pin, "name": pin}
    variant = any(value != specs[key]["default"] for key, value in counts.items())
    require(sizing is None or (isinstance(sizing, dict)
            and sizing.keys() <= {"width", "height", "pin_spacing"}), "layout 应为尺寸和管脚间距对象")
    sizing = sizing or {}
    spacing = sizing.get("pin_spacing", {})
    require(isinstance(spacing, dict), "layout.pin_spacing 应为管脚间距对象")
    dimensions = [sizing[key] for key in ("width", "height") if key in sizing]
    requested_layout = bool(dimensions or spacing or clearances)
    for value in dimensions + list(spacing.values()):
        require(type(value) in (int, float) and 0 < value <= 10000, "layout 尺寸和间距应为 0 到 10000 的正数")
    symbol = folder / "symbol.svg"
    photo = folder / "photo.json"
    layout_path = folder / "channel-layout.json"
    layout = read_json(layout_path) if specs and layout_path.is_file() else {}
    distinct = layout.get("distinct_parameters", [])
    require(isinstance(distinct, list) and all(isinstance(name, str) and name in counts for name in distinct),
            "互异参数应为已定义的参数名数组")
    require(len({counts[name] for name in distinct}) == len(distinct),
            f"{identity} 的参数 {distinct} 必须互不相同")
    has_sections = isinstance(layout.get("sections"), dict)
    layout_symbol = not symbol.is_file() and has_sections
    public["views"] = [name for name, available in (
        ("symbol", symbol.is_file() or layout_symbol), ("photo", photo.is_file())
    ) if available]
    require(public["views"], f"配件缺少图面模板 {identity}")
    view = public["views"][0] if view is None else view
    require(view in public["views"], f"配件 {identity} 不支持图面 {view!r}")
    adjustable = view == "symbol" and has_sections
    require(not requested_layout or adjustable, f"{identity} 当前图面不支持调整符号尺寸或管脚间距")
    if view == "photo":
        require(not variant, f"{identity} 的实物图面不支持重排通道数")
        info = read_json(photo)
        asset = local_file(folder, info["file"])
        image = pdf.Pixmap(asset)
        width, height = 360, 360 * image.height / image.width
        anchors = {}
        for port, point in info["ports"].items():
            x, y = point["at"]
            side = point["side"]
            require(side in SIDES and all(isinstance(v, (int, float)) and 0 <= v <= 1 for v in (x, y)),
                    f"实物端子锚点无效 {identity}.{port}")
            anchors[port] = (x * width, y * height, side)
        require(anchors.keys() == ports.keys(), f"实物模板端子与锚点不一致 {identity}")
        return Template(public, asset, (width, height), anchors, view)

    generated = layout_symbol or requested_layout
    required_variant_pins = set()
    if generated:
        root = ET.fromstring(channel_symbol(layout, counts, ports, sizing, clearances))
    elif variant:
        layout = layout or read_json(layout_path)
        alternate = layout.get("variant")
        if alternate is not None and matches_parameters(alternate["when"], counts):
            layout = alternate
            symbol = local_file(folder, layout["symbol"])
            for field in ("min_scale", "name"):
                if field in layout:
                    public[field] = layout[field]
            omitted = layout.get("omit_ports", [])
            require(isinstance(omitted, list), "备用图符省略端子应为数组")
            for pin in omitted:
                require(isinstance(pin, str) and pin in ports, f"备用图符省略的端子未定义或重复 {pin!r}")
                del ports[pin]
            extra_ports = indexed(layout["ports"], "id", "端子", PORT_TOKEN.fullmatch)
            require(ports.keys().isdisjoint(extra_ports), "备用图符端子与默认端子重复")
            ports.update(extra_ports)
            required_variant_pins = set(ports)
        repeat_switches = layout.get("repeat_switches", False)
        if repeat_switches:
            asset, ports = repeat_switch_symbol(symbol, ports, counts["count"], counts["start"])
        elif "relay_pitch" in layout:
            asset, ports = repeat_relay_symbol(symbol, ports, counts["channels"], layout["relay_pitch"])
        elif "labels" in layout:
            asset = label_symbol(symbol, layout["labels"], counts)
        elif "symbol" in layout:
            asset = symbol.read_bytes()
        else:
            asset = channel_symbol(layout, counts, ports)
        root = ET.fromstring(asset)
    else:
        root = ET.parse(symbol).getroot()
    x, y, width, height = map(float, root.attrib["viewBox"].split())
    require(x == y == 0 and 0 < width <= 10000 and 0 < height <= 10000, f"模板尺寸无效 {identity}")
    leads_at = {}
    for line in root.iter(f"{{{SVG_NAMESPACE}}}line"):
        for end in (1, 2):
            point = (float(line.attrib[f"x{end}"]), float(line.attrib[f"y{end}"]))
            leads_at.setdefault(point, []).append(line)
    anchors = {}
    pin_artwork = set()
    for node in root.iter():
        if (port := node.get("data-port")) is not None:
            pin_x, pin_y = float(node.attrib["cx"]), float(node.attrib["cy"])
            side = node.attrib["data-side"]
            require(port not in anchors and side in SIDES and 0 <= pin_x <= width and 0 <= pin_y <= height,
                    f"模板锚点无效 {identity}.{port}")
            require((pin_x, pin_y) in leads_at, f"模板引脚线与锚点有断口 {identity}.{port}")
            anchors[port] = (pin_x, pin_y, side)
            pin_artwork.add(node)
            pin_artwork.update(leads_at[(pin_x, pin_y)])
    missing = sorted(required_variant_pins - anchors.keys())
    require(not missing, f"备用图符缺少端子锚点 {identity}.{', '.join(missing)}")
    if variant or generated:
        require(anchors.keys() <= ports.keys(), f"图形使用了模板未定义的端子 {identity}")
        public["ports"] = [ports[pin] for pin in anchors]
    else:
        require(anchors.keys() == ports.keys(), f"模板端子与锚点不一致 {identity}")
    if variant or generated or "model_parts" in layout:
        public["model"] = layout_model(layout, counts)
    return Template(public, style_symbol(root, ports, pin_artwork, identity, internal_color, port_names=layout_symbol),
                    (width, height), anchors, view, adjustable)


@cache
def text_font(name):
    return pdf.Font(fontfile=str(EXTRA_FONT_PATH)) if name == "NotoExtra" else pdf.Font(name)


@cache
def font_buffer(name):
    return text_font(name).buffer


@cache
def font_for(char, mono):
    if char.isascii() and char.isprintable():
        return "cour" if mono else "helv"
    # Prefer Noto for units and subscripts. The fallback uses a Unicode font buffer.
    code = ord(char)
    if char.isprintable():
        if text_font("NotoExtra").has_glyph(code, fallback=False):
            return "NotoExtra"
        if code <= 0xffff and text_font("china-s").has_glyph(code, fallback=False):
            return "china-s"
    raise ValueError(f"图面字体不支持字符 {char!r} (U+{code:04X})")


def runs(value, mono):
    for name, chars in itertools.groupby(value, key=lambda c: font_for(c, mono)):
        yield "".join(chars), name


def run_width(run, name, size):
    if name in ("NotoExtra", "china-s"):
        return text_font(name).text_length(run, fontsize=size)
    return pdf.get_text_length(run, fontname=name, fontsize=size)


def width(value, size, mono=False):
    return sum(run_width(run, name, size) for run, name in runs(value, mono))


@cache
def font_vertical_metrics(name):
    font = text_font(name)
    return font.ascender, font.descender


def text_vertical_metrics(spans):
    metrics = [font_vertical_metrics(name) for _, name in spans]
    return max(top for top, _ in metrics), min(bottom for _, bottom in metrics)


def text(page, x, y, value, size, *, color=INK, mono=False, right=False, center_y=False, morph=None):
    spans = list(runs(value, mono))
    if center_y and spans:
        ascender, descender = text_vertical_metrics(spans)
        y += (ascender + descender) * size / 2
    if right:
        x -= width(value, size, mono)
    for run, name in spans:
        # The predefined PDF CJK encoding drops some mapped symbols (e.g. ∅).
        # Use the same Unicode font data for output as for coverage and advance checks.
        resource = {"china-s": "WiringCJK", "NotoExtra": "NotoExtra"}.get(name)
        if resource:
            page.insert_font(fontname=resource, fontbuffer=font_buffer(name))
        page.insert_text((x, y), run, fontname=resource or name, fontsize=size, color=color, morph=morph)
        x += run_width(run, name, size)


def read_label_style(style, context):
    require(isinstance(style, dict), f"{context} 应为对象")
    for field, value in style.items():
        if field == "shape":
            require(value in ("text", "rect", "rounded_rect", "pill"),
                    f"{context}.shape 应为 text、rect、rounded_rect 或 pill")
        elif field in ("fill", "stroke", "text_color"):
            transparent = field != "text_color"
            require(isinstance(value, str) and (COLOR_TOKEN.fullmatch(value) or transparent and value == "none"),
                    f"{context}.{field} 应使用 #RRGGBB" + (" 或 none" if transparent else ""))
        elif field in ("stroke_width", "radius", "padding_x", "padding_y"):
            require(type(value) in (float, int) and 0 <= value <= 3.4028234663852886e38,
                    f"{context}.{field} 应为有限非负数")
        else:
            raise ValueError(f"{context} 不支持字段 {field}")
    return style


def read_module_style(style, context):
    require(isinstance(style, dict), f"{context} 应为对象")
    for field, value in style.items():
        if field == "shape":
            require(value in ("template", "rect", "rounded_rect"),
                    f"{context}.shape 应为 template、rect 或 rounded_rect")
        elif field == "title":
            read_label_style(value, f"{context}.title")
        elif field in ("fill", "stroke", "stroke_width", "radius"):
            read_label_style({field: value}, context)
        else:
            raise ValueError(f"{context} 不支持字段 {field}")
    return style


def project_data(path):
    data = read_json(path)
    require(type(data["version"]) is int and data["version"] in (1, 2), "工程版本应为 1 或 2")
    require(data["version"] == 2 or data.get("lead_groups", []) == [], "lead_groups 需要工程版本 2")
    colors = data.get("colors", {})
    require(isinstance(colors, dict) and colors.keys() <= {"internal", "external"},
            "工程 colors 应为包含 internal 或 external 的对象")
    for name, value in colors.items():
        require(isinstance(value, str) and COLOR_TOKEN.fullmatch(value), f"工程 colors.{name} 应使用 #RRGGBB 格式")
    data["colors"] = {name: colors.get(name, DEFAULT_WIRING_COLOR) for name in ("internal", "external")}
    sheets = indexed(data["sheets"], "id", "图页")
    instances = indexed(data["instances"], "id", "配件实例")
    require(sheets and instances, "工程至少需要一页和一个配件实例")
    indexed(instances.values(), "reference", "位号")
    for device in instances.values():
        unknown = sorted(device.keys() - INSTANCE_FIELDS)
        require(not unknown, f"{device['reference']} 的实例字段未知：{', '.join(unknown)}")
    require(data["version"] == 2 or all(device.get("layout") is None for device in instances.values()),
            "layout 需要工程版本 2")
    text_rotation = data.get("text_rotation", "horizontal")
    require(text_rotation in ("horizontal", "follow"), "text_rotation 应为 horizontal 或 follow")
    require(data["version"] == 2 or "text_rotation" not in data, "text_rotation 需要工程版本 2")
    require(data["version"] == 2 or "module_style" not in data, "module_style 需要工程版本 2")
    module_defaults = read_module_style(data.get("module_style", {}), "工程 module_style")
    choices = {ident: (device["template"], device.get("view"), json.dumps(device.get("parameters", {}), sort_keys=True),
                       json.dumps(device.get("layout"), sort_keys=True))
               for ident, device in instances.items()}
    loaded = {(model, view, params, sizing): load_template(
        model, view, json.loads(params), internal_color=data["colors"]["internal"], sizing=json.loads(sizing))
        for model, view, params, sizing in set(choices.values())}
    templates = {ident: loaded[choice] for ident, choice in choices.items()}
    for ident, device in instances.items():
        require(device["sheet"] in sheets, f"{device['reference']} 引用了不存在的图页")
        require(all(isinstance(device.get(field, ""), str) for field in FIELDS), f"{device['reference']} 的文本字段无效")
        require(data["version"] == 2 or "text_rotation" not in device, "text_rotation 需要工程版本 2")
        require(device.setdefault("text_rotation", text_rotation) in ("horizontal", "follow"),
                f"{device['reference']} 的 text_rotation 应为 horizontal 或 follow")
        for field in ("rotation", "reference_rotation", "name_rotation", "note_rotation"):
            angle = device.get(field, 0)
            require(type(angle) is int and angle in (0, 90, 180, 270),
                    f"{device['reference']} 的 {field} 应为 0、90、180 或 270")
            require(not angle or data["version"] == 2, f"{field} 需要工程版本 2")
        require(not device.get("rotation") or device.get("inline_at") is None, "inline_at 元件的方向由引线决定")
        for field in ("component_scale", "module_scale"):
            if field in device:
                scale = device[field]
                require(data["version"] == 2, f"{device['reference']} 的 {field} 需要工程版本 2")
                require(type(scale) in (int, float) and 0 < scale <= 3.4028234663852886e38,
                        f"{device['reference']} 的 {field} 应为有限正数")
        require(data["version"] == 2 or "module_style" not in device, f"{device['reference']} 的 module_style 需要工程版本 2")
        override = read_module_style(device.get("module_style", {}), f"{device['reference']} 的 module_style")
        require(not override.get("title") or templates[ident].component_anchors() is None,
                f"{device['reference']} 的 module_style.title 仅适用于有独立标题的模块")
        style = module_defaults | override
        if "title" in style:
            style["title"] = module_defaults.get("title", {}) | override.get("title", {})
        device["module_style"] = style
        templates[ident] = styled_template(templates[ident], style)
        require(not templates[ident].public.get("model_locked") or not device.get("note"),
                f"{device['reference']} 的通道小字由模板参数生成，请移除 note 并设置 parameters")
        if "station" in device:
            station = device["station"]
            require("station" in templates[ident].public["fields"], f"{device['reference']} 的模板不支持站号")
            require(isinstance(station, str) and station.isprintable() and station == station.strip(),
                    f"{device['reference']} 的站号应为文本")
    endpoint_names = {f"{ident}.{pin}": f"{device['reference']}.{pin}"
                      for ident, device in instances.items() for pin in templates[ident].anchors}
    # Accept power terminals used by older Zhongsheng relay projects.
    legacy_endpoints = {
        f"{ident}.{old}": f"{ident}.{new}"
        for ident, template in templates.items()
        if template.public["id"] == "中盛继电器模块"
        for old, new in (("V+", "DC+"), ("V-", "DC-"))
        if new in template.anchors and old not in template.anchors
    }
    endpoint_names.update({old: endpoint_names[new] for old, new in legacy_endpoints.items()})
    nets = indexed(data["nets"], "name", "网络",
                   lambda name: bool(name) and name.isprintable() and name == name.strip())
    net_label_rotation = data.get("net_label_rotation", "horizontal")
    require(net_label_rotation in ("horizontal", "follow"), "net_label_rotation 应为 horizontal 或 follow")
    require(data["version"] == 2 or "net_label_rotation" not in data, "net_label_rotation 需要工程版本 2")
    require(data["version"] == 2 or "net_label_style" not in data, "net_label_style 需要工程版本 2")
    label_defaults = read_label_style(data.get("net_label_style", {}), "工程 net_label_style")
    members = {}
    display_names = {}
    for name, net in nets.items():
        # Preserve the original spelling in the netlist and on the page.
        previous = display_names.setdefault(" ".join(name.split()), name)
        if previous != name:
            print(f"接线图警告：网名 {previous!r} 和 {name!r} 仅空格不同，请核对标识", file=sys.stderr)
        require(data["version"] == 2 or "label_rotation" not in net, f"网络 {name} 的 label_rotation 需要工程版本 2")
        require(net.setdefault("label_rotation", net_label_rotation) in ("horizontal", "follow"),
                f"网络 {name} 的 label_rotation 应为 horizontal 或 follow")
        require(data["version"] == 2 or "label_style" not in net, f"网络 {name} 的 label_style 需要工程版本 2")
        net["label_style"] = label_defaults | read_label_style(net.get("label_style", {}), f"网络 {name} 的 label_style")
        external = net.get("external", False)
        require(isinstance(external, bool), f"网络 {name} 的 external 应为布尔值")
        require(isinstance(net["members"], list) and len(net["members"]) >= (1 if external else 2),
                f"网络 {name} 至少需要{'一个' if external else '两个'}端子")
        for endpoint in net["members"]:
            canonical = legacy_endpoints.get(endpoint, endpoint)
            require(canonical in endpoint_names and canonical not in members, f"端子不存在或已加入网络 {endpoint}")
            members[canonical] = name
    inline = {}
    for ident, device in instances.items():
        target = device.get("inline_at")
        if target is None:
            continue
        reference = device["reference"]
        require(isinstance(target, str), f"{reference} 的 inline_at 应填写 实例ID.端子ID")
        target = legacy_endpoints.get(target, target)
        host_id, _, host_pin = target.partition(".")
        require(host_id != ident and target in endpoint_names, f"{reference} 的组合端子不存在 {target!r}")
        host = instances[host_id]
        require(device["sheet"] == host["sheet"] and host.get("inline_at") is None,
                f"{reference} 应接到同页独立绘制的配件端子 {target}")
        pins = templates[ident].component_anchors()
        require(pins is not None, f"{reference} 的组合绘制需要左右同高的两端符号")
        net = members.get(target)
        require(net is not None and not nets[net].get("external") and len(nets[net]["members"]) == 2,
                f"{reference} 和 {target} 应通过只含这两个端子的网络连接")
        near = next((pin for pin in pins if members.get(f"{ident}.{pin}") == net), None)
        require(near is not None, f"{reference} 和 {target} 应通过只含这两个端子的网络连接")
        far = pins[1] if near == pins[0] else pins[0]
        inline.setdefault(host_id, {})[host_pin] = (ident, near, far)
    groups, placed = load_lead_groups(data.get("lead_groups", []), instances, templates,
                                      members, nets, legacy_endpoints, inline)
    for ident, device in instances.items():
        mounted = device.get("inline_at") is not None or ident in placed
        require("component_scale" not in device or mounted,
                f"{device['reference']} 的 component_scale 仅适用于串联或跨接元件")
        require("module_scale" not in device or not mounted,
                f"{device['reference']} 的 module_scale 仅适用于独立绘制的实例")
    if data["colors"]["external"] != data["colors"]["internal"]:
        for ident in placed:
            device = instances[ident]
            templates[ident] = load_template(
                device["template"], device.get("view"), device.get("parameters"),
                internal_color=data["colors"]["external"], sizing=device.get("layout"))
    for ident, device in instances.items():
        segments = device.get("segments", [])
        require(isinstance(segments, list), "segments 应为数组")
        if not segments:
            continue
        require(data["version"] == 2 and templates[ident].public["id"] == "中盛继电器模块", "segments 仅支持版本 2 的中盛继电器模块")
        require(device.get("inline_at") is None and device.get("layout") is None and ident not in inline and ident not in groups and ident not in placed, "分段模块暂不支持组合元件、引线组或 layout")
        params = device.get("parameters") or {}
        require("channel_start" not in params and "channel_end" not in params, "segments 不能与通道范围参数同时使用")
        total = max(params.get("inputs", 16), params.get("outputs", 16))
        covered, segment_sheets = set(), set()
        require(isinstance(segments[0], dict) and segments[0].get("sheet") == device["sheet"], "首个分段图页应与设备图页一致")
        for segment in segments:
            require(isinstance(segment, dict) and segment.keys() == {"sheet", "start", "end"}, "分段应包含 sheet、start 和 end")
            page, start, end = segment["sheet"], segment["start"], segment["end"]
            require(isinstance(page, str) and page in sheets and page not in segment_sheets, "分段图页不存在或重复")
            require(type(start) is int and type(end) is int and 1 <= start <= end <= total, "分段通道范围无效")
            channels = set(range(start, end + 1))
            require(covered.isdisjoint(channels), "分段通道重复")
            covered.update(channels)
            segment_sheets.add(page)
        require(len(covered) == total, "分段必须覆盖全部通道")
    return data, sheets, instances, templates, nets, members, endpoint_names, inline, groups, placed


def load_lead_groups(groups, instances, templates, members, nets, aliases, inline):
    require(isinstance(groups, list), "lead_groups 应为数组")
    by_host = {}
    placed = set()
    claimed_pins = set()
    for index, group in enumerate(groups, 1):
        context = f"引线组 {index}"
        require(isinstance(group, dict), f"{context} 应为对象")
        leads, bridge = group.get("leads"), group.get("bridge")
        require(isinstance(leads, list) and 1 <= len(leads) <= 2, f"{context} 需要一到两根引线")
        require(bridge is None or (isinstance(bridge, str) and len(leads) == 2),
                f"{context} 的 bridge 需要两根引线及一个元件实例 ID")
        require(all(isinstance(lead, dict) and isinstance(lead.get("from"), str)
                    for lead in leads), f"{context} 的 from 应填写 实例ID.端子ID")
        endpoints = [aliases.get(lead["from"], lead["from"]) for lead in leads]
        host, _, _ = endpoints[0].partition(".")
        require(host in instances and instances[host].get("inline_at") is None,
                f"{context} 需要独立的模块实例")
        sheet = instances[host]["sheet"]
        runs = []
        sides = set()
        local_nets = set()

        def part(ident):
            require(isinstance(ident, str) and ident in instances and ident != host
                    and instances[ident]["sheet"] == sheet and instances[ident].get("inline_at") is None,
                    f"{context} 的元件 {ident!r} 应为同页未配置 inline_at 的实例")
            require(ident not in placed, f"{context} 的元件 {ident} 已在引线组中")
            require(not instances[ident].get("rotation"), f"{context} 的元件 {ident} 的方向由引线决定")
            pins = templates[ident].component_anchors()
            require(pins is not None, f"{context} 的元件 {ident} 需要左右同高的两端符号")
            placed.add(ident)
            return pins

        for endpoint, lead in zip(endpoints, leads, strict=True):
            ident, _, pin = endpoint.partition(".")
            require(ident == host and pin in templates[host].anchors and endpoint in members,
                    f"{context} 的管脚 {endpoint} 应属于同一模块并加入网络")
            require(endpoint not in claimed_pins and pin not in inline.get(host, {}),
                    f"{context} 的管脚 {endpoint} 已用于组合绘制")
            claimed_pins.add(endpoint)
            sides.add(templates[host].anchors[pin][2])
            series = lead.get("series", [])
            require(isinstance(series, list), f"{context} 的 series 应为元件实例 ID 数组")
            parts = []
            nodes = [members[endpoint]]
            for ident in series:
                pins = part(ident)
                near = next((p for p in pins if members.get(f"{ident}.{p}") == nodes[-1]), None)
                require(near is not None, f"{context} 中 {ident} 未接到网络 {nodes[-1]}")
                far = pins[1] if near == pins[0] else pins[0]
                name = members.get(f"{ident}.{far}")
                require(name is not None, f"{context} 中 {ident}.{far} 未加入网络")
                parts.append((ident, near, far))
                nodes.append(name)
            require(len(set(nodes)) == len(nodes) and local_nets.isdisjoint(nodes),
                    f"{context} 的引线各段应使用不同网络")
            local_nets.update(nodes)
            runs.append((pin, parts, nodes))

        require(len(sides) == 1, f"{context} 的管脚应在模块同一侧")
        require(bridge is not None or any(parts for _, parts, _ in runs), f"{context} 缺少元件")
        branch = None
        if bridge is not None:
            pins = part(bridge)
            matches = [{members.get(f"{bridge}.{p}"): p for p in pins
                        if members.get(f"{bridge}.{p}") in nodes} for _, _, nodes in runs]
            require(all(len(match) == 1 for match in matches),
                    f"{context} 中 {bridge} 两端应分别连接两根引线")
            [(first_net, first_pin)], [(last_net, last_pin)] = [list(match.items()) for match in matches]
            branch = ((bridge, first_pin, last_pin),
                      (runs[0][2].index(first_net), runs[1][2].index(last_net)))
        for lane, (_, _, nodes) in enumerate(runs):
            for stage, name in enumerate(nodes[:-1]):
                expected = 3 if branch and stage == branch[1][lane] else 2
                net = nets[name]
                require(len(net["members"]) == expected and not net.get("external"),
                        f"{context} 的内部网络 {name} 含未绘制的连接")
        by_host.setdefault(host, []).append((runs, branch))
    require(placed.isdisjoint(by_host) and placed.isdisjoint(inline),
            "引线组里的元件不能同时作为模块引出其他组合")
    return by_host, placed


def place_rows(preferred, low, high, spacing):
    require(len(preferred) <= 1 or high - low >= (len(preferred) - 1) * spacing, "网络标签空间不足，请分图页")
    rows = []
    for index, pos in enumerate(preferred):
        floor = rows[-1] + spacing if rows else low
        ceiling = high - (len(preferred) - index - 1) * spacing
        rows.append(min(max(floor, pos), ceiling))
    return rows


@dataclass
class Caption:
    text: str
    parts: tuple = ()
    font: float = COMPONENT_FONT
    second_line: str = ""

    @classmethod
    def fields(cls, fields, separator=" ", font=COMPONENT_FONT):
        fields = tuple((value, angle) for value, angle in fields if value)
        if any(angle for _, angle in fields):
            parts = []
            for value, angle in fields:
                if angle and parts and parts[-1][1] == angle:
                    parts[-1] = (parts[-1][0] + separator + value, angle)
                else:
                    parts.append((value, angle))
            return cls("", tuple(parts), font)
        return cls(separator.join(value for value, _ in fields), font=font)

    def part_size(self, value, angle):
        length = width(value, self.font) + 2
        thickness = self.font * 14 / COMPONENT_FONT
        return (thickness, length) if angle in (90, 270) else (length, thickness)

    def width(self):
        if not self.parts:
            return max(width(self.text, self.font), width(self.second_line, self.font))
        return sum(self.part_size(value, angle)[0] for value, angle in self.parts) + 5 * (len(self.parts) - 1)

    def height(self):
        return max((self.part_size(value, angle)[1] for value, angle in self.parts), default=10)

    def height_beyond(self, available):
        return max(0, self.height() - available) if self.parts else 0

    def draw(self, page, x, y, color=MUTED):
        cy = y + self.height() / 2
        for value, angle in self.parts:
            w, _ = self.part_size(value, angle)
            cx = x + w / 2
            morph = (pdf.Point(cx, cy), pdf.Matrix(-angle)) if angle else None
            text(page, cx - width(value, self.font) / 2, cy, value, self.font,
                 color=color, center_y=True, morph=morph)
            x += w + 5


@dataclass
class InlinePart:
    template: Template
    near: tuple
    far: tuple
    caption: Caption
    scale_override: float | None = None

    @property
    def scale(self):
        return self.scale_override if self.scale_override is not None else COMPONENT_SCALE

    def width(self):
        return max(self.template.size[0] * self.scale, self.caption.width() + 6)

    def extents(self):
        above = self.near[1] * self.scale
        below = self.template.size[1] * self.scale - above + self.caption_depth()
        return above, below

    def caption_depth(self):
        return COMPONENT_BASELINE + 3 + self.caption.height_beyond(7)


@dataclass
class LabelBox:
    width: float
    height: float
    radius: float
    stroke_width: float

    def size(self, rotated=False):
        width, height = (self.height, self.width) if rotated else (self.width, self.height)
        return width + self.stroke_width, height + self.stroke_width


def label_box(name, font, style):
    if not name or style.get("shape", "text") == "text":
        return None
    return styled_box(label_width(name, font), font * LABEL_LINE_HEIGHT, style)


@cache
def label_font():
    return pdf.Font(fontfile=str(LABEL_FONT_PATH))


def label_width(value, size):
    font = label_font()
    return sum(font.glyph_advance(ord(char)) if font.has_glyph(ord(char), fallback=False)
               else width(char, 1, True) for char in value) * size


def styled_box(w, h, style):
    shape = style.get("shape", "text")
    if shape == "text":
        return None
    w += 2 * style.get("padding_x", 5)
    h += 2 * style.get("padding_y", 2)
    limit = min(w, h) / 2
    radius = limit if shape == "pill" else min(style.get("radius", 3), limit) if shape == "rounded_rect" else 0
    stroke_width = 0 if style.get("stroke") == "none" else style.get("stroke_width", .75)
    return LabelBox(w, h, radius, stroke_width)


def label_color(value, default=None):
    if value is None:
        return default
    if value == "none":
        return None
    return tuple(channel / 255 for channel in bytes.fromhex(value[1:]))


def paint_label_box(page, x, y, rotated, style, color, label):
    w, h = label.size(rotated)
    half_w, half_h = (w - label.stroke_width) / 2, (h - label.stroke_width) / 2
    fill = label_color(style.get("fill"))
    stroke = label_color(style.get("stroke"), color) if label.stroke_width else None
    if fill is not None or stroke is not None:
        page.draw_rect((x - half_w, y - half_h, x + half_w, y + half_h),
                       color=stroke, fill=fill, width=label.stroke_width,
                       radius=label.radius / min(label.width, label.height) if label.radius else None)


def draw_label_box(page, end, outward, rotated, name, font, style, color, label):
    w, h = label.size(rotated)
    x, y = end[0] + outward[0] * w / 2, end[1] + outward[1] * h / 2
    paint_label_box(page, x, y, rotated, style, color, label)
    nominal = width(name, font, True)
    # Keep PDF text in its selected fonts and fit it to the shared label advance.
    transform = pdf.Matrix(label_width(name, font) / nominal if nominal else 1, 1)
    if rotated:
        transform = transform * pdf.Matrix(-90)
    text(page, x - nominal / 2, y, name, font, mono=True, center_y=True,
         color=label_color(style.get("text_color"), color), morph=(pdf.Point(x, y), transform))


@dataclass
class Lead:
    anchor: tuple
    name: str
    component: InlinePart | None
    pin: str
    label_style: dict

    def label_width(self, font):
        box = label_box(self.name, font, self.label_style)
        return box.size()[0] if box else width(self.name, font, True)

    def label_half_height(self, font):
        box = label_box(self.name, font, self.label_style)
        return box.size()[1] / 2 if box else None


@dataclass
class GroupLane:
    anchor: tuple
    pin: str
    name: str
    label_vertical: bool
    label_style: dict
    parts: list
    centers: list
    end: float
    extents: tuple

    def depth(self, vertical, font):
        if box := label_box(self.name, font, self.label_style):
            return self.end + box.size(self.label_vertical)[vertical] + 5
        label = font if vertical and not self.label_vertical else width(self.name, font, True)
        return self.end + 5 + label


SERIES_SLOT_PADDING = 12
BRIDGE_SPAN_PADDING = 4
MIN_BRIDGE_AXIS_RATIO = .65
CAPTION_LINE_STEP = 12


def part_axis_extent(part):
    mid = (part.near[0] + part.far[0]) / 2
    return 2 * max(mid, part.template.size[0] - mid) * part.scale


def vertical_caption_height(part):
    if part.caption.parts:
        return part.caption.height()
    return COMPONENT_FONT + (CAPTION_LINE_STEP if part.caption.second_line else 0)


def minimum_vertical_bridge_span(part):
    # An explicit scale reserves room for the full bridge instead of compressing its axis.
    ratio = 1 if part.scale_override is not None else MIN_BRIDGE_AXIS_RATIO
    return max(part_axis_extent(part) * ratio,
               vertical_caption_height(part)) + BRIDGE_SPAN_PADDING


def group_part_size(part, vertical):
    along = part_axis_extent(part)
    cross = max(part.near[1], part.template.size[1] - part.near[1]) * part.scale
    caption = part.caption.width()
    if vertical:
        return max(along, vertical_caption_height(part)) + SERIES_SLOT_PADDING, (cross, cross + 5 + caption)
    return max(along, caption) + SERIES_SLOT_PADDING, (cross, cross + part.caption_depth())


@dataclass
class GroupSide:
    side: str
    lanes: list
    branches: list
    gaps: list
    depth: float
    margin: float

    def positions(self, scale):
        vertical = self.side in ("top", "bottom")
        return [lane.anchor[0 if vertical else 1] * scale for lane in self.lanes]

    def minimum_scale(self, *, allow_coincident=False):
        positions = self.positions(1)
        required = 0
        for (a, b), gap in zip(zip(positions, positions[1:]), self.gaps, strict=True):
            if b <= a:
                require(allow_coincident, "同侧管脚锚点重合，无法直出引线")
                return float("inf")
            required = max(required, gap / (b - a))
        return required

    def overflow(self, scale, span):
        positions = self.positions(scale)
        lower = min(pos - lane.extents[0] for pos, lane in zip(positions, self.lanes, strict=True))
        upper = max(pos + lane.extents[1] for pos, lane in zip(positions, self.lanes, strict=True))
        return max(0, self.margin - lower), max(0, upper + self.margin - span * scale)


def lead_direction(side):
    return side in ("top", "bottom"), side in ("right", "bottom")


def artwork_angle(near, far, vertical, forward):
    reversed_pins = forward != (far[0] > near[0])
    return 90 * vertical + 180 * reversed_pins


def layout_group_side(side, leads, groups, font, spacing, make_part, nets):
    vertical, forward = lead_direction(side)
    selected = {pin for runs, _ in groups for pin, _, _ in runs}
    lanes = [None] * len(leads)
    positions = {lead.pin: i for i, lead in enumerate(leads)}

    def set_lane(index, name, parts, start, branch=None):
        sizes = [group_part_size(part, vertical) for part in parts]
        centers = []
        end = start
        for stage in range(len(parts) + 1):
            if branch and stage == branch[0]:
                end = branch[1]
            if stage < len(parts):
                span = sizes[stage][0]
                centers.append(end + span / 2)
                end += span
        net = nets.get(name, {})
        style = net.get("label_style", {})
        label_vertical = vertical and net.get("label_rotation") == "follow"
        if box := label_box(name, font, style):
            half = box.size(label_vertical)[not vertical] / 2
        else:
            half = width(name, font, True) / 2 if vertical and not label_vertical else font / 2
        extents = tuple(max([half] + [extents[i] for _, extents in sizes]) for i in range(2))
        lanes[index] = GroupLane(leads[index].anchor, leads[index].pin, name, label_vertical,
                                 style, parts, centers, end + 7, extents)
        return lanes[index].depth(vertical, font)

    regular = [set_lane(i, lead.name, [lead.component] if lead.component else [], 20)
               for i, lead in enumerate(leads) if lead.pin not in selected]
    depth = max(regular, default=14)
    branches = []
    occupied = set()
    for runs, bridge in groups:
        indices = [positions[pin] for pin, _, _ in runs]
        interval = set(range(min(indices), max(indices) + 1))
        require(occupied.isdisjoint(interval), "同侧引线组的管脚范围不能交叠")
        occupied.update(interval)
        runs = [(pin, [make_part(part, (vertical, forward)) for part in parts], nodes[-1])
                for pin, parts, nodes in runs]
        start = 20
        end = None
        if bridge:
            # Reserve space only for the leads that the bridge crosses.
            crossed = lanes[min(indices):max(indices) + 1]
            start = max(start, max((lane.depth(vertical, font) + 6 for lane in crossed
                                    if lane is not None), default=0))
            link, stages = bridge
            part = make_part(link, (not vertical, indices[1] > indices[0]), stacked=not vertical)
            prefix = max(sum(group_part_size(p, vertical)[0] for p in parts[:stage])
                         for (_, parts, _), stage in zip(runs, stages, strict=True))
            caption_shared = False
            if not vertical and not part.caption.parts:
                line = " ".join(filter(None, (part.caption.text, part.caption.second_line)))
                line_width = width(line, COMPONENT_FONT)
                # Each bridge stage points to the first series slot beyond the junction.
                caption_shared = all(stage < len(chain)
                                     and line_width <= group_part_size(chain[stage], False)[0]
                                     for (_, chain, _), stage in zip(runs, stages, strict=True))
                if caption_shared:
                    part.caption.text, part.caption.second_line = line, ""
            _, (before, after) = group_part_size(part, not vertical)
            caption_left = caption_outward = False
            end_padding = 4
            if caption_shared:
                caption_left = side == "left"
                caption_outward = True
                after = before
                # Start the series column at the caption's leading edge.
                end_padding = 5
            elif not vertical and not part.caption.parts:
                caption_width = after - before
                inward_shift = max(0, caption_width + 4 - start)
                can_use_inward = (prefix == 0 and all(lane is None for lane in crossed)
                                  and inward_shift < caption_width - SERIES_SLOT_PADDING / 2)
                if can_use_inward:
                    start += inward_shift
                    after = before
                    caption_left = side == "right"
                else:
                    caption_left = side == "left"
                    caption_outward = True
                    # The following series slot already has half its padding before the artwork.
                    end_padding -= SERIES_SLOT_PADDING / 2
            elif side in ("left", "top"):
                before, after = after, before
            distance = start + prefix + before + 4
            end = distance + after + end_padding
            branches.append((part, indices, distance, caption_left, caption_outward, caption_shared))
        for lane, (index, (_, parts, name)) in enumerate(zip(indices, runs, strict=True)):
            boundary = (stages[lane], end) if bridge else None
            depth = max(depth, set_lane(index, name, parts, start, boundary))
    compact_rows = not vertical and bool(branches)
    gaps = []
    for a, b in zip(lanes, lanes[1:]):
        if compact_rows:
            padding = 2
        elif not groups:
            padding = 2 if any(lane.parts or label_box(lane.name, font, lane.label_style)
                               for lane in (a, b)) else 1
        else:
            padding = 4
        gaps.append(max(spacing, a.extents[1] + b.extents[0] + padding))
    for part, indices, _, _, _, caption_shared in branches:
        first, last = sorted(indices)
        minimum = minimum_vertical_bridge_span(part) if compact_rows else group_part_size(part, False)[0]
        if caption_shared:
            # A shared caption sits between the artwork and text of the two endpoint lanes.
            minimum = max(minimum, lanes[first].extents[1] + lanes[last].extents[0]
                          + vertical_caption_height(part) + BRIDGE_SPAN_PADDING)
        extra = max(0, minimum - sum(gaps[first:last])) / (last - first)
        for i in range(first, last):
            gaps[i] += extra
    return GroupSide(side, lanes, branches, gaps, depth, 4 if groups else 2)


def component_gap(first, second):
    return first.extents()[1] + second.extents()[0] + 2


def lead_gap(first, second, spacing, font):
    current = font if bool(first.component) != bool(second.component) else spacing
    a, b = first.label_half_height(font), second.label_half_height(font)
    if a is None and b is None:
        return current
    return max(current, (a or font / 2) + (b or font / 2) + 2)


def lead_row_limits(leads, high, spacing, font):
    limits = [high] * len(leads)
    next_component = None
    for i in range(len(leads) - 1, -1, -1):
        limits[i] -= max(0, (leads[i].label_half_height(font) or 0) - 10)
        if i + 1 < len(leads):
            limits[i] = min(limits[i], limits[i + 1] - lead_gap(leads[i], leads[i + 1], spacing, font))
        if component := leads[i].component:
            limits[i] = min(limits[i], high - max(0, component.extents()[1] - 10))
            if next_component is not None:
                limits[i] = min(limits[i], limits[next_component] - component_gap(component, leads[next_component].component))
            next_component = i
    return limits


def lead_rows(leads, preferred, low, high, spacing, font):
    limits = lead_row_limits(leads, high, spacing, font)
    rows = []
    previous_component = None
    for i, (lead, position) in enumerate(zip(leads, preferred, strict=True)):
        floor = rows[-1] + lead_gap(leads[i - 1], lead, spacing, font) if rows else low
        floor = max(floor, low + max(0, (lead.label_half_height(font) or 0) - 6))
        if lead.component:
            if previous_component is not None:
                floor = max(floor, rows[previous_component]
                            + component_gap(leads[previous_component].component, lead.component))
            previous_component = i
        rows.append(min(max(floor, position), limits[i]))
    return rows


def vertical_rail(leads, side, spacing, padding, font):
    sizes = [lead.component.extents() for lead in leads if lead.component]
    sizes.extend((half, half) for lead in leads if (half := lead.label_half_height(font)) is not None)
    if not sizes:
        return 10, spacing, padding + len(leads) * spacing
    above, below = map(max, zip(*sizes))
    step = max(spacing, above + below + 3)
    inner, outer = (below, above) if side == "top" else (above, below)
    start = max(10, inner + 3)
    return start, step, start + (len(leads) - 1) * step + outer + 3


@dataclass
class DeviceBlock:
    template: Template
    heading: Caption
    note: Caption
    grouped: dict
    connected_ports: tuple[str, ...]
    insets: tuple[float, float, float, float]
    net_font: int
    net_spacing: int
    compact_caption: bool
    rails: dict
    component_columns: dict
    group_sides: dict
    title_style: dict
    title_box: LabelBox | None
    photo_style: dict
    reference: str
    scale_override: float | None

    def heading_extra(self):
        return max(0, self.title_box.size()[1] - 19) if self.title_box else self.heading.height_beyond(19)

    def header_extra(self):
        return self.heading_extra() + self.note.height_beyond(7)

    def scale(self, factor):
        if self.scale_override is not None:
            return self.scale_override
        compact = self.template.adjustable_pins and ("left" in self.group_sides or "right" in self.group_sides)
        nominal = .90 if compact else .95
        base = max(self.template.minimum_scale, (.75 if self.template.view == "photo" else nominal) * factor)
        return max(base, self.minimum_lead_scale())

    def minimum_lead_scale(self):
        return max((group.minimum_scale() for group in self.group_sides.values()), default=0)

    def margins(self, scale):
        left, top, right, bottom = self.insets
        above = below = 0
        for side, group in self.group_sides.items():
            if side in ("left", "right"):
                a, b = group.overflow(scale, self.template.size[1])
                above, below = max(above, a), max(below, b)
                if side == "left":
                    left = max(left, group.depth)
                else:
                    right = max(right, group.depth)
            else:
                a, b = group.overflow(scale, self.template.size[0])
                left, right = max(left, a), max(right, b)
                if side == "top":
                    top += group.depth
                else:
                    bottom += group.depth
        return left, top + above, right, bottom + below, above, below

    def horizontal_space(self, scale):
        left, _, right, _, _, _ = self.margins(scale)
        half_symbol = self.template.size[0] * scale / 2
        if self.compact_caption:
            half_caption = self.note.width() / 2 + 6
        else:
            heading_width = self.title_box.size()[0] if self.title_box else self.heading.width()
            half_caption = max(heading_width, self.note.width()) / 2 + 10
        return max(half_symbol + left, half_caption), max(half_symbol + right, half_caption)

    def size(self, scale):
        _, top, _, bottom, _, _ = self.margins(scale)
        h = self.template.size[1]
        base = 18 if self.compact_caption else 60 + self.header_extra()
        minimum = base
        for side in ("left", "right"):
            leads = self.grouped[side]
            if leads and side not in self.group_sides:
                limits = lead_row_limits(leads, 0, self.net_spacing, self.net_font)
                top_extra = max(0, (leads[0].label_half_height(self.net_font) or 0) - 6)
                minimum = max(minimum, base + top_extra - limits[0])
        return sum(self.horizontal_space(scale)), max(h * scale + top + bottom, minimum)


def text_angles(device, angle):
    base = angle % 180 if device.get("text_rotation") == "follow" else 0
    return (device.get(field, base) for field in ("reference_rotation", "name_rotation", "note_rotation"))


def model_caption(device, template):
    model = template.public["model"]
    note = device.get("note", "")
    if template.public.get("note_append") is True:
        return " · ".join(filter(None, (model, note)))
    return note or model


def component_caption(device, template, angle, stacked=False):
    name = device.get("name") or template.public["name"]
    note = model_caption(device, template)
    station = f"站号 {device['station']}" if device.get("station") else ""
    reference_angle, name_angle, note_angle = text_angles(device, angle)
    if stacked and not any((reference_angle, name_angle, note_angle)):
        first = Caption.fields(((device["reference"], 0), (name, 0)))
        first.second_line = Caption.fields(((note, 0), (station, 0))).text
        return first
    return Caption.fields(((device["reference"], reference_angle), (name, name_angle), (note, note_angle), (station, 0)))


def device_block(device, template, tags, inline, groups, make_part, nets):
    compact_caption = template.component_anchors() is not None
    reference_angle, name_angle, note_angle = text_angles(device, 0)
    heading = Caption.fields((
        (device["reference"], reference_angle),
        (device.get("name") or template.public["name"], name_angle),
    ), "   ", 14)
    title_style = device["module_style"].get("title", {})
    title_box = None
    if title_style.get("shape", "text") != "text":
        if heading.parts:
            title_height = heading.height()
        else:
            ascender, descender = text_vertical_metrics(runs(heading.text, False))
            title_height = heading.font * max(1, ascender - descender)
        title_box = styled_box(heading.width(), title_height, title_style)
    photo_style = module_body_style(device["module_style"]) if template.view == "photo" else {}
    scale_override = device.get("module_scale")
    if scale_override is not None:
        # PDF coordinates use single precision.
        require(min(template.size) * scale_override >= PAGE_SIZE[0] * 2 ** -23,
                f"{device['reference']} 的 module_scale 太小，模块尺寸低于图纸坐标精度")
    model = model_caption(device, template)
    station = f"站号 {device['station']}" if device.get("station") else ""
    if compact_caption:
        note = component_caption(device, template, 0)
    elif note_angle and model:
        note = Caption.fields(((model, note_angle), (station, 0)), " · ")
    else:
        note = Caption(model + (f" · {station}" if station else ""))
    grouped = {side: [] for side in SIDES}
    configured = {side: [] for side in SIDES}
    for group in groups:
        configured[template.anchors[group[0][0][0]][2]].append(group)
    for pin, tag in tags.items():
        anchor = template.anchors[pin]
        side = anchor[2]
        link, far_net = inline.get(pin, (None, tag))
        direction = lead_direction(side) if template.adjustable_pins or configured[side] else None
        component = make_part(link, direction) if link else None
        grouped[side].append(Lead(anchor, far_net, component, pin, nets.get(far_net, {}).get("label_style", {})))
    for side, leads in grouped.items():
        leads.sort(key=lambda lead: lead.anchor[0 if side in ("top", "bottom") else 1])
    compact = bool(template.public.get("parameters")) or max(map(len, grouped.values())) >= 16
    net_font, net_spacing = (8, 9) if compact else (10, 15)
    padding = 12 if template.view == "photo" else 6
    group_sides = {}
    reserve = {}
    component_columns = {}
    for side, leads in grouped.items():
        on_side = configured[side]
        if on_side or (template.adjustable_pins and leads):
            group_sides[side] = layout_group_side(side, leads, on_side, net_font, net_spacing, make_part, nets)
            reserve[side] = padding
            continue
        if not compact_caption and leads and all(lead.component is None for lead in leads):
            minimum = scale_override
            if minimum is None:
                minimum = template.minimum_scale
            straight = layout_group_side(side, leads, on_side, net_font, net_spacing, make_part, nets)
            if straight.minimum_scale(allow_coincident=True) <= minimum:
                group_sides[side] = straight
                reserve[side] = padding
                continue
        ordinary = [lead.label_width(net_font) for lead in leads if not lead.component]
        attached = [lead for lead in leads if lead.component]
        reserve[side] = max(ordinary) + 32 if ordinary else padding
        if attached:
            # Keep the small print in its own column so unrelated leads can stay straight.
            start = max(ordinary) + 12 if ordinary else 0
            span = max(lead.component.width() for lead in attached)
            far_labels = max(lead.label_width(net_font) for lead in attached)
            component_columns[side] = (start, span)
            reserve[side] = max(reserve[side], 32 + start + span + far_labels)
    rails = {side: vertical_rail(grouped[side], side, net_spacing, padding, net_font)
             if side not in group_sides else (0, 0, 0) for side in ("top", "bottom")}
    title_extra = max(0, title_box.size()[1] - 19) if title_box else heading.height_beyond(19)
    header_extra = title_extra + note.height_beyond(7)
    photo_pad = 6 if photo_style else 0
    insets = (reserve["left"], (0 if compact_caption else 38 + header_extra) + rails["top"][2] + photo_pad,
              max(reserve[side] for side in SIDES[1:]),
              rails["bottom"][2] + (10 + note.height_beyond(7) if compact_caption else 0) + photo_pad)
    return DeviceBlock(template, heading, note, grouped, tuple(tags), insets, net_font, net_spacing,
                       compact_caption, rails, component_columns, group_sides, title_style, title_box, photo_style,
                       device["reference"], scale_override)


def pack_shelves(sizes, available_width, available_height):
    """Place consecutive blocks on a row, opening a new row when it fills."""
    positions = []
    x = y = row_height = 0
    for w, h in sizes:
        if x and x + w > available_width:
            x, y, row_height = 0, y + row_height + MODULE_GAP, 0
        if w > available_width or y + h > available_height:
            return None
        positions.append((x, y))
        x += w + MODULE_GAP
        row_height = max(row_height, h)
    return positions


def align_shelf_columns(positions, blocks, scales, page_width):
    if positions[-1][1] == positions[0][1]:
        return positions
    columns, entries = [], []
    previous_y = None
    for (_, y), block, scale in zip(positions, blocks, scales, strict=True):
        column = column + 1 if y == previous_y else 0
        previous_y = y
        left, right = block.horizontal_space(scale)
        if column == len(columns):
            columns.append((left, right))
        else:
            old_left, old_right = columns[column]
            columns[column] = max(left, old_left), max(right, old_right)
        entries.append((column, left, y))
    centers = []
    x = 0
    for left, right in columns:
        centers.append(x + left)
        x += left + right + MODULE_GAP
    if x - MODULE_GAP <= page_width:
        return [(centers[column] - left, y) for column, left, y in entries]
    return positions


def layout_devices(blocks, page_width, page_height, sheet):
    for block in blocks:
        if (scale := block.scale_override) is not None:
            if scale < block.template.minimum_scale:
                print(f"接线图警告：图页 {sheet} 的 {block.reference} 使用 module_scale={scale}，"
                      f"低于自动缩放下限 {block.template.minimum_scale}，请核对端子和文字可读性", file=sys.stderr)
            require(block.minimum_lead_scale() <= scale,
                    f"图页 {sheet} 的 {block.reference} 按 module_scale={scale} 绘制时引线净空不足")
    for factor in (1, .9, .8, .7, 0):
        scales = [block.scale(factor) for block in blocks]
        sizes = [block.size(scale) for block, scale in zip(blocks, scales, strict=True)]
        if (positions := pack_shelves(sizes, page_width, page_height)) is not None:
            positions = align_shelf_columns(positions, blocks, scales, page_width)
            break
        if (columns := pack_shelves([(h, w) for w, h in sizes], page_height, page_width)) is not None:
            positions = [(y, x) for x, y in columns]
            aligned = []
            start = 0
            for column in dict.fromkeys(x for x, _ in positions):
                indexes = [i for i, (x, _) in enumerate(positions) if x == column]
                spaces = [blocks[i].horizontal_space(scales[i]) for i in indexes]
                left, right = map(max, zip(*spaces))
                aligned.extend((start + left - space[0], positions[i][1]) for i, space in zip(indexes, spaces, strict=True))
                start += left + right + MODULE_GAP
            if start - MODULE_GAP <= page_width:
                positions = aligned
            break
    else:
        remedy = ("请调整 module_scale 或将部分模块移至其他图页"
                  if any(block.scale_override is not None for block in blocks)
                  else "请将部分模块移至其他图页")
        raise ValueError(f"图页 {sheet} 的模块及网络标签空间不足，{remedy}")
    used = max(x + w for (x, _), (w, _) in zip(positions, sizes, strict=True))
    offset = (page_width - used) / 2
    return zip(((x + offset, y) for x, y in positions), blocks, scales, strict=True)


def draw_symbol(page, box, asset, flipped=False):
    if flipped:
        root = ET.fromstring(asset)
        contents = list(root)
        root[:] = []
        group = ET.SubElement(root, f"{{{SVG_NAMESPACE}}}g", {"transform": f"translate({root.attrib['viewBox'].split()[2]} 0) scale(-1 1)"})
        group.extend(contents)
        asset = ET.tostring(root, encoding="utf-8")
    with pdf.open(stream=asset, filetype="svg") as symbol:
        with pdf.open(stream=symbol.convert_to_pdf(), filetype="pdf") as vector:
            page.show_pdf_page(box, vector, 0, keep_proportion=False)


def mounted_symbol(template, connected=None):
    root = ET.fromstring(template.asset)
    wired = template.anchors.keys() if connected is None else connected
    pins = {(float(node.get("cx")), float(node.get("cy"))) for node in root.iter()
            if node.get("data-port") in wired}
    tag = f"{{{SVG_NAMESPACE}}}line"
    w, h = template.size
    leads = []
    for parent in root.iter():
        for node in list(parent):
            if node.get("data-port") in wired:
                parent.remove(node)
            elif node.tag == tag:
                ends = [(float(node.get("x" + index)), float(node.get("y" + index))) for index in ("1", "2")]
                if any(end in pins for end in ends):
                    if ends[0] not in pins:
                        ends.reverse()
                    if template.rotation == 90:
                        ends = [(w - y, x) for x, y in ends]
                    elif template.rotation == 180:
                        ends = [(w - x, h - y) for x, y in ends]
                    elif template.rotation == 270:
                        ends = [(y, h - x) for x, y in ends]
                    leads.append(ends)
                    parent.remove(node)
    return ET.tostring(root, encoding="utf-8"), leads


def draw_terminal_wires(page, leads, position, color):
    for port, body in leads:
        (x, y), (end_x, end_y) = position(*port), position(*body)
        dx, dy = x - end_x, y - end_y
        length = math.hypot(dx, dy)
        if length:
            overlap = TERMINAL_JOIN_OVERLAP / length
            page.draw_line((x + dx * overlap, y + dy * overlap), (end_x, end_y), color=color, width=WIRE_WIDTH)


def draw_inline(page, component, start, elbow, rail, row, direction, color, has_label, column):
    template = component.template
    clearance, span = column
    center = rail + direction * (clearance + span / 2)
    flipped = (component.far[0] - component.near[0]) * direction < 0
    scale = component.scale
    w, h = template.size
    mid = (component.near[0] + component.far[0]) / 2
    x0 = center - (w - mid if flipped else mid) * scale
    y0 = row - component.near[1] * scale
    box = pdf.Rect(x0, y0, x0 + w * scale, y0 + h * scale)
    half = abs(component.far[0] - component.near[0]) * scale / 2
    page.draw_polyline([start, elbow, (rail, row)], color=color, width=WIRE_WIDTH)
    page.draw_line((rail, row), (center - direction * half, row), color=color, width=WIRE_WIDTH)
    asset, leads = mounted_symbol(template)
    draw_symbol(page, box, asset, flipped)
    draw_terminal_wires(page, leads,
                        lambda x, y: (x0 + (w - x if flipped else x) * scale, y0 + y * scale), color)
    caption = component.caption
    if caption.parts:
        caption.draw(page, center - caption.width() / 2, box.y1 + 3)
    else:
        text(page, center - caption.width() / 2, box.y1 + COMPONENT_BASELINE,
             caption.text, COMPONENT_FONT, color=MUTED)
    rail += direction * (clearance + span)
    if has_label:
        page.draw_line((center + direction * half, row), (rail, row), color=color, width=WIRE_WIDTH)
    return rail


def draw_group_part(page, part, start, end, color, axis_scale=None,
                    caption_left=False, caption_shift=0):
    x1, y1 = start
    x2, y2 = end
    vertical = x1 == x2
    angle = artwork_angle(part.near, part.far, vertical, y2 > y1 if vertical else x2 > x1)
    sign = 1 if angle < 180 else -1
    a, b, c, d = (0, sign, -sign, 0) if vertical else (sign, 0, 0, sign)
    w, h = part.template.size
    left, top = min(0, a * w + c * h), min(0, b * w + d * h)
    sw, sh = (h, w) if vertical else (w, h)
    transform = f"matrix({a} {b} {c} {d} {-left} {-top})"
    asset, leads = mounted_symbol(part.template)
    asset = transform_symbol(asset, (sw, sh), transform)
    mid = (part.near[0] + part.far[0]) / 2
    level = part.near[1]
    if axis_scale is None:
        axis_scale = part.scale
    sx, sy = (part.scale, axis_scale) if vertical else (axis_scale, part.scale)
    origin = ((x1 + x2) / 2 - (a * mid + c * level - left) * sx,
              (y1 + y2) / 2 - (b * mid + d * level - top) * sy)
    ox, oy = origin
    box = pdf.Rect(ox, oy, ox + sw * sx, oy + sh * sy)

    def position(x, y):
        return (ox + (a * x + c * y - left) * sx,
                oy + (b * x + d * y - top) * sy)

    page.draw_line(start, position(*part.near[:2]), color=color, width=WIRE_WIDTH)
    page.draw_line(position(*part.far[:2]), end, color=color, width=WIRE_WIDTH)
    draw_symbol(page, box, asset)
    draw_terminal_wires(page, leads, position, color)
    caption = part.caption
    cx, cy = (x1 + x2) / 2, (y1 + y2) / 2
    if caption.parts:
        if vertical:
            caption.draw(page, box.x1 + 5, cy - caption.height() / 2)
        else:
            caption.draw(page, cx - caption.width() / 2, box.y1 + 3)
    elif vertical:
        lines = (caption.text, caption.second_line) if caption.second_line else (caption.text,)
        first_y = cy + caption_shift - CAPTION_LINE_STEP * (len(lines) - 1) / 2
        label_x = box.x0 - 5 if caption_left else box.x1 + 5
        for i, line in enumerate(lines):
            text(page, label_x, first_y + i * CAPTION_LINE_STEP, line,
                 COMPONENT_FONT, color=MUTED, right=caption_left, center_y=True)
    else:
        text(page, cx - caption.width() / 2, box.y1 + COMPONENT_BASELINE,
             caption.text, COMPONENT_FONT, color=MUTED)


def draw_group_side(page, group, box, scale, offset, font, color):
    side = group.side
    vertical = side in ("top", "bottom")
    sign = -1 if side in ("left", "top") else 1
    edge = {"left": box.x0, "right": box.x1, "top": box.y0, "bottom": box.y1}[side]
    positions = group.positions(scale)

    def point(u, v):
        along = edge + sign * u
        return (box.x0 + v, along) if vertical else (along, box.y0 + v)

    for lane, row in zip(group.lanes, positions, strict=True):
        x, y, _ = lane.anchor
        start = (box.x0 + x * scale, box.y0 + y * scale)
        cursor = start
        for part, center in zip(lane.parts, lane.centers, strict=True):
            half = group_part_size(part, vertical)[0] / 2
            near, far = offset + center - half, offset + center + half
            page.draw_line(cursor, point(near, row), color=color, width=WIRE_WIDTH)
            draw_group_part(page, part, point(near, row), point(far, row), color)
            cursor = point(far, row)
        end = offset + lane.end
        page.draw_line(cursor, point(end, row), color=color, width=WIRE_WIDTH)
        if label := label_box(lane.name, font, lane.label_style):
            outward = (0, sign) if vertical else (sign, 0)
            draw_label_box(page, point(end, row), outward, lane.label_vertical, lane.name,
                           font, lane.label_style, color, label)
        elif lane.name:
            text_color = label_color(lane.label_style.get("text_color"), color)
            if lane.label_vertical:
                half = width(lane.name, font, True) / 2
                x, y = point(end + 5 + half, row)
                text(page, x - half, y, lane.name, font, color=text_color, mono=True, center_y=True,
                     morph=(pdf.Point(x, y), pdf.Matrix(-90)))
            else:
                x, y = point(end + (font / 2 + 4 if vertical else 5), row)
                if vertical:
                    x -= width(lane.name, font, True) / 2
                text(page, x, y, lane.name, font, color=text_color, mono=True,
                     right=side == "left", center_y=True)
    for part, (a, b), distance, caption_left, caption_outward, _ in group.branches:
        start, end = (point(offset + distance, positions[i]) for i in (a, b))
        axis_scale = part.scale
        if not vertical and part.scale_override is None:
            span = abs(end[1] - start[1]) - BRIDGE_SPAN_PADDING
            ratio = max(MIN_BRIDGE_AXIS_RATIO, min(1, span / part_axis_extent(part)))
            axis_scale *= ratio
        caption_shift = 0
        if caption_outward:
            upper = group.lanes[min(a, b)].extents[1]
            lower = group.lanes[max(a, b)].extents[0]
            room = max(0, (abs(end[1] - start[1]) - vertical_caption_height(part) - BRIDGE_SPAN_PADDING) / 2)
            caption_shift = max(-room, min(room, (upper - lower) / 2))
        draw_group_part(page, part, start, end, color, axis_scale, caption_left, caption_shift)
        for junction in (start, end):
            page.draw_circle(junction, 1.8, color=None, fill=color)


def draw_device(page, x0, y0, block, scale, colors):
    dw, dh = block.size(scale)
    x1, y1 = x0 + dw, y0 + dh
    center = x0 + block.horizontal_space(scale)[0]
    caption = block.note
    caption_x = center - caption.width() / 2
    template = block.template
    _, top, _, _, above, below = block.margins(scale)
    w, h = template.size
    if not block.compact_caption:
        heading = block.heading
        heading_x = center - heading.width() / 2
        title_color = label_color(block.title_style.get("text_color"), INK)
        if title_box := block.title_box:
            cy = y0 + 3 + title_box.size()[1] / 2
            paint_label_box(page, center, cy, False, block.title_style, INK, title_box)
            if heading.parts:
                heading.draw(page, heading_x, cy - heading.height() / 2, title_color)
            else:
                text(page, heading_x, cy, heading.text, heading.font, color=title_color, center_y=True)
        elif heading.parts:
            heading.draw(page, heading_x, y0 + 3, title_color)
        else:
            text(page, heading_x, y0 + 19, heading.text, heading.font, color=title_color)
        title_extra = block.heading_extra()
        if caption.parts:
            caption.draw(page, caption_x, y0 + 25 + title_extra)
        else:
            text(page, caption_x, y0 + 32 + title_extra, caption.text, COMPONENT_FONT, color=MUTED)
        separator = y0 + 38 + block.header_extra()
        page.draw_line((x0 + 10, separator), (x1 - 10, separator), color=RULE, width=.5)

    ox, oy = center - w * scale / 2, y0 + top
    box = pdf.Rect(ox, oy, ox + w * scale, oy + h * scale)
    real_photo = template.view == "photo"
    if real_photo:
        if style := block.photo_style:
            frame = box + (-4, -4, 4, 4)
            shorter = min(frame.width, frame.height)
            shape = style.get("shape", "template")
            radius = 0 if shape == "rect" else min(style.get("radius", 5 if shape == "rounded_rect" else 0), 4)
            width = min(style.get("stroke_width", 1), 4)
            fill = label_color(style.get("fill"))
            stroke = label_color(style.get("stroke"), RULE) if width else None
            if stroke is not None or fill is not None:
                page.draw_rect(frame, color=stroke, fill=fill, width=width, radius=radius / shorter if radius else None)
        page.insert_image(box, filename=template.asset, rotate=(-template.rotation) % 360)
    elif template.has_component_terminals() and block.connected_ports:
        asset, leads = mounted_symbol(template, block.connected_ports)
        draw_symbol(page, box, asset)
        draw_terminal_wires(page, leads, lambda x, y: (ox + x * scale, oy + y * scale), colors["external"])
    else:
        draw_symbol(page, box, template.asset)
    if block.compact_caption:
        if caption.parts:
            caption.draw(page, caption_x, box.y1 + below + 3)
        else:
            text(page, caption_x, box.y1 + 6, caption.text, COMPONENT_FONT, color=MUTED)

    for side, entries in block.grouped.items():
        if not entries:
            continue
        is_vertical = side in ("top", "bottom")
        if side in block.group_sides:
            offset = above if side == "top" else below if side == "bottom" else 0
            draw_group_side(page, block.group_sides[side], box, scale, offset, block.net_font, colors["external"])
            continue
        if not is_vertical:
            preferred = [oy + lead.anchor[1] * scale for lead in entries]
            low = y0 + (6 if block.compact_caption else 50 + block.header_extra())
            rows = lead_rows(entries, preferred, low, y1 - 10, block.net_spacing, block.net_font)
        for index, lead in enumerate(entries):
            x, y, _ = lead.anchor
            a, b = ox + x * scale, oy + y * scale
            if is_vertical:
                first, spacing, _ = block.rails[side]
                offset = first + (len(entries) - index - 1) * spacing
                row = box.y0 - offset - above if side == "top" else box.y1 + offset + below
                elbow = (a, row)
            else:
                row = rows[index]
                elbow = (a + (-6 if side == "left" else 6), b)
            rail = box.x0 - 20 if side == "left" else box.x1 + 20
            direction = -1 if side == "left" else 1
            if lead.component:
                rail = draw_inline(page, lead.component, (a, b), elbow, rail, row, direction,
                                   colors["external"], bool(lead.name), block.component_columns[side])
            else:
                page.draw_polyline([(a, b), elbow, (rail, row)], color=colors["external"], width=WIRE_WIDTH)
            if label := label_box(lead.name, block.net_font, lead.label_style):
                draw_label_box(page, (rail, row), (direction, 0), False, lead.name,
                               block.net_font, lead.label_style, colors["external"], label)
            elif lead.name:
                color = label_color(lead.label_style.get("text_color"), colors["external"])
                text(page, rail + direction * 5, row, lead.name, block.net_font, color=color, mono=True,
                     right=side == "left", center_y=True)

    if real_photo:
        marks = []
        for pin in block.connected_ports:
            x, y, _ = template.anchors[pin]
            marks.append((pin, ox + x * scale, oy + y * scale))
        draw_photo_marks(page, box, marks, color=colors["internal"], compact=True)


def draw_photo(page, frame, photo, path, endpoint_names, color):
    x0, y0, x1, y1 = frame
    text(page, x0 + 10, y0 + 23, "实物接口", 16)
    image = pdf.Pixmap(local_file(path.parent, photo["file"]))
    ratio = min((x1 - x0 - 20) / image.width, (y1 - y0 - 85) / image.height)
    left, top = x0 + 10, y0 + 50
    box = pdf.Rect(left, top, left + image.width * ratio, top + image.height * ratio)
    page.insert_image(box, pixmap=image)
    require(width(photo["caption"], 9) < x1 - x0 - 20, "照片说明过长")
    text(page, left, box.y1 + 18, photo["caption"], 9, color=MUTED)
    marks = []
    for mark in photo["marks"]:
        endpoint = mark["endpoint"]
        rx, ry = mark["at"]
        require(endpoint in endpoint_names, f"照片端子引用无效 {endpoint}")
        require(all(isinstance(value, (int, float)) and 0 <= value <= 1 for value in (rx, ry)), f"照片标记坐标无效 {endpoint}")
        x, y = box.x0 + rx * box.width, box.y0 + ry * box.height
        marks.append((endpoint_names[endpoint], x, y))
    draw_photo_marks(page, box, marks, color=color)


def draw_photo_marks(page, box, marks, *, color, compact=False):
    font, height, radius, inset, padding = (8, 12, 3, 16, 4) if compact else (10, 17, 5, 31, 6)
    stroke = 1.15 if compact else 1.6
    # Leave a visible gap between the outer edges of adjacent marker rings.
    for (first, x, y), (second, u, v) in itertools.combinations(marks, 2):
        radius = min(radius, (math.hypot(x - u, y - v) - stroke - .5) / 2)
        require(radius >= 1.5, f"照片接点 {first}、{second} 太近，请放大照片或核对锚点")
    columns = {1: [], -1: []}
    for name, x, y in marks:
        tag_w = width(name, font, True) + 2 * padding
        direction = 1 if x + inset + tag_w <= box.x1 else -1
        columns[direction].append((x, y, name, tag_w))

    label_boxes = []
    for direction, entries in columns.items():
        entries.sort(key=lambda entry: entry[1])
        low, high = box.y0 + 1, box.y1 - height - 1
        preferred = [y - height // 2 for _, y, _, _ in entries]
        rows = place_rows(preferred, low, high, height + 1) if compact else [max(low, min(y, high)) for y in preferred]
        for (x, y, name, tag_w), ty in zip(entries, rows, strict=True):
            tx = x + inset if direction == 1 else x - inset - tag_w
            tag = pdf.Rect(tx, ty, tx + tag_w, ty + height)
            require(box.contains(tag) and not any(tag.intersects(other) for other in label_boxes), f"照片标签空间不足 {name}")
            label_boxes.append(tag)
            page.draw_circle((x, y), radius, color=color, width=stroke)
            page.draw_line((x + radius * direction, y), (tx if direction == 1 else tx + tag_w, ty + height // 2), color=color, width=.75 if compact else 1)
            page.draw_rect(tag, color=color, fill=WHITE, width=.65)
            text(page, tx + padding, ty + (height - 3 if compact else 12), name, font, color=color, mono=True)


def compose(path):
    data, sheets, devices, templates, nets, members, endpoint_names, inline, groups, placed = project_data(path)
    colors = {role: tuple(channel / 255 for channel in bytes.fromhex(value[1:]))
              for role, value in data["colors"].items()}
    sheet_order = {sheet: i for i, sheet in enumerate(sheets)}

    def make_part(link, direction, stacked=False):
        ident, near_pin, far_pin = link
        template = templates[ident]
        near, far = template.anchors[near_pin], template.anchors[far_pin]
        angle = artwork_angle(near, far, *direction) if direction else 0
        device = devices[ident]
        return InlinePart(template, near, far, component_caption(device, template, angle, stacked),
                          device.get("component_scale"))

    document = pdf.open()
    try:
        for _ in sheets:
            document.new_page(width=PAGE_SIZE[0], height=PAGE_SIZE[1])
        document.set_metadata({"title": data["title"], "subject": data.get("source", "")})
        require(width(data["title"], 11) < 610 and width(data.get("source", ""), 9) < 778, "工程标题或来源说明过长")
        for sheet, number in sheet_order.items():
            page = document[number]
            require(width(sheets[sheet]["title"], 27) < 610, f"图页 {sheet} 的标题过长")
            page.draw_rect(page.rect, color=None, fill=WHITE)
            page.draw_rect((32, 32, 36, 78), color=None, fill=PAGE_ACCENT)
            text(page, 48, 41, data["title"], 11, color=MUTED)
            text(page, 48, 72, sheets[sheet]["title"], 27)
            text(page, 808, 58, f"{sheet} / {len(sheets):02d}", 13, color=PAGE_ACCENT, mono=True, right=True)
            page.draw_line((32, 91), (810, 91), color=RULE, width=.65)
            text(page, 32, 570, data.get("source", ""), 9, color=MUTED)
            page.draw_line((32, 550), (810, 550), color=RULE, width=.65)
            rows = []
            for original in devices.values():
                segments = original.get("segments", [])
                segment = next((part for part in segments if part["sheet"] == sheet), None)
                if segment is not None:
                    device = original.copy()
                    params = original.get("parameters") or {}
                    device["parameters"] = {
                        **params,
                        "channel_start": segment["start"],
                        "channel_end": segment["end"],
                        "show_interfaces": segment is segments[0] and params.get("show_interfaces", True),
                    }
                    rows.append(device)
                elif not segments and original["sheet"] == sheet:
                    rows.append(original)
            photo = sheets[sheet].get("photo")
            require(rows, f"图页 {sheet} 缺少配件")
            # shortcut: one photo column per sheet, extend when real drawings need several photos side by side.
            edge = 394 if photo else 810
            blocks = []
            for device in rows:
                ident = device["id"]
                if device.get("inline_at") is not None or ident in placed:
                    continue
                template = templates[ident]
                if device.get("segments"):
                    template = load_template(device["template"], device.get("view"), device.get("parameters"),
                                             internal_color=data["colors"]["internal"], sizing=device.get("layout"))
                    template = styled_template(template, device["module_style"])
                rotation = device.get("rotation", 0)
                template = rotate_template(template, rotation)
                tags = {pin: name for pin in template.anchors
                        if (name := members.get(f"{ident}.{pin}")) is not None}
                attached = {pin: (link, members.get(f"{link[0]}.{link[2]}", ""))
                            for pin, link in inline.get(ident, {}).items()}
                grouped = groups.get(ident, [])
                block = device_block(device, template, tags, attached, grouped, make_part, nets)
                if template.adjustable_pins and block.group_sides:
                    minimum = device.get("module_scale", template.public["min_scale"])
                    if block.minimum_lead_scale() > minimum:
                        clearances = []
                        for group in block.group_sides.values():
                            for first, second, gap in zip(group.lanes, group.lanes[1:], group.gaps):
                                before, after = (second, first) if rotation in (90, 180) else (first, second)
                                clearances.append((before.pin, after.pin, (gap + .01) / minimum))
                        template = load_template(device["template"], device.get("view"), device.get("parameters"),
                                                 internal_color=data["colors"]["internal"],
                                                 sizing=device.get("layout"), clearances=clearances)
                        template = styled_template(template, device["module_style"])
                        require(tags.keys() <= template.anchors.keys(), "重排后的符号缺少已接线管脚")
                        block = device_block(device, rotate_template(template, rotation), tags, attached, grouped,
                                             make_part, nets)
                blocks.append(block)
            for (x, y), block, scale in layout_devices(blocks, edge - 32, 430, sheet):
                draw_device(page, 32 + x, 108 + y, block, scale, colors)
            if photo:
                page.draw_rect((410, 108, 810, 414), color=RULE, fill=PAPER, width=.65)
                draw_photo(page, (410, 108, 810, 414), photo, path, endpoint_names, colors["internal"])
        return document, {name: [endpoint_names[p] for p in net["members"]] for name, net in nets.items()}
    except Exception:
        document.close()
        raise


def svg_outputs(document, output):
    paths = [output.with_stem(f"{output.stem}-p{i + 1:02d}") if len(document) > 1 else output
             for i in range(len(document))]
    ET.register_namespace("", SVG_NAMESPACE)
    ET.register_namespace("xlink", XLINK_NAMESPACE)
    ns = f"{{{SVG_NAMESPACE}}}"
    outputs = {}
    for page, path in zip(document, paths, strict=True):
        root = ET.fromstring(page.get_svg_image(text_as_path=True))
        title = ET.Element(f"{ns}title")
        title.text = f"{document.metadata['title']} · 第 {page.number + 1} 页"
        root.insert(0, title)
        description = ET.Element(f"{ns}desc")
        description.text = page.get_text()
        root.insert(1, description)
        outputs[path] = ET.tostring(root, encoding="utf-8", xml_declaration=True)
    return outputs


def write_outputs(outputs, project):
    source = project.resolve()
    for path in outputs:
        require(path.resolve() != source, f"输出路径与输入工程冲突 {path}")
        require(not path.exists() or path.is_file() or path.is_symlink(), f"输出路径应为文件 {path}")
    parent = next(iter(outputs)).parent
    if len(outputs) == 1:
        path, content = next(iter(outputs.items()))
        with tempfile.TemporaryDirectory(dir=parent) as temp:
            staged = Path(temp) / "page"
            staged.write_bytes(content)
            staged.replace(path)
        return
    temp = Path(tempfile.mkdtemp(dir=parent))
    committed = []
    preserve = False
    try:
        for index, content in enumerate(outputs.values()):
            (temp / f"new-{index}").write_bytes(content)
        for index, path in enumerate(outputs):
            backup = temp / f"old-{index}"
            if path.exists() or path.is_symlink():
                path.replace(backup)
            committed.append((path, backup, False))
            (temp / f"new-{index}").replace(path)
            committed[-1] = (path, backup, True)
    except OSError as error:
        failures = []
        for path, backup, written in reversed(committed):
            try:
                if backup.exists() or backup.is_symlink():
                    backup.replace(path)
                elif written:
                    path.unlink(missing_ok=True)
            except OSError as rollback:
                failures.append(f"{path}: {rollback}")
        if failures:
            preserve = True
            raise OSError(f"{error}。恢复输出失败，备份位于 {temp}。{', '.join(failures)}") from error
        raise
    finally:
        if not preserve:
            shutil.rmtree(temp)


def main():
    parser = argparse.ArgumentParser(description="测试治具接线图")
    parser.add_argument("--version", action="version", version=f"wiring {__version__}")
    commands = parser.add_subparsers(dest="command", required=True)
    part = commands.add_parser("part")
    part.add_argument("identity", nargs="?")
    part.add_argument("--parameters", type=json.loads)
    commands.add_parser("validate").add_argument("project", type=Path)
    render = commands.add_parser("render")
    render.add_argument("project", type=Path)
    render.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        if args.command == "part":
            if args.identity:
                fields = load_template(args.identity, parameters=args.parameters).public.copy()
                fields.pop("min_scale", None)
                result = fields
            else:
                require(args.parameters is None, "查询参数时请指定配件模板")
                result = [f"{p.parent.parent.name}@{p.parent.name}" for p in sorted(LIBRARY.glob("*/*/part.json"))]
        else:
            if args.command == "render":
                require(args.output.suffix.lower() in (".pdf", ".svg") and args.output.resolve() != args.project.resolve(),
                        "输出路径应是单独的 PDF 或 SVG 文件")
            document, nets = compose(args.project)
            with document:
                result = {"pages": len(document), "nets": nets}
                if args.command == "render":
                    if args.output.suffix.lower() == ".svg":
                        outputs = svg_outputs(document, args.output)
                        result["svg"] = [str(p) for p in outputs]
                    else:
                        document.subset_fonts()
                        outputs = {args.output: document.tobytes(garbage=3, deflate=True)}
                        result["pdf"] = str(args.output)
                    write_outputs(outputs, args.project)
        print(json.dumps(result, ensure_ascii=False, indent=2))
        return 0
    except (ValueError, KeyError, TypeError, AttributeError, OSError, RuntimeError, ET.ParseError) as error:
        print(f"接线图校验失败：{error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
