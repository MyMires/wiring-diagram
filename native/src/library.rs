use std::{
    collections::{HashMap, HashSet},
    io::Cursor,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader};
use include_dir::{Dir, include_dir};
use serde::Deserialize;
use serde_json::{Value, json};
use xmltree::{Element, XMLNode};

static LIBRARY: Dir = include_dir!("$CARGO_MANIFEST_DIR/../library");

const LEGACY_NAMES: [(&str, &str); 13] = [
    ("air-valve-control", "气阀控制"),
    ("limit-switch", "行程开关"),
    ("switching-power-supply", "开关电源"),
    ("zhongsheng-relay-16in16out", "中盛继电器模块"),
    ("zhongsheng-voltage-8ch", "中盛电压采集模块"),
    ("中盛8通道电压采集模块", "中盛电压采集模块"),
    ("中盛16入16出继电器模块", "中盛继电器模块"),
    ("中间继电器-双常开", "中间继电器"),
    ("常开按钮", "按钮"),
    ("常闭按钮", "按钮"),
    ("功率电阻", "电阻"),
    ("极性电容", "电容"),
    ("发光二极管", "二极管"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

pub const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

impl Side {
    fn parse(value: &str) -> Result<Self> {
        Ok(match value {
            "left" => Self::Left,
            "right" => Self::Right,
            "top" => Self::Top,
            "bottom" => Self::Bottom,
            _ => bail!("无效端子方向 {value:?}"),
        })
    }
}

#[derive(Clone)]
pub struct Anchor {
    pub pin: String,
    pub x: f32,
    pub y: f32,
    pub side: Side,
}

#[derive(Clone)]
pub enum Asset {
    Symbol(String),
    Photograph(Photo),
}

#[derive(Clone)]
pub struct Template {
    pub public: Value,
    pub asset: Asset,
    pub size: (f32, f32),
    pub anchors: Vec<Anchor>,
    pub adjustable_pins: bool,
    pub rotation: u16,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SymbolLayout {
    width: Option<f32>,
    height: Option<f32>,
    #[serde(default)]
    pin_spacing: HashMap<String, f32>,
}

pub type PinClearance<'a> = (&'a str, &'a str, f32);
pub type TerminalLead = [(f32, f32); 2];

pub struct MountedSymbol {
    pub svg: String,
    pub terminal_leads: Vec<TerminalLead>,
}

impl Template {
    pub fn mounted_symbol(&self, wired: impl Fn(&str) -> bool) -> Result<MountedSymbol> {
        let Asset::Symbol(svg) = &self.asset else {
            bail!("组合元件缺少符号");
        };
        let mut root = Element::parse(svg.as_bytes())?;
        let mut pins = HashSet::new();
        walk(&mut root, &mut |node| {
            if node
                .attributes
                .get("data-port")
                .is_some_and(|pin| wired(pin))
            {
                pins.insert(point(coordinate(node, "cx")?, coordinate(node, "cy")?));
            }
            Ok(())
        })?;
        let mut terminal_leads = Vec::new();
        extract_terminal_leads(&mut root, &pins, &wired, &mut terminal_leads)?;
        let (w, h) = self.size;
        for (x, y) in terminal_leads.iter_mut().flatten() {
            (*x, *y) = match self.rotation {
                90 => (w - *y, *x),
                180 => (w - *x, h - *y),
                270 => (*y, h - *x),
                _ => (*x, *y),
            };
        }
        let mut artwork = Vec::new();
        root.write_with_config(
            &mut artwork,
            xmltree::EmitterConfig::new().write_document_declaration(false),
        )?;
        Ok(MountedSymbol {
            svg: String::from_utf8(artwork)?,
            terminal_leads,
        })
    }

    pub fn apply_module_style(&mut self, style: &crate::project::ModuleStyle) -> Result<()> {
        use crate::project::ModuleShape;

        let Asset::Symbol(svg) = &mut self.asset else {
            return Ok(());
        };
        if !style.has_body() {
            return Ok(());
        }
        let mut root = Element::parse(svg.as_bytes())?;
        let position = if self.public["module_body"] == true || self.adjustable_pins {
            root.children.iter().position(|child| {
                child
                    .as_element()
                    .is_some_and(|element| element.name == "rect")
            })
        } else {
            None
        };
        let mut body = match position {
            Some(index) => root.children.remove(index).as_element().unwrap().clone(),
            None => {
                let mut element = Element::new("rect");
                element.attributes.extend([
                    ("x".into(), "0".into()),
                    ("y".into(), "0".into()),
                    ("width".into(), self.size.0.to_string()),
                    ("height".into(), self.size.1.to_string()),
                    ("fill".into(), "none".into()),
                    ("stroke".into(), "#6a879b".into()),
                ]);
                element
            }
        };
        let (x, y, w, h) = (
            coordinate(&body, "x")?,
            coordinate(&body, "y")?,
            coordinate(&body, "width")?,
            coordinate(&body, "height")?,
        );
        if style.shape == Some(ModuleShape::Rect) {
            body.attributes.insert("rx".into(), "0".into());
            body.attributes.remove("ry");
        } else if style.shape == Some(ModuleShape::RoundedRect) || style.body.radius.is_some() {
            let mut limit = w.min(h) / 2.0;
            walk(&mut root, &mut |element| {
                if element.name == "line" {
                    for (a, b) in [("x1", "y1"), ("x2", "y2")] {
                        let (px, py) = (coordinate(element, a)?, coordinate(element, b)?);
                        if (x..=x + w).contains(&px)
                            && ((py - y).abs().min((py - y - h).abs()) < 0.001)
                        {
                            limit = limit.min(px - x).min(x + w - px);
                        }
                        if (y..=y + h).contains(&py)
                            && ((px - x).abs().min((px - x - w).abs()) < 0.001)
                        {
                            limit = limit.min(py - y).min(y + h - py);
                        }
                    }
                }
                Ok(())
            })?;
            let radius = style.body.radius.unwrap_or(5.0).min(limit);
            body.attributes.insert("rx".into(), radius.to_string());
            body.attributes.remove("ry");
        }
        for (field, value) in [("fill", &style.body.fill), ("stroke", &style.body.stroke)] {
            if let Some(value) = value {
                body.attributes.insert(field.into(), value.clone());
            }
        }
        if let Some(width) = style.body.stroke_width {
            let width = width.min(w.min(h) / 2.0);
            body.attributes
                .insert("stroke-width".into(), width.to_string());
            if body
                .attributes
                .get("stroke")
                .is_none_or(|stroke| stroke != "none")
            {
                let inset = width / 2.0;
                for (field, value) in [
                    ("x", x + inset),
                    ("y", y + inset),
                    ("width", w - width),
                    ("height", h - width),
                ] {
                    body.attributes.insert(field.into(), value.to_string());
                }
                for field in ["rx", "ry"] {
                    if let Some(radius) = body.attributes.get_mut(field) {
                        *radius = (radius.parse::<f32>()? - inset).max(0.0).to_string();
                    }
                }
            }
        }
        root.children
            .insert(position.unwrap_or(0), XMLNode::Element(body));
        let mut result = Vec::new();
        root.write_with_config(
            &mut result,
            xmltree::EmitterConfig::new().write_document_declaration(false),
        )?;
        *svg = String::from_utf8(result)?;
        Ok(())
    }

    pub fn rotate(&mut self, rotation: u16) {
        let (w, h) = self.size;
        let (a, b, c, d, e, f) = match rotation {
            0 => return,
            90 => (0.0, 1.0, -1.0, 0.0, h, 0.0),
            180 => (-1.0, 0.0, 0.0, -1.0, w, h),
            270 => (0.0, -1.0, 1.0, 0.0, 0.0, w),
            _ => unreachable!("project orientation is validated before drawing"),
        };
        let sides = [Side::Top, Side::Right, Side::Bottom, Side::Left];
        for anchor in &mut self.anchors {
            (anchor.x, anchor.y) = (
                a * anchor.x + c * anchor.y + e,
                b * anchor.x + d * anchor.y + f,
            );
            let index = sides.iter().position(|&side| side == anchor.side).unwrap();
            anchor.side = sides[(index + usize::from(rotation / 90)) % 4];
        }
        if matches!(rotation, 90 | 270) {
            self.size = (h, w);
        }
        if let Asset::Symbol(svg) = &mut self.asset {
            let (w, h) = self.size;
            *svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}"><g transform="matrix({a} {b} {c} {d} {e} {f})">{svg}</g></svg>"#
            );
        }
        self.rotation = rotation;
    }

    pub fn component_anchors(&self) -> Option<[usize; 2]> {
        let [a, b] = self.anchors.as_slice() else {
            return None;
        };
        if !matches!(self.asset, Asset::Symbol(_)) || a.y != b.y {
            return None;
        }
        match (a.side, b.side) {
            (Side::Left, Side::Right) if a.x < b.x => Some([0, 1]),
            (Side::Right, Side::Left) if b.x < a.x => Some([1, 0]),
            _ => None,
        }
    }

    pub fn has_component_terminals(&self) -> bool {
        self.component_anchors().is_some()
            || (matches!(self.rotation, 90 | 270)
                && matches!(&self.anchors[..], [a, b] if a.x == b.x && a.y != b.y
                    && matches!((a.side, b.side), (Side::Top, Side::Bottom) | (Side::Bottom, Side::Top))))
    }
}

#[derive(Clone)]
pub struct Photo {
    pub width: f32,
    pub height: f32,
    pub url: String,
}

impl Photo {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let format = image::guess_format(bytes).context("无法识别实物照片格式")?;
        let (width, height) =
            ImageReader::with_format(Cursor::new(bytes), format).into_dimensions()?;
        let (media, data) = match format {
            ImageFormat::Png => ("image/png", STANDARD.encode(bytes)),
            ImageFormat::Jpeg => ("image/jpeg", STANDARD.encode(bytes)),
            _ => {
                let mut png = Cursor::new(Vec::new());
                image::load_from_memory_with_format(bytes, format)?
                    .write_to(&mut png, ImageFormat::Png)?;
                ("image/png", STANDARD.encode(png.into_inner()))
            }
        };
        Ok(Self {
            width: width as f32,
            height: height as f32,
            url: format!("data:{media};base64,{data}"),
        })
    }
}

pub fn string<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value[field]
        .as_str()
        .with_context(|| format!("{field} 应为文本"))
}

pub fn array<'a>(value: &'a Value, field: &str) -> Result<&'a [Value]> {
    value[field]
        .as_array()
        .map(Vec::as_slice)
        .with_context(|| format!("{field} 应为数组"))
}

fn number(value: &Value) -> Result<f32> {
    value
        .as_f64()
        .map(|v| v as f32)
        .filter(|v| v.is_finite())
        .context("坐标应为有限数值")
}

pub fn photo_point(value: &Value) -> Result<(f32, f32)> {
    let coordinates = array(value, "at")?;
    let [x, y] = coordinates else {
        bail!("照片坐标应为两个数值")
    };
    let (x, y) = (number(x)?, number(y)?);
    ensure!(
        (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y),
        "照片坐标应在 0–1 之间"
    );
    Ok((x, y))
}

fn versions<'a>(dir: &'a Dir<'_>) -> impl Iterator<Item = &'a str> {
    dir.dirs().filter_map(|version| {
        let name = version.path().file_name()?.to_str()?;
        let part = version.path().join("part.json");
        (name.bytes().all(|b| b.is_ascii_digit()) && LIBRARY.get_file(part).is_some())
            .then_some(name)
    })
}

pub fn identities() -> Vec<String> {
    let mut result: Vec<_> = LIBRARY
        .dirs()
        .flat_map(|dir| versions(dir).map(|version| (dir.path(), version)))
        .collect();
    result.sort();
    result
        .into_iter()
        .map(|(path, version)| format!("{}@{version}", path.display()))
        .collect()
}

fn file(path: impl AsRef<Path>) -> Result<&'static [u8]> {
    let path = path.as_ref();
    LIBRARY
        .get_file(path)
        .map(|file| file.contents())
        .with_context(|| format!("模板文件不存在 {}", path.display()))
}

fn read(path: impl AsRef<Path>) -> Result<Value> {
    Ok(serde_json::from_slice(file(path)?)?)
}

fn asset_path(folder: &Path, name: &str) -> Result<PathBuf> {
    let path = Path::new(name);
    ensure!(
        path.components()
            .all(|component| matches!(component, std::path::Component::Normal(_))),
        "资源应是模板内的文件 {name}"
    );
    Ok(folder.join(path))
}

fn is_model_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
}

fn is_pin(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_+/-".contains(&b))
}

pub fn load(
    identity: &str,
    view: Option<&str>,
    parameters: Option<&Value>,
    color: &str,
) -> Result<Template> {
    load_with_layout(identity, view, parameters, color, None, &[])
}

pub fn load_with_layout(
    identity: &str,
    view: Option<&str>,
    parameters: Option<&Value>,
    color: &str,
    sizing: Option<&SymbolLayout>,
    clearances: &[PinClearance<'_>],
) -> Result<Template> {
    let (model, version) = identity
        .split_once('@')
        .map_or((identity, None), |(m, v)| (m, Some(v)));
    ensure!(
        is_model_token(model)
            && version.is_none_or(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())),
        "模板引用应为 型号 或 型号@版本 {identity:?}"
    );
    let requested_model = model;
    let model = if LIBRARY.get_dir(model).is_some() {
        model
    } else {
        LEGACY_NAMES
            .iter()
            .find_map(|&(old, name)| (old == model).then_some(name))
            .unwrap_or(model)
    };
    let dir = LIBRARY
        .get_dir(model)
        .with_context(|| format!("未找到模板 {model:?} 的任何版本"))?;
    let version = match version {
        Some(version) => version,
        None => versions(dir)
            .max_by_key(|name| {
                let significant = name.trim_start_matches('0');
                (significant.len(), significant, *name)
            })
            .with_context(|| format!("未找到模板 {model:?} 的任何版本"))?,
    };
    let folder = dir.path().join(version);
    let mut public = read(folder.join("part.json"))?;
    ensure!(
        public["id"] == model
            && serde_json::from_str::<u64>(version)
                .ok()
                .zip(public["version"].as_u64())
                .is_some_and(|(expected, actual)| expected == actual),
        "模板 ID 或版本与目录不一致 {identity}"
    );
    let mut ports = HashMap::new();
    for port in array(&public, "ports")? {
        let id = string(port, "id")?;
        ensure!(
            is_pin(id) && ports.insert(id.to_owned(), port.clone()).is_none(),
            "端子 {id:?} 无效或重复"
        );
    }

    let legacy_defaults = public
        .as_object_mut()
        .and_then(|fields| fields.remove("legacy_defaults"))
        .unwrap_or_default();
    let mut counts = HashMap::new();
    let mut variant = false;
    let mut reference_prefix = None;
    let specs = public["parameters"].as_object();
    let has_parameters = specs.is_some();
    if let Some(parameters) = parameters.filter(|value| !value.is_null()) {
        let parameters = parameters.as_object().context("模板参数应为 JSON 对象")?;
        ensure!(
            parameters
                .keys()
                .all(|name| specs.is_some_and(|specs| specs.contains_key(name))),
            "{identity} 的模板参数无效"
        );
    }
    for (name, spec) in specs.into_iter().flatten() {
        let default = &spec["default"];
        let value = parameters
            .and_then(|parameters| parameters.get(name))
            .or_else(|| legacy_defaults[requested_model].get(name))
            .unwrap_or(default);
        if let Some(choices) = spec.get("choices") {
            let choices = choices.as_array().context("参数可选值应为数组")?;
            ensure!(
                [default, value]
                    .into_iter()
                    .all(|value| value.is_string() && choices.contains(value)),
                "{identity} 的 {name} 应为以下选项之一：{}",
                spec["choices"]
            );
            if let Some(prefix) = value
                .as_str()
                .and_then(|value| spec["reference_prefixes"].get(value))
            {
                reference_prefix = Some(prefix.clone());
            }
        } else if spec["type"] == "boolean" {
            ensure!(
                default.is_boolean() && value.is_boolean(),
                "{identity} 的 {name} 应为布尔值 true 或 false"
            );
        } else {
            let min = spec["min"].as_i64().context("模板参数的最小值应为整数")?;
            let max = spec["max"].as_i64().context("模板参数的最大值应为整数")?;
            ensure!(default.is_i64(), "模板参数的默认值应为整数");
            ensure!(
                value
                    .as_i64()
                    .is_some_and(|value| (min..=max).contains(&value)),
                "{identity} 的 {name} 应为 {min}–{max} 的整数"
            );
        }
        variant |= value != default;
        counts.insert(name.clone(), value.clone());
    }

    if model == "中盛继电器模块" {
        let total = count(&counts, "inputs")?.max(count(&counts, "outputs")?);
        ensure!(total > 0, "至少配置一个输入或输出通道");
        let start = count(&counts, "channel_start")?;
        // The stock board has 16 channels. Resolve both the layout and query default for this board.
        let end = parameters
            .and_then(|params| params.get("channel_end"))
            .and_then(Value::as_i64)
            .unwrap_or(total);
        ensure!(
            start <= total && end <= total,
            "显示通道范围应在 1–{total} 内"
        );
        ensure!(start <= end, "显示起始通道不能大于结束通道");
        counts.insert("channel_end".into(), json!(end));
        public["parameters"]["channel_end"]["default"] = json!(total);
        for n in 17..=total {
            for prefix in ["X", "NO", "COM", "NC"] {
                let pin = format!("{prefix}{n}");
                ports.insert(pin.clone(), json!({"id": pin, "name": pin}));
            }
        }
    }

    let symbol = folder.join("symbol.svg");
    let layout_path = folder.join("channel-layout.json");
    let photo = folder.join("photo.json");
    let layout = if has_parameters && LIBRARY.get_file(&layout_path).is_some() {
        Some(read(&layout_path)?)
    } else {
        None
    };
    if let Some(prefix) = reference_prefix {
        public["reference_prefix"] = prefix;
    }
    if let Some(names) = layout
        .as_ref()
        .and_then(|layout| layout.get("distinct_parameters"))
    {
        let mut selected = HashSet::new();
        for name in names.as_array().context("互异参数应为数组")? {
            let name = name.as_str().context("互异参数名应为文本")?;
            let value = counts
                .get(name)
                .with_context(|| format!("模板缺少参数 {name}"))?;
            ensure!(
                selected.insert(value.to_string()),
                "{identity} 的参数 {} 必须互不相同",
                names
            );
        }
    }
    let has_symbol = LIBRARY.get_file(&symbol).is_some();
    let has_sections = layout
        .as_ref()
        .is_some_and(|layout| layout["sections"].is_object());
    let layout_symbol = !has_symbol && has_sections;
    let views: Vec<_> = [
        ("symbol", has_symbol || layout_symbol),
        ("photo", LIBRARY.get_file(&photo).is_some()),
    ]
    .into_iter()
    .filter_map(|(name, available)| available.then_some(name))
    .collect();
    let view = view
        .or_else(|| views.first().copied())
        .with_context(|| format!("配件缺少图面模板 {identity}"))?;
    ensure!(views.contains(&view), "配件 {identity} 不支持图面 {view:?}");
    public["views"] = json!(views);
    let adjustable_pins = view == "symbol" && has_sections;
    let requested_layout = !clearances.is_empty()
        || sizing.is_some_and(|sizing| {
            sizing.width.is_some() || sizing.height.is_some() || !sizing.pin_spacing.is_empty()
        });
    ensure!(
        !requested_layout || adjustable_pins,
        "{identity} 当前图面不支持调整符号尺寸或管脚间距"
    );
    if let Some(sizing) = sizing {
        ensure!(
            sizing
                .width
                .iter()
                .chain(&sizing.height)
                .chain(sizing.pin_spacing.values())
                .all(|&value| value > 0.0 && value <= 10000.0),
            "layout 尺寸和间距应为 0 到 10000 的正数"
        );
    }
    if view == "photo" {
        ensure!(!variant, "{identity} 的实物图面不支持重排通道数");
        let config = read(photo)?;
        let photo = Photo::from_bytes(file(asset_path(&folder, string(&config, "file")?)?)?)?;
        let size = (360.0, 360.0 * photo.height / photo.width);
        let mut anchors = Vec::new();
        for (pin, value) in config["ports"]
            .as_object()
            .context("照片模板缺少端子锚点")?
        {
            let (x, y) = photo_point(value)?;
            anchors.push(Anchor {
                pin: pin.clone(),
                x: x * size.0,
                y: y * size.1,
                side: Side::parse(string(value, "side")?)?,
            });
        }
        ensure!(
            anchors.len() == ports.len() && anchors.iter().all(|a| ports.contains_key(&a.pin)),
            "实物模板端子与锚点不一致 {identity}"
        );
        return Ok(Template {
            public,
            asset: Asset::Photograph(photo),
            size,
            anchors,
            adjustable_pins,
            rotation: 0,
        });
    }

    let generated = layout_symbol || requested_layout;
    let mut required_variant_pins = HashSet::new();
    let mut root = if generated || variant {
        let layout = match layout {
            Some(value) => value,
            None => read(layout_path)?,
        };
        let mut active_layout = &layout;
        let mut active_symbol = symbol;
        if let Some(alternate) = layout.get("variant").filter(|_| !generated)
            && matches_parameters(&alternate["when"], &counts)?
        {
            active_layout = alternate;
            active_symbol = asset_path(&folder, string(alternate, "symbol")?)?;
            for field in ["min_scale", "name"] {
                if let Some(value) = alternate.get(field) {
                    public[field] = value.clone();
                }
            }
            if let Some(omitted) = alternate.get("omit_ports") {
                for value in omitted.as_array().context("备用图符省略端子应为数组")? {
                    let pin = value.as_str().context("省略端子应为文本")?;
                    ensure!(
                        ports.remove(pin).is_some(),
                        "备用图符省略的端子未定义或重复 {pin}"
                    );
                }
            }
            for port in array(alternate, "ports")? {
                let pin = string(port, "id")?;
                ensure!(
                    is_pin(pin) && ports.insert(pin.to_owned(), port.clone()).is_none(),
                    "端子 {pin:?} 无效或重复"
                );
            }
            required_variant_pins.extend(ports.keys().cloned());
        }
        public["model"] = json!(layout_model(active_layout, &counts)?);
        if generated {
            channel_symbol(active_layout, &counts, &mut ports, sizing, clearances)?
        } else {
            configure(
                Element::parse(file(active_symbol)?)?,
                &mut ports,
                active_layout,
                &counts,
            )?
        }
    } else {
        if let Some(layout) = layout.filter(|layout| layout.get("model_parts").is_some()) {
            public["model"] = json!(layout_model(&layout, &counts)?);
        }
        Element::parse(file(symbol)?)?
    };
    let size = symbol_size(&root)?;
    let mut leads = HashSet::new();
    walk(&mut root, &mut |element| {
        if element.name == "line" {
            for (x, y) in [("x1", "y1"), ("x2", "y2")] {
                if let (Some(x), Some(y)) = (element.attributes.get(x), element.attributes.get(y)) {
                    leads.insert(point(x.parse()?, y.parse()?));
                }
            }
        }
        Ok(())
    })?;
    let mut anchors = Vec::new();
    let mut points = HashSet::new();
    let mut seen = HashSet::new();
    walk(&mut root, &mut |element| {
        if let Some(pin) = element.attributes.get("data-port") {
            let (x, y) = (coordinate(element, "cx")?, coordinate(element, "cy")?);
            let side = Side::parse(attribute(element, "data-side")?)?;
            ensure!(
                seen.insert(pin.clone())
                    && ports.contains_key(pin)
                    && (0.0..=size.0).contains(&x)
                    && (0.0..=size.1).contains(&y),
                "模板锚点无效 {identity}.{pin}"
            );
            ensure!(
                leads.contains(&point(x, y)),
                "模板引脚线与锚点有断口 {identity}.{pin}"
            );
            points.insert(point(x, y));
            anchors.push(Anchor {
                pin: pin.clone(),
                x,
                y,
                side,
            });
            element.attributes.insert("stroke".into(), color.into());
        }
        Ok(())
    })?;
    if let Some(pin) = required_variant_pins.difference(&seen).min() {
        bail!("备用图符缺少端子锚点 {identity}.{pin}");
    }
    ensure!(
        variant || generated || anchors.len() == ports.len(),
        "模板端子与锚点不一致 {identity}"
    );
    if variant || generated {
        public["ports"] = json!(
            anchors
                .iter()
                .map(|anchor| &ports[&anchor.pin])
                .collect::<Vec<_>>()
        );
    }
    walk(&mut root, &mut |element| {
        if element.name == "line" {
            for (x, y) in [("x1", "y1"), ("x2", "y2")] {
                if let (Some(x), Some(y)) = (element.attributes.get(x), element.attributes.get(y))
                    && points.contains(&point(x.parse()?, y.parse()?))
                {
                    element.attributes.insert("stroke".into(), color.into());
                    break;
                }
            }
        }
        if let Some(role) = element.attributes.get("data-circuit-role") {
            let key = match role.as_str() {
                "wire" => "stroke",
                "junction" => "fill",
                _ => bail!("{identity} 的电路图形角色无效 {role}"),
            };
            element.attributes.insert(key.into(), color.into());
        }
        if element.name == "text" {
            let label = element.get_text().unwrap_or_default();
            let port = ports.get(label.trim());
            let role = element
                .attributes
                .get("data-text-role")
                .map(String::as_str)
                .or_else(|| port.is_some().then_some("terminal"));
            if let Some(role) = role {
                let fill = match role {
                    "terminal" | "interface" => color,
                    "reference" => "#172b3c",
                    "description" => "#465968",
                    "emergency" => "#a1273b",
                    _ => bail!("{identity} 的文字角色无效 {role}"),
                };
                element.attributes.insert("fill".into(), fill.into());
            }
            if let Some(port) = port.filter(|_| layout_symbol) {
                set_text(element, string(port, "name")?.to_owned());
            }
        }
        Ok(())
    })?;
    root.attributes.insert("width".into(), size.0.to_string());
    root.attributes.insert("height".into(), size.1.to_string());
    let mut buffer = Vec::new();
    root.write_with_config(
        &mut buffer,
        xmltree::EmitterConfig::new().write_document_declaration(false),
    )?;
    Ok(Template {
        public,
        asset: Asset::Symbol(String::from_utf8(buffer)?),
        size,
        anchors,
        adjustable_pins,
        rotation: 0,
    })
}

fn point(x: f32, y: f32) -> (u32, u32) {
    (
        if x == 0.0 { 0 } else { x.to_bits() },
        if y == 0.0 { 0 } else { y.to_bits() },
    )
}

fn attribute<'a>(element: &'a Element, name: &str) -> Result<&'a str> {
    element
        .attributes
        .get(name)
        .map(String::as_str)
        .with_context(|| format!("{} 缺少 {name}", element.name))
}

fn coordinate(element: &Element, name: &str) -> Result<f32> {
    Ok(attribute(element, name)?.parse()?)
}

fn extract_terminal_leads(
    element: &mut Element,
    pins: &HashSet<(u32, u32)>,
    wired: &impl Fn(&str) -> bool,
    leads: &mut Vec<TerminalLead>,
) -> Result<()> {
    for mut node in std::mem::take(&mut element.children) {
        if let XMLNode::Element(child) = &mut node {
            if child
                .attributes
                .get("data-port")
                .is_some_and(|pin| wired(pin))
            {
                continue;
            }
            if child.name == "line" {
                let mut ends = [
                    (coordinate(child, "x1")?, coordinate(child, "y1")?),
                    (coordinate(child, "x2")?, coordinate(child, "y2")?),
                ];
                if pins.contains(&point(ends[0].0, ends[0].1)) {
                    leads.push(ends);
                    continue;
                }
                if pins.contains(&point(ends[1].0, ends[1].1)) {
                    ends.swap(0, 1);
                    leads.push(ends);
                    continue;
                }
            }
            extract_terminal_leads(child, pins, wired, leads)?;
        }
        element.children.push(node);
    }
    Ok(())
}

fn symbol_size(root: &Element) -> Result<(f32, f32)> {
    let parts = attribute(root, "viewBox")?
        .split_whitespace()
        .map(str::parse::<f32>)
        .collect::<Result<Vec<_>, _>>()?;
    let [x, y, w, h] = parts[..] else {
        bail!("模板 viewBox 应包含四个数值")
    };
    ensure!(
        x == 0.0 && y == 0.0 && w > 0.0 && h > 0.0 && w <= 10_000.0 && h <= 10_000.0,
        "模板尺寸无效"
    );
    Ok((w, h))
}

fn walk(element: &mut Element, visit: &mut impl FnMut(&mut Element) -> Result<()>) -> Result<()> {
    visit(element)?;
    for node in &mut element.children {
        if let XMLNode::Element(child) = node {
            walk(child, visit)?;
        }
    }
    Ok(())
}

fn move_y(element: &mut Element, offset: f32) -> Result<()> {
    for name in ["y", "y1", "y2", "cy"] {
        if let Some(value) = element.attributes.get_mut(name) {
            *value = (value.parse::<f32>()? + offset).to_string();
        }
    }
    Ok(())
}

fn set_text(element: &mut Element, label: String) {
    element.children = vec![XMLNode::Text(label)];
}

fn format_parameters(pattern: &str, parameters: &HashMap<String, Value>) -> String {
    parameters
        .iter()
        .fold(pattern.to_owned(), |text, (key, value)| {
            let label = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            text.replace(&format!("{{{key}}}"), &label)
        })
}

fn layout_model(layout: &Value, parameters: &HashMap<String, Value>) -> Result<String> {
    if let Some(parts) = layout.get("model_parts") {
        let mut segments = Vec::new();
        for (name, pattern) in parts.as_object().context("小字分段应为对象")? {
            if count(parameters, name)? > 0 {
                let pattern = pattern.as_str().context("小字分段应为文本")?;
                segments.push(format_parameters(pattern, parameters));
            }
        }
        ensure!(!segments.is_empty(), "至少配置一个输入或输出通道");
        return Ok(segments.join(" / "));
    }
    Ok(format_parameters(string(layout, "model")?, parameters))
}

fn matches_parameters(when: &Value, parameters: &HashMap<String, Value>) -> Result<bool> {
    let when = when.as_object().context("配置条件应为对象")?;
    ensure!(
        when.keys().all(|name| parameters.contains_key(name)),
        "配置条件引用了未定义的参数"
    );
    Ok(when
        .iter()
        .all(|(name, value)| parameters.get(name) == Some(value)))
}

fn count(counts: &HashMap<String, Value>, name: &str) -> Result<i64> {
    counts
        .get(name)
        .and_then(Value::as_i64)
        .with_context(|| format!("模板缺少整数参数 {name}"))
}

fn configure(
    mut root: Element,
    ports: &mut HashMap<String, Value>,
    layout: &Value,
    counts: &HashMap<String, Value>,
) -> Result<Element> {
    if layout["repeat_switches"] == true {
        let (w, h) = symbol_size(&root)?;
        let count = count(counts, "count")?;
        let start = self::count(counts, "start")?;
        let prototype = std::mem::take(&mut root.children);
        let existing = std::mem::take(ports);
        root.attributes
            .insert("viewBox".into(), format!("0 0 {w} {}", h * count as f32));
        for index in 0..count {
            let label = format!("S{}", start + index);
            let mut children = prototype.clone();
            for child in &mut children {
                if let XMLNode::Element(element) = child {
                    walk(element, &mut |element| {
                        move_y(element, index as f32 * h)?;
                        if let Some(pin) = element.attributes.get_mut("data-port") {
                            let (_, contact) =
                                pin.split_once('-').context("行程开关端子缺少触点编号")?;
                            let mut port = existing.get(pin).context("行程开关端子未定义")?.clone();
                            *pin = format!("{label}-{contact}");
                            port["id"] = json!(pin);
                            ports.insert(pin.clone(), port);
                        }
                        if element.attributes.contains_key("data-switch-label") {
                            set_text(element, label.clone());
                        }
                        Ok(())
                    })?;
                }
            }
            root.children.extend(children);
        }
    } else if let Some(pitch) = layout.get("relay_pitch") {
        repeat_relay(&mut root, ports, count(counts, "channels")?, number(pitch)?)?;
    } else if let Some(formats) = layout["labels"].as_object() {
        let mut labels: HashMap<_, _> = formats
            .iter()
            .map(|(name, pattern)| {
                Ok((
                    name.clone(),
                    format_parameters(pattern.as_str().context("参数文字应为文本")?, counts),
                ))
            })
            .collect::<Result<_>>()?;
        ensure!(
            labels.values().collect::<HashSet<_>>().len() == labels.len(),
            "模块内部的开关位号不能重复"
        );
        walk(&mut root, &mut |element| {
            if let Some(name) = element.attributes.get("data-parameter-label") {
                let label = labels
                    .remove(name)
                    .context("模块图形参数文字未定义或重复")?;
                set_text(element, label);
            }
            Ok(())
        })?;
        ensure!(labels.is_empty(), "模块图形缺少参数文字位置");
    } else if layout.get("symbol").is_none() {
        root = channel_symbol(layout, counts, ports, None, &[])?;
    }
    Ok(root)
}

fn repeat_relay(
    root: &mut Element,
    ports: &mut HashMap<String, Value>,
    channels: i64,
    pitch: f32,
) -> Result<()> {
    let (w, h) = symbol_size(root)?;
    let row_key = "data-relay-channel";
    let rows: Vec<_> = root
        .children
        .iter()
        .enumerate()
        .filter_map(|(index, child)| {
            child
                .as_element()
                .filter(|row| row.attributes.contains_key(row_key))
                .map(|row| (index, row))
        })
        .collect();
    let Some(&(row_position, first)) = rows.first() else {
        bail!("继电器缺少第 1 组触点")
    };
    ensure!(
        attribute(first, row_key)? == "1",
        "继电器符号须包含第 1 组触点"
    );
    let mut prototype = first.clone();
    let mut prototype_pins = Vec::new();
    walk(&mut prototype, &mut |element| {
        if let Some(pin) = element.attributes.get("data-port") {
            prototype_pins.push(pin.clone());
        }
        Ok(())
    })?;
    let delta = (channels as f32 - rows.len() as f32) * pitch;
    root.attributes
        .insert("viewBox".into(), format!("0 0 {w} {}", h + delta));
    let outline = root.get_mut_child("rect").context("继电器符号缺少外框")?;
    outline.attributes.insert(
        "height".into(),
        (coordinate(outline, "height")? + delta).to_string(),
    );
    let mut coil = false;
    let mut linkage = false;
    for child in root.children.iter_mut().filter_map(XMLNode::as_mut_element) {
        if child.attributes.contains_key("data-relay-coil") {
            coil = true;
            walk(child, &mut |element| move_y(element, delta))?;
        }
        if child.attributes.contains_key("data-relay-linkage") {
            linkage = true;
            let top = coordinate(child, "data-top")? as i64;
            let bottom = (coordinate(child, "data-bottom")? + delta) as i64;
            let x = attribute(child, "data-x")?;
            let path: Vec<_> = (top..bottom)
                .step_by(6)
                .map(|y| format!("M {x} {y} V {}", (y + 3).min(bottom)))
                .collect();
            child.attributes.insert("d".into(), path.join(" "));
        }
    }
    ensure!(coil && linkage, "继电器符号缺少线圈或联动线");
    root.children.retain(|child| {
        !child
            .as_element()
            .is_some_and(|row| row.attributes.contains_key(row_key))
    });
    for channel in 1..=channels {
        let mut row = prototype.clone();
        row.attributes.insert(row_key.into(), channel.to_string());
        let labels: HashMap<_, _> = prototype_pins
            .iter()
            .map(|pin| (pin.as_str(), pin.replacen('1', &channel.to_string(), 1)))
            .collect();
        walk(&mut row, &mut |element| {
            move_y(element, (channel - 1) as f32 * pitch)?;
            if let Some(pin) = element.attributes.get_mut("data-port") {
                let replacement = labels.get(pin.as_str()).context("继电器端子未定义")?;
                let mut data = ports.get(pin).context("继电器端子未定义")?.clone();
                *pin = replacement.clone();
                data["id"] = json!(pin);
                data["name"] = json!(string(&data, "name")?.replacen(
                    "第 1 组",
                    &format!("第 {channel} 组"),
                    1
                ));
                ports.insert(pin.clone(), data);
            }
            if let Some(label) = element
                .get_text()
                .and_then(|text| labels.get(text.as_ref()))
            {
                set_text(element, label.clone());
            }
            Ok(())
        })?;
        root.children
            .insert(row_position + (channel - 1) as usize, XMLNode::Element(row));
    }
    Ok(())
}

fn channel_symbol(
    layout: &Value,
    counts: &HashMap<String, Value>,
    ports: &mut HashMap<String, Value>,
    sizing: Option<&SymbolLayout>,
    clearances: &[PinClearance<'_>],
) -> Result<Element> {
    use std::fmt::Write;
    let w = number(&layout["width"])?.max(sizing.and_then(|layout| layout.width).unwrap_or(0.0));
    let pitch = number(&layout["pitch"])?;
    let first_y = number(&layout["first_y"])?;
    let gap = 7.0;
    let mut pins = Vec::new();
    let mut dividers = Vec::new();
    for (side, sections) in layout["sections"]
        .as_object()
        .context("参数化模块缺少端子分组")?
    {
        let left = side == "left";
        let mut y = first_y;
        for section in sections.as_array().context("端子分组应为数组")? {
            if let Some(when) = section.get("when")
                && !matches_parameters(when, counts)?
            {
                continue;
            }
            if let Some(name) = section["when_nonzero"].as_str()
                && count(counts, name)? == 0
            {
                continue;
            }
            let number_from = section["number_from"].as_str();
            let mut labels = Vec::new();
            for pin in array(section, "pins")? {
                let pin = pin.as_str().context("端子应为文本")?;
                if let Some(when) = section["pin_conditions"].get(pin)
                    && !matches_parameters(when, counts)?
                {
                    continue;
                }
                labels.push(pin);
            }
            let groups = if let Some(parameter) = section["parameter"].as_str() {
                let count = count(counts, parameter)?;
                let start = counts
                    .get("channel_start")
                    .and_then(Value::as_i64)
                    .unwrap_or(1);
                let end = count.min(
                    counts
                        .get("channel_end")
                        .and_then(Value::as_i64)
                        .unwrap_or(count),
                );
                let half = start + (end - start + 2).max(0) / 2 - 1;
                let numbers: Vec<_> = match (number_from, section["half"].as_str()) {
                    (Some(name), _) => {
                        let first = self::count(counts, name)?;
                        let next = first.checked_add(count).context("通道编号超出范围")?;
                        (first..next).collect()
                    }
                    (_, Some("upper")) if end >= start => ((half + 1)..=end).collect(),
                    (_, Some("lower")) if end >= start => (start..=half).rev().collect(),
                    (_, Some("upper" | "lower")) => Vec::new(),
                    _ => array(section, "numbers")?
                        .iter()
                        .filter_map(Value::as_i64)
                        .filter(|n| *n <= count)
                        .collect(),
                };
                numbers
                    .iter()
                    .filter(|n| {
                        counts
                            .get("channel_start")
                            .and_then(Value::as_i64)
                            .is_none_or(|start| **n >= start)
                    })
                    .filter(|n| {
                        counts
                            .get("channel_end")
                            .and_then(Value::as_i64)
                            .is_none_or(|end| **n <= end)
                    })
                    .map(|n| {
                        labels
                            .iter()
                            .map(|label| label.replace("{n}", &n.to_string()))
                            .collect()
                    })
                    .collect::<Vec<Vec<String>>>()
            } else {
                vec![labels.iter().map(|label| (*label).to_owned()).collect()]
            };
            if groups.is_empty() {
                continue;
            }
            if y != first_y {
                dividers.push((left, y - (pitch - gap) / 2.0, true));
                y += gap;
            }
            for (index, group) in groups.into_iter().enumerate() {
                if index != 0 && section["separate_channels"] == true {
                    dividers.push((left, y - pitch / 2.0, false));
                }
                for pin in group {
                    if number_from.is_some() {
                        ports
                            .entry(pin.clone())
                            .or_insert_with(|| json!({"id": pin, "name": pin}));
                    }
                    pins.push((left, y, pin));
                    y += pitch;
                }
            }
            for pin in section["trailing"].as_array().into_iter().flatten() {
                pins.push((left, y, pin.as_str().context("端子应为文本")?.to_owned()));
                y += pitch;
            }
        }
    }
    if sizing.is_some_and(|layout| !layout.pin_spacing.is_empty()) || !clearances.is_empty() {
        let manual = sizing.map(|layout| &layout.pin_spacing);
        let gaps: HashMap<_, _> = clearances
            .iter()
            .map(|&(before, after, gap)| (after, (before, gap)))
            .collect();
        let mut positions: HashMap<String, f32> = HashMap::new();
        let mut movements: [Vec<(f32, f32)>; 2] = [Vec::new(), Vec::new()];
        for (left, y, pin) in &mut pins {
            let rows = &mut movements[usize::from(*left)];
            let minimum = manual.and_then(|values| values.get(pin));
            let mut position = *y;
            if let Some(&(old, new)) = rows.last() {
                position = (*y + new - old).max(new + minimum.copied().unwrap_or(0.0));
            } else {
                ensure!(minimum.is_none(), "{pin} 前没有同侧管脚可调整间距");
            }
            if let Some(&(before, gap)) = gaps.get(pin.as_str()) {
                let previous = positions
                    .get(before)
                    .with_context(|| format!("重排端子 {before}、{pin} 的顺序不一致"))?;
                position = position.max(previous + gap);
            }
            positions.insert(pin.clone(), position);
            rows.push((*y, position));
            *y = position;
        }
        ensure!(
            manual.is_none_or(|values| values.keys().all(|pin| positions.contains_key(pin))),
            "layout.pin_spacing 引用了不存在的管脚"
        );
        for (left, y, _) in &mut dividers {
            if let Some([first, last]) = movements[usize::from(*left)]
                .windows(2)
                .find(|pair| (pair[0].0..=pair[1].0).contains(y))
            {
                *y = first.1 + (last.1 - first.1) * (*y - first.0) / (last.0 - first.0);
            }
        }
    }
    let h = (pins
        .iter()
        .map(|(_, y, _)| *y)
        .reduce(f32::max)
        .context("模块图形缺少端子")?
        + 6.0)
        .max(sizing.and_then(|layout| layout.height).unwrap_or(0.0));
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}"><rect x="17" y="1" width="{}" height="{}" rx="5" fill="#f2f7fa" stroke="#6a879b"/>"##,
        w - 34.0,
        h - 2.0
    );
    let mid = w / 2.0;
    write!(
        svg,
        r##"<line x1="{mid}" y1="5" x2="{mid}" y2="{}" stroke="#c7d7e1" stroke-width=".6"/>"##,
        h - 5.0
    )?;
    for (left, y, section) in dividers {
        let (x1, x2) = if left { (18.0, mid) } else { (mid, w - 18.0) };
        let (ink, width) = if section {
            ("#a9bdca", ".85")
        } else {
            ("#d4e1e9", ".55")
        };
        write!(
            svg,
            r#"<line x1="{x1}" y1="{y}" x2="{x2}" y2="{y}" stroke="{ink}" stroke-width="{width}"/>"#
        )?;
    }
    for (left, y, pin) in pins {
        ensure!(is_pin(&pin), "无效的参数化端子 {pin}");
        let (x, edge, tx, side, align) = if left {
            (2.0, 17.0, 24.0, "left", "start")
        } else {
            (w - 2.0, w - 17.0, w - 24.0, "right", "end")
        };
        write!(
            svg,
            r##"<line x1="{x}" y1="{y}" x2="{edge}" y2="{y}" stroke="#6a879b" stroke-width=".8"/><circle cx="{x}" cy="{y}" r="1.65" fill="#fff" stroke="#285b7d" stroke-width=".7" data-port="{pin}" data-side="{side}"/><text x="{tx}" y="{}" text-anchor="{align}" font-size="8.8">{pin}</text>"##,
            y + 2.65
        )?;
    }
    svg.push_str("</svg>");
    Ok(Element::parse(svg.as_bytes())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_prefixes_are_unique_across_template_families() -> Result<()> {
        let mut owners = HashMap::new();
        let mut register = |family: &str, public: &Value| -> Result<()> {
            let prefix = string(public, "reference_prefix")?;
            assert!(
                !prefix.is_empty() && prefix.bytes().all(|letter| letter.is_ascii_uppercase()),
                "{family} has an invalid prefix {prefix}"
            );
            let owner = owners
                .entry(prefix.to_owned())
                .or_insert_with(|| family.to_owned());
            assert_eq!(owner, family, "reference prefix {prefix}");
            Ok(())
        };
        for identity in identities() {
            let template = load(&identity, None, None, "#1C5C94")?;
            let family = string(&template.public, "id")?;
            register(family, &template.public)?;
            for (name, spec) in template.public["parameters"]
                .as_object()
                .into_iter()
                .flatten()
            {
                let Some(prefixes) = spec["reference_prefixes"].as_object() else {
                    continue;
                };
                for choice in array(spec, "choices")? {
                    let expected = prefixes
                        .get(choice.as_str().context("模板参数选项应为文本")?)
                        .context("模板参数选项缺少位号前缀")?;
                    let selected =
                        load(&identity, None, Some(&json!({(name): choice})), "#1C5C94")?;
                    assert_eq!(
                        &selected.public["reference_prefix"], expected,
                        "{identity} {choice}"
                    );
                    register(family, &selected.public)?;
                }
            }
        }
        Ok(())
    }

    #[test]
    fn mounted_resistor_preserves_body_and_exposes_terminal_leads() -> Result<()> {
        let template = load("电阻@1", None, None, "#1c5c94")?;
        let mounted = template.mounted_symbol(|_| true)?;
        assert_eq!(
            mounted.terminal_leads,
            [[(5.0, 22.0), (34.0, 22.0)], [(99.0, 22.0), (70.0, 22.0)]]
        );
        assert!(mounted.svg.contains("<rect"));
        assert!(!mounted.svg.contains("<line"));
        assert!(!mounted.svg.contains("data-port"));
        let Asset::Symbol(standalone) = template.asset else {
            unreachable!()
        };
        assert!(standalone.contains("data-port") && standalone.contains("<line"));
        Ok(())
    }

    #[test]
    fn connected_terminals_are_extracted_for_polarized_and_rotated_symbols() -> Result<()> {
        for (model, parameters) in [
            ("保险丝@1", None),
            ("电感@1", None),
            ("二极管@1", None),
            ("二极管@1", Some(json!({"kind":"led"}))),
            ("电容@1", Some(json!({"polarized":true}))),
            ("按钮@1", Some(json!({"contact":"NC"}))),
        ] {
            let mut template = load(model, None, parameters.as_ref(), "#1c5c94")?;
            template.rotate(90);
            assert!(template.has_component_terminals());
            let artwork = template.mounted_symbol(|_| true)?;
            assert_eq!(artwork.terminal_leads.len(), 2, "{model}");
            assert!(
                artwork.terminal_leads.iter().all(|[a, b]| a.0 == b.0),
                "{model}"
            );
            for anchor in &template.anchors {
                assert!(
                    artwork
                        .terminal_leads
                        .iter()
                        .flatten()
                        .any(|&(x, y)| (x, y) == (anchor.x, anchor.y)),
                    "{model}"
                );
            }
            let first = &template.anchors[0].pin;
            let partial = template.mounted_symbol(|pin| pin == first)?;
            assert_eq!(partial.terminal_leads.len(), 1, "{model}");
            assert!(partial.svg.contains("data-port"), "{model}");
        }
        Ok(())
    }

    #[test]
    fn static_symbol_variants_keep_the_old_names_and_terminals() -> Result<()> {
        for (name, legacy, parameters, expected) in [
            ("按钮", "常闭按钮", json!({"contact": "NC"}), ["COM", "NC"]),
            ("电阻", "功率电阻", json!({"kind": "power"}), ["1", "2"]),
            ("电容", "极性电容", json!({"polarized": true}), ["+", "-"]),
            ("二极管", "发光二极管", json!({"kind": "led"}), ["A", "K"]),
        ] {
            let current = load(name, None, Some(&parameters), "#1C5C94")?;
            let old = load(&format!("{legacy}@1"), None, None, "#1C5C94")?;
            let default = load(name, None, None, "#1C5C94")?;
            assert_eq!(current.public["name"], legacy);
            assert_eq!(old.public, current.public);
            let terminals: Vec<_> = current
                .anchors
                .iter()
                .map(|anchor| anchor.pin.as_str())
                .collect();
            assert_eq!(terminals, expected);
            let (Asset::Symbol(default_svg), Asset::Symbol(variant_svg)) =
                (default.asset, current.asset)
            else {
                bail!("配件变体应使用符号");
            };
            assert_ne!(default_svg, variant_svg);
        }
        Ok(())
    }

    #[test]
    fn acquisition_wiring_uses_the_configured_pin_ids_and_order() -> Result<()> {
        for (mode, wiring, first, expected) in [
            (
                "resistance",
                "differential",
                1,
                vec!["R1+", "R1-", "R2+", "R2-"],
            ),
            ("resistance", "common", 0, vec!["COM", "R0", "R1"]),
            ("voltage", "common", 0, vec!["COM", "V0", "V1"]),
            (
                "current",
                "differential",
                0,
                vec!["I0+", "I0-", "I1+", "I1-"],
            ),
            (
                "voltage_current",
                "common",
                0,
                vec!["COM", "V0", "I0", "V1", "I1"],
            ),
            (
                "legacy",
                "differential",
                1,
                vec!["A1+", "A1-", "A2+", "A2-"],
            ),
        ] {
            let parameters = json!({
                "mode": mode, "wiring": wiring, "first_channel": first, "channels": 2
            });
            let template = load("中盛电压采集模块@2", None, Some(&parameters), "#1C5C94")?;
            let expected: Vec<_> = ["DC+", "DC-", "A/H", "B/L", "PE"]
                .into_iter()
                .chain(expected)
                .collect();
            let pins: Vec<_> = template
                .anchors
                .iter()
                .map(|anchor| anchor.pin.as_str())
                .collect();
            assert_eq!(pins, expected, "{parameters}");
            let ports: Vec<_> = expected
                .into_iter()
                .map(|pin| json!({"id": pin, "name": pin}))
                .collect();
            assert_eq!(template.public["ports"], json!(ports));
        }
        Ok(())
    }

    #[test]
    fn zhongsheng_relay_caption_matches_its_enabled_channels() -> Result<()> {
        let name = "中盛继电器模块@1";
        let color = "#1C5C94";
        for (inputs, outputs, caption) in [
            (0, 16, "16 出"),
            (16, 0, "16 入"),
            (1, 16, "1 入 / 16 出"),
            (16, 16, "16 入 / 16 出"),
        ] {
            let parameters = json!({"inputs": inputs, "outputs": outputs});
            let part = load(name, None, Some(&parameters), color)?;
            let pins: HashSet<_> = part
                .anchors
                .iter()
                .map(|anchor| anchor.pin.as_str())
                .collect();
            assert_eq!(part.public["model"], caption);
            assert_eq!(pins.contains("COM"), inputs > 0);
            assert_eq!(
                pins.iter().filter(|pin| pin.starts_with('X')).count(),
                inputs
            );
            assert_eq!(
                pins.iter().filter(|pin| pin.starts_with("NO")).count(),
                outputs
            );
        }
        let invalid = json!({"inputs": 0, "outputs": 0});
        assert!(load(name, None, Some(&invalid), color).is_err());
        Ok(())
    }

    #[test]
    fn zhongsheng_relay_supports_64_channels_and_optional_nc() -> Result<()> {
        for has_nc in [false, true] {
            let parameters = json!({"inputs": 64, "outputs": 64, "has_nc": has_nc});
            let part = load("中盛继电器模块@1", None, Some(&parameters), "#1C5C94")?;
            let pins: HashSet<_> = part
                .anchors
                .iter()
                .map(|anchor| anchor.pin.as_str())
                .collect();
            for n in 1..=64 {
                assert!(pins.contains(format!("X{n}").as_str()));
                assert!(pins.contains(format!("NO{n}").as_str()));
                assert!(pins.contains(format!("COM{n}").as_str()));
                assert_eq!(pins.contains(format!("NC{n}").as_str()), has_nc);
            }
        }
        assert!(
            load(
                "中盛继电器模块@1",
                None,
                Some(&json!({"outputs": 65})),
                "#1C5C94"
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn zhongsheng_channel_range_retains_original_numbers() -> Result<()> {
        let parameters = json!({"inputs": 0, "outputs": 64, "has_nc": false, "channel_start": 17, "channel_end": 32});
        let part = load("中盛继电器模块@1", None, Some(&parameters), "#1C5C94")?;
        let pins: HashSet<_> = part
            .anchors
            .iter()
            .map(|anchor| anchor.pin.as_str())
            .collect();
        assert!(pins.contains("NO17") && pins.contains("COM32"));
        assert!(!pins.contains("NO16") && !pins.contains("NO33"));
        for parameters in [
            json!({"inputs": 1, "outputs": 0, "channel_start": 2}),
            json!({"inputs": 1, "outputs": 1, "channel_end": 2}),
            json!({"inputs": 0, "outputs": 64, "channel_start": 33, "channel_end": 32}),
        ] {
            assert!(
                load("中盛继电器模块@1", None, Some(&parameters), "#1C5C94").is_err(),
                "{parameters}"
            );
        }
        let through_end = load(
            "中盛继电器模块@1",
            None,
            Some(&json!({"inputs": 1, "outputs": 4, "channel_start": 3})),
            "#1C5C94",
        )?;
        let pins: HashSet<_> = through_end
            .anchors
            .iter()
            .map(|anchor| anchor.pin.as_str())
            .collect();
        assert!(pins.contains("NO3") && pins.contains("NO4"));
        assert!(!pins.contains("X1") && !pins.contains("NO2"));
        Ok(())
    }

    #[test]
    fn relay_segment_balances_outputs_on_both_sides() -> Result<()> {
        for (start, end) in [(1, 32), (33, 64)] {
            let params = json!({"inputs": 0, "outputs": 64, "has_nc": false, "channel_start": start, "channel_end": end});
            let part = load("中盛继电器模块@1", None, Some(&params), "#1C5C94")?;
            for side in [Side::Left, Side::Right] {
                assert_eq!(
                    part.anchors
                        .iter()
                        .filter(|anchor| anchor.side == side && anchor.pin.starts_with("NO"))
                        .count(),
                    16
                );
            }
        }
        Ok(())
    }

    #[test]
    fn usb_hub_supports_active_passive_and_port_counts() -> Result<()> {
        for ports in [1, 4, 16] {
            for power in ["有源", "无源"] {
                let params = json!({"ports": ports, "power": power});
                let hub = load("USB-HUB@1", None, Some(&params), "#1C5C94")?;
                let pins: HashSet<_> = hub
                    .anchors
                    .iter()
                    .map(|anchor| anchor.pin.as_str())
                    .collect();
                assert!(pins.contains("UP"));
                assert_eq!(pins.contains("PWR"), power == "有源");
                assert_eq!(
                    pins.iter().filter(|pin| pin.starts_with("USB")).count(),
                    ports
                );
                assert!(pins.contains(format!("USB{ports}").as_str()));
                assert_eq!(hub.public["model"], format!("{ports} 口 · {power}"));
            }
        }
        for params in [
            json!({"ports": 0}),
            json!({"ports": 17}),
            json!({"power": "未知"}),
        ] {
            assert!(load("USB-HUB@1", None, Some(&params), "#1C5C94").is_err());
        }
        Ok(())
    }

    #[test]
    fn intermediate_relay_selects_the_contact_form_and_accepts_the_old_name() -> Result<()> {
        let name = "中间继电器@1";
        let color = "#1C5C94";
        for channels in 1..=9 {
            for has_nc in [true, false] {
                let parameters = json!({"channels": channels, "has_nc": has_nc});
                let template = load(name, None, Some(&parameters), color)?;
                let mut pins = HashSet::from(["COIL-A".to_owned(), "COIL-B".to_owned()]);
                for group in 1..=channels {
                    if has_nc {
                        pins.extend([
                            format!("COM{group}"),
                            format!("NO{group}"),
                            format!("NC{group}"),
                        ]);
                    } else {
                        pins.extend([format!("NO{group}-A"), format!("NO{group}-B")]);
                    }
                }
                let actual = template
                    .anchors
                    .into_iter()
                    .map(|anchor| anchor.pin)
                    .collect();
                assert_eq!(pins, actual, "{channels} contact groups, has_nc={has_nc}");
            }
        }
        let legacy = load("中间继电器-双常开@1", None, None, color)?;
        let current = load(name, None, Some(&json!({"has_nc": false})), color)?;
        assert_eq!(legacy.public, current.public);
        assert_eq!(current.public["model"], "2NO");
        assert!(load(name, None, Some(&json!({"has_nc": "false"})), color).is_err());
        Ok(())
    }

    #[test]
    fn serial_converter_selects_only_the_requested_ports() -> Result<()> {
        let interfaces: [(&str, &[&str]); 5] = [
            ("USB", &[""]),
            ("RS232", &["-TXD", "-RXD", "-GND"]),
            ("RS422", &["-TX+", "-TX-", "-RX+", "-RX-"]),
            ("RS485", &["-A", "-B"]),
            ("TTL", &["-TXD", "-RXD", "-GND"]),
        ];
        for (left, left_pins) in interfaces {
            for (right, right_pins) in interfaces {
                let parameters = json!({"left": left, "right": right});
                let result = load("串口转换器@1", None, Some(&parameters), "#1C5C94");
                if left == right {
                    assert!(result.is_err(), "{left} / {right}");
                    continue;
                }
                let template = result?;
                assert_eq!(template.public["model"], format!("{left} 转 {right}"));
                for (side, prefix, interface, pins) in [
                    (Side::Left, "L", left, left_pins),
                    (Side::Right, "R", right, right_pins),
                ] {
                    let actual: Vec<_> = template
                        .anchors
                        .iter()
                        .filter(|anchor| anchor.side == side)
                        .map(|anchor| anchor.pin.as_str())
                        .collect();
                    let expected: Vec<_> = pins
                        .iter()
                        .map(|pin| format!("{prefix}-{interface}{pin}"))
                        .collect();
                    assert_eq!(actual, expected, "{left} / {right}");
                }
            }
        }
        Ok(())
    }
}
