//! Native GPUI Chart engine (`bar`, `line`, `area`, `pie`, `doughnut`) powered
//! by built-in `gpui_kit::component::chart::{BarChart, LineChart, AreaChart, PieChart}`.
//!
//! Includes YAML/JSON spec parsing, WCAG luminance contrast labels, interactive
//! toggleable percentage legend, session-verified Edit/Delete widget actions,
//! and a built-in `ChartMarkdownPlugin` (`MarkdownPlugin`) for `TextView::markdown`.

use crate::editor::hscroll::{
    DEFAULT_HORIZONTAL_FADE_WIDTH_PX, handle_gated_horizontal_wheel, horizontal_fade_overlay,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::chart::{AreaChart, BarChart, LineChart, PieChart};
use gpui_kit::component::text::{MarkdownNode, MarkdownParseContext, MarkdownPlugin, markdown_ast};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, EventEmitter, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollEvent, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, rgb,
};
use serde_yaml::Value;
use std::ops::Range;

/// Default 7-color chart palette matching `chartModel.ts`.
pub const CHART_COLORS: &[&str] = &[
    "#4f8ef7", "#f59e0b", "#10b981", "#ec4899", "#8b5cf6", "#06b6d4", "#ef4444",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind {
    Bar,
    Line,
    Area,
    Pie,
    Doughnut,
}

impl ChartKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Line => "line",
            Self::Area => "area",
            Self::Pie => "pie",
            Self::Doughnut => "doughnut",
        }
    }

    pub fn is_pie(self) -> bool {
        matches!(self, Self::Pie | Self::Doughnut)
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bar" => Some(Self::Bar),
            "line" => Some(Self::Line),
            "area" => Some(Self::Area),
            "pie" => Some(Self::Pie),
            "doughnut" | "donut" => Some(Self::Doughnut),
            _ => None,
        }
    }
}

impl std::str::FromStr for ChartKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s).ok_or_else(|| format!("Unsupported chart type '{s}'."))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartSeries {
    pub label: String,
    pub values: Vec<f64>,
    pub color: String,
    pub slice_colors: Vec<String>,
    pub fill: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartSpec {
    pub kind: ChartKind,
    pub title: Option<String>,
    pub show_legend: bool,
    pub show_percentages: bool,
    pub labels: Vec<String>,
    pub series: Vec<ChartSeries>,
}

/// Parse a YAML or JSON `chart` fenced block body into a validated `ChartSpec`.
pub fn parse_chart_spec(source: &str) -> Result<ChartSpec, String> {
    let parsed: Value = serde_yaml::from_str(source).map_err(|err| err.to_string())?;
    let map = parsed
        .as_mapping()
        .ok_or_else(|| "Chart source must define a configuration object.".to_string())?;

    let raw_type = map
        .get(Value::String("type".into()))
        .and_then(Value::as_str)
        .unwrap_or("bar");
    let mut kind = ChartKind::parse(raw_type)
        .ok_or_else(|| format!("Unsupported chart type '{raw_type}'."))?;

    let data = map
        .get(Value::String("data".into()))
        .and_then(Value::as_mapping);
    let raw_labels: Vec<String> = data
        .and_then(|d| d.get(Value::String("labels".into())))
        .and_then(Value::as_sequence)
        .map(|seq| {
            seq.iter()
                .map(yaml_scalar_to_string)
                .collect::<Vec<String>>()
        })
        .unwrap_or_default();

    let raw_datasets = data
        .and_then(|d| d.get(Value::String("datasets".into())))
        .and_then(Value::as_sequence)
        .cloned()
        .unwrap_or_default();

    let max_len = raw_datasets
        .iter()
        .filter_map(|ds| {
            ds.as_mapping()?
                .get(Value::String("data".into()))?
                .as_sequence()
                .map(Vec::len)
        })
        .max()
        .unwrap_or(0)
        .max(raw_labels.len())
        .max(1);

    let labels: Vec<String> = (0..max_len)
        .map(|idx| {
            raw_labels
                .get(idx)
                .cloned()
                .unwrap_or_else(|| format!("Item {}", idx + 1))
        })
        .collect();

    let mut series = Vec::new();
    for (ds_idx, ds_val) in raw_datasets.iter().enumerate() {
        let Some(ds) = ds_val.as_mapping() else {
            continue;
        };
        let label = ds
            .get(Value::String("label".into()))
            .map(yaml_scalar_to_string)
            .unwrap_or_else(|| format!("Series {}", ds_idx + 1));

        let values: Vec<f64> = ds
            .get(Value::String("data".into()))
            .and_then(Value::as_sequence)
            .map(|seq| {
                (0..max_len)
                    .map(|idx| seq.get(idx).and_then(yaml_number).unwrap_or(0.0))
                    .collect()
            })
            .unwrap_or_else(|| vec![0.0; max_len]);

        let fill = ds
            .get(Value::String("fill".into()))
            .is_some_and(|v| !matches!(v, Value::Bool(false) | Value::Null));
        if kind == ChartKind::Line && fill {
            kind = ChartKind::Area;
        }

        let fallback_series_color = CHART_COLORS[ds_idx % CHART_COLORS.len()].to_string();
        let color = extract_color(
            ds.get(Value::String("borderColor".into()))
                .or_else(|| ds.get(Value::String("backgroundColor".into()))),
            0,
            &fallback_series_color,
        );
        let bg = ds.get(Value::String("backgroundColor".into()));
        let slice_colors = (0..max_len)
            .map(|row| extract_color(bg, row, CHART_COLORS[row % CHART_COLORS.len()]))
            .collect();

        series.push(ChartSeries {
            label,
            values,
            color,
            slice_colors,
            fill: fill || kind == ChartKind::Area,
        });
    }

    if series.is_empty() {
        series.push(ChartSeries {
            label: "Series 1".into(),
            values: vec![0.0; labels.len()],
            color: CHART_COLORS[0].into(),
            slice_colors: (0..labels.len())
                .map(|i| CHART_COLORS[i % CHART_COLORS.len()].into())
                .collect(),
            fill: kind == ChartKind::Area,
        });
    }

    let options = map
        .get(Value::String("options".into()))
        .and_then(Value::as_mapping);
    let plugins = options
        .and_then(|o| o.get(Value::String("plugins".into())))
        .and_then(Value::as_mapping);

    let title = plugins
        .and_then(|p| p.get(Value::String("title".into())))
        .and_then(Value::as_mapping)
        .and_then(|t| {
            let display = t
                .get(Value::String("display".into()))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let text = t
                .get(Value::String("text".into()))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if display {
                text.map(str::to_string)
            } else {
                None
            }
        });

    let show_legend = plugins
        .and_then(|p| p.get(Value::String("legend".into())))
        .and_then(Value::as_mapping)
        .and_then(|l| l.get(Value::String("display".into())))
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let show_percentages = map
        .get(Value::String("collectives".into()))
        .and_then(Value::as_mapping)
        .and_then(|c| c.get(Value::String("showPercentages".into())))
        .and_then(Value::as_bool)
        .unwrap_or(true);

    Ok(ChartSpec {
        kind,
        title,
        show_legend,
        show_percentages,
        labels,
        series,
    })
}

/// Serialize a `ChartSpec` back to clean YAML.
pub fn serialize_chart_spec(spec: &ChartSpec) -> String {
    let mut out = String::new();
    let emit_type = if spec.kind == ChartKind::Area {
        "line"
    } else {
        spec.kind.as_str()
    };
    out.push_str(&format!("type: {emit_type}\n"));
    out.push_str("data:\n");
    out.push_str("  labels:\n");
    for label in &spec.labels {
        out.push_str(&format!("    - {}\n", yaml_quote(label)));
    }
    out.push_str("  datasets:\n");
    for s in &spec.series {
        out.push_str(&format!("    - label: {}\n", yaml_quote(&s.label)));
        let vals = s
            .values
            .iter()
            .map(|v| format_number(*v))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("      data: [{vals}]\n"));
        if spec.kind == ChartKind::Bar || spec.kind.is_pie() {
            let cols = s
                .slice_colors
                .iter()
                .map(|c| yaml_quote(c))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!("      backgroundColor: [{cols}]\n"));
        } else {
            out.push_str(&format!("      borderColor: {}\n", yaml_quote(&s.color)));
            out.push_str(&format!(
                "      fill: {}\n",
                if spec.kind == ChartKind::Area || s.fill {
                    "true"
                } else {
                    "false"
                }
            ));
        }
    }
    out.push_str("options:\n  plugins:\n");
    if let Some(title) = &spec.title {
        out.push_str(&format!(
            "    title:\n      display: true\n      text: {}\n",
            yaml_quote(title)
        ));
    }
    out.push_str(&format!(
        "    legend:\n      display: {}\n",
        if spec.show_legend { "true" } else { "false" }
    ));
    out.push_str(&format!(
        "collectives:\n  showPercentages: {}\n",
        if spec.show_percentages {
            "true"
        } else {
            "false"
        }
    ));
    out
}

/// Compute pie/doughnut percentage shares for visible positive finite values (`pieShares` parity).
pub fn pie_shares(values: &[f64], visible: &[bool]) -> Vec<f64> {
    let total: f64 = values
        .iter()
        .enumerate()
        .filter(|&(i, v)| *visible.get(i).unwrap_or(&true) && v.is_finite() && *v > 0.0)
        .map(|(_, v)| *v)
        .sum();
    values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            if total > 0.0 && *visible.get(i).unwrap_or(&true) && v.is_finite() && *v > 0.0 {
                (*v / total) * 100.0
            } else {
                0.0
            }
        })
        .collect()
}

pub fn format_percentage(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if (rounded.fract()).abs() < 1e-6 {
        format!("{}%", rounded as i64)
    } else {
        format!("{rounded:.1}%")
    }
}

/// Parse `#RRGGBB` / `#RGB` color into GPUI `Hsla`, falling back to `CHART_COLORS[0]`.
pub fn parse_hex_hsla(input: &str) -> Hsla {
    let hex = input.trim().trim_start_matches('#');
    let value = if hex.len() == 6 {
        u32::from_str_radix(hex, 16).ok()
    } else if hex.len() == 3 {
        let chars: Vec<char> = hex.chars().collect();
        let expanded = format!("{0}{0}{1}{1}{2}{2}", chars[0], chars[1], chars[2]);
        u32::from_str_radix(&expanded, 16).ok()
    } else {
        None
    };
    rgb(value.unwrap_or(0x4f8ef7)).into()
}

/// WCAG relative luminance contrast test (`> 0.179` -> dark text `#000000`, else `#ffffff`).
pub fn wcag_prefers_dark_text(hex: &str) -> bool {
    let hex = hex.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return false;
    }
    let Ok(v) = u32::from_str_radix(hex, 16) else {
        return false;
    };
    let linear = |channel: u32| -> f64 {
        let c = (channel as f64) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum = 0.2126 * linear((v >> 16) & 0xff)
        + 0.7152 * linear((v >> 8) & 0xff)
        + 0.0722 * linear(v & 0xff);
    lum > 0.179
}

fn yaml_scalar_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn yaml_number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        Value::Mapping(m) => m.get(Value::String("value".into())).and_then(yaml_number),
        _ => None,
    }
}

fn extract_color(val: Option<&Value>, index: usize, fallback: &str) -> String {
    match val {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Sequence(seq)) if !seq.is_empty() => seq[index % seq.len()]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| fallback.to_string()),
        _ => fallback.to_string(),
    }
}

fn yaml_quote(s: &str) -> String {
    if s.is_empty()
        || s.contains([':', '#', '[', ']', '{', '}', ',', '"', '\'', '\n'])
        || s.starts_with(' ')
        || s.ends_with(' ')
    {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        s.to_string()
    }
}

fn format_number(v: f64) -> String {
    if v.fract().abs() < 1e-9 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

// ---------------------------------------------------------------------------
// Built-in GPUI Chart Rendering (`BarChart`, `LineChart`, `AreaChart`, `PieChart`)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct ChartDatum {
    label: SharedString,
    values: Vec<f64>,
    color: Hsla,
}

/// Layout policy computed for Cartesian charts (`Bar`, `Line`, `Area`) to prevent
/// x-axis label overlap and enable horizontal scrolling for wide charts (`TASK-173`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartAxisLayout {
    /// Whether to draw X / band-axis tick labels below the plot.
    pub show_x_axis_labels: bool,
    /// Stride passed to `tick_margin` when x-axis labels are shown.
    pub tick_margin: usize,
    /// Whether the plot should sit inside a horizontally scrollable viewport.
    pub horizontal_scroll: bool,
    /// Minimum plot width (in logical pixels) when `horizontal_scroll` is enabled.
    pub min_plot_width_px: f32,
}

/// Threshold of visible bars/points above which a Cartesian chart enables horizontal scrolling.
const CHART_SCROLL_SLOT_THRESHOLD: usize = 6;
/// Estimated Y-axis gutter width (in logical pixels) added to minimum chart plot width.
const CHART_Y_AXIS_GUTTER_PX: f32 = 64.0;
/// Estimated content width (in logical pixels) above which horizontal scrolling is enabled even
/// for fewer than `CHART_SCROLL_SLOT_THRESHOLD` items (e.g., long category names).
const CHART_SCROLL_WIDTH_THRESHOLD_PX: f32 = 560.0;

/// Compute X-axis label visibility, tick stride, and horizontal scroll width for a chart.
///
/// Rules (`TASK-173`):
/// - Pie / Doughnut charts never use an X-axis or horizontal scroll.
/// - Grouped / multi-series `Bar` charts with `show_legend == true` hide the cluttered per-bar
///   X-axis labels (`show_x_axis_labels = false`) because the bottom legend and hover tooltips
///   identify every bar cleanly without text overlap.
/// - Grouped / multi-series `Bar` charts with `show_legend == false` render one clean category
///   label per group (`tick_margin = visible_series_count`) instead of repeating `label · series`.
/// - Wide charts (`> 6` bars/points or estimated width `> 560px`) become horizontally scrollable
///   with a comfortable minimum width so bars and labels never collide.
pub fn compute_chart_axis_layout(spec: &ChartSpec, visible_series_count: usize) -> ChartAxisLayout {
    if spec.kind.is_pie() {
        return ChartAxisLayout {
            show_x_axis_labels: false,
            tick_margin: 1,
            horizontal_scroll: false,
            min_plot_width_px: 0.0,
        };
    }

    let series_n = visible_series_count.max(1);
    let label_n = spec.labels.len().max(1);
    let max_label_chars = spec
        .labels
        .iter()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0);
    let estimated_label_slot = ((max_label_chars as f32) * 7.0 + 22.0).clamp(56.0, 160.0);

    match spec.kind {
        ChartKind::Bar => {
            let slot_count = label_n * series_n;
            let is_multi_series = series_n > 1;
            let show_x_axis_labels = !(is_multi_series && spec.show_legend);
            let tick_margin = if is_multi_series { series_n } else { 1 };

            let content_width = if !show_x_axis_labels {
                (slot_count as f32) * 52.0 + CHART_Y_AXIS_GUTTER_PX
            } else if is_multi_series {
                let per_bar_w = (slot_count as f32) * 52.0;
                let per_group_label_w = (label_n as f32) * estimated_label_slot;
                per_bar_w.max(per_group_label_w) + CHART_Y_AXIS_GUTTER_PX
            } else {
                (slot_count as f32) * estimated_label_slot + CHART_Y_AXIS_GUTTER_PX
            };

            let horizontal_scroll = slot_count > CHART_SCROLL_SLOT_THRESHOLD
                || content_width > CHART_SCROLL_WIDTH_THRESHOLD_PX;
            ChartAxisLayout {
                show_x_axis_labels,
                tick_margin,
                horizontal_scroll,
                min_plot_width_px: if horizontal_scroll {
                    content_width
                } else {
                    0.0
                },
            }
        }
        ChartKind::Line | ChartKind::Area => {
            let slot_count = label_n;
            let point_width = estimated_label_slot.max(64.0);
            let content_width = (slot_count as f32) * point_width + CHART_Y_AXIS_GUTTER_PX;
            let horizontal_scroll = slot_count > CHART_SCROLL_SLOT_THRESHOLD
                || content_width > CHART_SCROLL_WIDTH_THRESHOLD_PX;
            ChartAxisLayout {
                show_x_axis_labels: true,
                tick_margin: 1,
                horizontal_scroll,
                min_plot_width_px: if horizontal_scroll {
                    content_width
                } else {
                    0.0
                },
            }
        }
        ChartKind::Pie | ChartKind::Doughnut => unreachable!(),
    }
}

/// Render a parsed `ChartSpec` using `gpui-component`'s built-in chart elements.
/// Supports multi-series `Bar`, `Line`, and `Area` charts as well as `Pie` and `Doughnut`.
pub fn render_chart_plot(
    id_seed: usize,
    spec: &ChartSpec,
    slice_visibility: Option<&[bool]>,
    series_visibility: Option<&[bool]>,
) -> AnyElement {
    let visible_series: Vec<(usize, &ChartSeries)> = spec
        .series
        .iter()
        .enumerate()
        .filter(|&(idx, _)| {
            series_visibility
                .and_then(|vis| vis.get(idx).copied())
                .unwrap_or(true)
        })
        .collect();

    if !spec.kind.is_pie() && visible_series.is_empty() {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .child("All series are hidden. Click a legend item below to restore.")
            .into_any_element();
    }

    let axis_layout = compute_chart_axis_layout(spec, visible_series.len());

    let first_series = visible_series
        .first()
        .map(|(_, s)| *s)
        .unwrap_or(&spec.series[0]);
    let data: Vec<ChartDatum> = spec
        .labels
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let values = spec
                .series
                .iter()
                .map(|s| s.values.get(i).copied().unwrap_or(0.0))
                .collect();
            let color = parse_hex_hsla(
                first_series
                    .slice_colors
                    .get(i)
                    .map(String::as_str)
                    .unwrap_or(CHART_COLORS[i % CHART_COLORS.len()]),
            );
            ChartDatum {
                label: SharedString::from(label.clone()),
                values,
                color,
            }
        })
        .collect();

    match spec.kind {
        ChartKind::Bar => {
            if visible_series.len() <= 1 {
                let s_idx = visible_series.first().map(|(i, _)| *i).unwrap_or(0);
                let series_name = first_series.label.clone();
                BarChart::new(data)
                    .id(("collectives-bar", id_seed))
                    .band(|d| d.label.clone())
                    .value(move |d| d.values.get(s_idx).copied().unwrap_or(0.0))
                    .fill(|d, _, _, _| d.color)
                    .label_axis(axis_layout.show_x_axis_labels)
                    .tick_margin(axis_layout.tick_margin)
                    .value_axis(true)
                    .name(series_name)
                    .appear(false)
                    .into_any_element()
            } else {
                #[derive(Clone)]
                struct GroupedBarDatum {
                    band_label: SharedString,
                    tooltip_title: SharedString,
                    value: f64,
                    color: Hsla,
                }
                let series_count = visible_series.len();
                let mut grouped = Vec::with_capacity(spec.labels.len() * series_count);
                let mut seen_labels = std::collections::HashSet::with_capacity(spec.labels.len());
                for (i, label) in spec.labels.iter().enumerate() {
                    // When `show_x_axis_labels` is true (legend hidden), `labeled_items`
                    // with `tick_margin == series_count` labels `(idx + 1) % series_count == 0`
                    // (the last bar of each group). Keep every band key unique so `ScaleBand`
                    // never collapses bars, while only placing the clean category text on the
                    // single labeled bar of each group.
                    let unique_category = if seen_labels.insert(label.clone()) {
                        label.clone()
                    } else {
                        format!("{label} ({})", i + 1)
                    };
                    for (pos, &(_, series)) in visible_series.iter().enumerate() {
                        let color = parse_hex_hsla(&series.color);
                        let band_label =
                            if axis_layout.show_x_axis_labels && pos + 1 == series_count {
                                SharedString::from(unique_category.clone())
                            } else {
                                SharedString::from(format!("{i}:{pos}"))
                            };
                        grouped.push(GroupedBarDatum {
                            band_label,
                            tooltip_title: SharedString::from(format!(
                                "{label} — {}",
                                series.label
                            )),
                            value: series.values.get(i).copied().unwrap_or(0.0),
                            color,
                        });
                    }
                }
                BarChart::new(grouped)
                    .id(("collectives-bar-multi", id_seed))
                    .band(|d| d.band_label.clone())
                    .value(|d| d.value)
                    .fill(|d, _, _, _| d.color)
                    .tooltip_title(|d| d.tooltip_title.clone())
                    .label_axis(axis_layout.show_x_axis_labels)
                    .tick_margin(axis_layout.tick_margin)
                    .value_axis(true)
                    .padding_inner(0.22)
                    .appear(false)
                    .into_any_element()
            }
        }
        ChartKind::Line => {
            if visible_series.len() <= 1 {
                let s_idx = visible_series.first().map(|(i, _)| *i).unwrap_or(0);
                LineChart::new(data)
                    .id(("collectives-line", id_seed))
                    .x(|d| d.label.clone())
                    .y(move |d| d.values.get(s_idx).copied().unwrap_or(0.0))
                    .stroke(parse_hex_hsla(&first_series.color))
                    .name(first_series.label.clone())
                    .x_axis(axis_layout.show_x_axis_labels)
                    .tick_margin(axis_layout.tick_margin)
                    .y_axis(true)
                    .dot()
                    .natural()
                    .appear(false)
                    .into_any_element()
            } else {
                let mut chart = AreaChart::new(data)
                    .id(("collectives-line-multi", id_seed))
                    .x(|d| d.label.clone())
                    .x_axis(axis_layout.show_x_axis_labels)
                    .tick_margin(axis_layout.tick_margin)
                    .y_axis(true)
                    .appear(false);
                for (s_idx, s) in visible_series {
                    let stroke = parse_hex_hsla(&s.color);
                    chart = chart
                        .y(move |d: &ChartDatum| d.values.get(s_idx).copied().unwrap_or(0.0))
                        .stroke(stroke)
                        .fill(gpui_kit::transparent_black())
                        .name(s.label.clone())
                        .natural();
                }
                chart.into_any_element()
            }
        }
        ChartKind::Area => {
            let mut chart = AreaChart::new(data)
                .id(("collectives-area", id_seed))
                .x(|d| d.label.clone())
                .x_axis(axis_layout.show_x_axis_labels)
                .tick_margin(axis_layout.tick_margin)
                .y_axis(true)
                .appear(false);
            for (s_idx, s) in visible_series {
                let stroke = parse_hex_hsla(&s.color);
                chart = chart
                    .y(move |d: &ChartDatum| d.values.get(s_idx).copied().unwrap_or(0.0))
                    .stroke(stroke)
                    .fill(stroke.opacity(0.25))
                    .name(s.label.clone())
                    .natural();
            }
            chart.into_any_element()
        }
        ChartKind::Pie | ChartKind::Doughnut => {
            let visible: Vec<bool> = match slice_visibility {
                Some(vis) => vis.to_vec(),
                None => vec![true; spec.labels.len()],
            };
            let shares = pie_shares(&spec.series[0].values, &visible);
            let show_pct = spec.show_percentages;

            #[derive(Clone)]
            struct PieSlice {
                label: SharedString,
                value: f32,
                share_text: SharedString,
                color: Hsla,
            }

            let slices: Vec<PieSlice> = spec
                .labels
                .iter()
                .enumerate()
                .filter(|&(i, _)| *visible.get(i).unwrap_or(&true))
                .filter_map(|(i, lbl)| {
                    let v = spec.series[0].values.get(i).copied().unwrap_or(0.0);
                    if !v.is_finite() || v <= 0.0 {
                        return None;
                    }
                    let color = parse_hex_hsla(
                        spec.series[0]
                            .slice_colors
                            .get(i)
                            .map(String::as_str)
                            .unwrap_or(CHART_COLORS[i % CHART_COLORS.len()]),
                    );
                    Some(PieSlice {
                        label: SharedString::from(lbl.clone()),
                        value: v as f32,
                        share_text: SharedString::from(format_percentage(
                            shares.get(i).copied().unwrap_or(0.0),
                        )),
                        color,
                    })
                })
                .collect();

            if slices.is_empty() {
                return div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .child("All slices are hidden. Click a legend item below to restore.")
                    .into_any_element();
            }

            let mut pie = PieChart::new(slices)
                .id(("collectives-pie", id_seed))
                .value(|s| s.value)
                .color(|s| s.color)
                .pad_angle(0.02)
                .appear(false);
            if spec.kind == ChartKind::Doughnut {
                pie = pie.inner_radius_ratio(0.58);
            }
            if show_pct {
                pie = pie.label(|s| SharedString::from(format!("{} ({})", s.label, s.share_text)));
            }
            pie.into_any_element()
        }
    }
}

/// Built-in `MarkdownPlugin` so `TextView::markdown` renders ```` ```chart ```` fenced
/// blocks directly using `BarChart`, `LineChart`, `AreaChart`, and `PieChart`!
#[derive(Default, Clone)]
pub struct ChartMarkdownPlugin;

impl ChartMarkdownPlugin {
    pub fn new() -> Self {
        Self
    }
}

#[derive(Clone)]
struct ParsedChartNode {
    result: Result<ChartSpec, String>,
    seed: usize,
}

impl MarkdownPlugin for ChartMarkdownPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "chart"
    }

    fn parse(
        &self,
        node: &markdown_ast::Node,
        cx: &MarkdownParseContext<'_>,
    ) -> Option<MarkdownNode> {
        let markdown_ast::Node::Code(code) = node else {
            return None;
        };
        if !code
            .lang
            .as_deref()
            .is_some_and(|l| l.trim().eq_ignore_ascii_case("chart"))
        {
            return None;
        }
        let seed = node.position().map(|p| p.start.offset).unwrap_or(0);
        let result = parse_chart_spec(&code.value);
        let payload = ParsedChartNode { result, seed };
        Some(
            MarkdownNode::new("chart", payload)
                .text("Chart")
                .markdown(cx.node_source(node).unwrap_or(code.value.as_str())),
        )
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(parsed) = node.data::<ParsedChartNode>() else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        match &parsed.result {
            Ok(spec) => v_flex()
                .w_full()
                .my_3()
                .p_4()
                .rounded_lg()
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .gap_2()
                .children(spec.title.as_ref().map(|title| {
                    div()
                        .text_sm()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(title.clone())
                }))
                .child(div().w_full().h(px(250.0)).child(render_chart_plot(
                    parsed.seed,
                    spec,
                    None,
                    None,
                )))
                .into_any_element(),
            Err(err) => render_chart_error_box(err, cx),
        }
    }
}

pub fn render_chart_error_box(err: &str, cx: &App) -> AnyElement {
    let theme = cx.theme();
    v_flex()
        .w_full()
        .my_3()
        .p_3()
        .rounded_md()
        .border_1()
        .border_color(theme.danger)
        .bg(theme.danger.opacity(0.1))
        .gap_1()
        .child(
            div()
                .text_sm()
                .font_semibold()
                .text_color(theme.danger)
                .child("Chart Config Error:"),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.danger)
                .child(err.to_string()),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Interactive ChartBlockView (with toggleable legend & session-verified Edit/Delete)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum ChartWidgetEvent {
    EditRequested {
        session_key: String,
        block_range: Range<usize>,
        yaml_range: Range<usize>,
        yaml: String,
    },
    DeleteRequested {
        session_key: String,
        block_range: Range<usize>,
    },
}

/// Interactive chart block entity for `EditorView` (`EditRender` & `View`).
pub struct ChartBlockView {
    session_key: String,
    block_range: Range<usize>,
    yaml_range: Range<usize>,
    yaml: String,
    parsed: Result<ChartSpec, String>,
    read_only: bool,
    scroll_handle: ScrollHandle,
    slice_visibility: Vec<bool>,
    series_visibility: Vec<bool>,
}

impl EventEmitter<ChartWidgetEvent> for ChartBlockView {}

impl ChartBlockView {
    pub fn new(
        session_key: String,
        block_range: Range<usize>,
        yaml_range: Range<usize>,
        yaml: String,
        read_only: bool,
    ) -> Self {
        let parsed = parse_chart_spec(&yaml);
        let len = parsed.as_ref().map(|s| s.labels.len()).unwrap_or(0);
        let series_len = parsed.as_ref().map(|s| s.series.len()).unwrap_or(0);
        Self {
            session_key,
            block_range,
            yaml_range,
            yaml,
            parsed,
            read_only,
            scroll_handle: ScrollHandle::new(),
            slice_visibility: vec![true; len],
            series_visibility: vec![true; series_len],
        }
    }

    pub fn matches_state(
        &self,
        session_key: &str,
        block_range: &Range<usize>,
        yaml_range: &Range<usize>,
        yaml: &str,
        read_only: bool,
    ) -> bool {
        self.session_key == session_key
            && self.block_range == *block_range
            && self.yaml_range == *yaml_range
            && self.yaml == yaml
            && self.read_only == read_only
    }

    pub fn sync(
        &mut self,
        session_key: String,
        block_range: Range<usize>,
        yaml_range: Range<usize>,
        yaml: String,
        read_only: bool,
        cx: &mut Context<Self>,
    ) {
        if self.session_key == session_key
            && self.block_range == block_range
            && self.yaml == yaml
            && self.read_only == read_only
        {
            return;
        }
        let yaml_changed = self.yaml != yaml;
        self.session_key = session_key;
        self.block_range = block_range;
        self.yaml_range = yaml_range;
        self.yaml = yaml;
        self.read_only = read_only;
        if yaml_changed {
            self.parsed = parse_chart_spec(&self.yaml);
            let len = self.parsed.as_ref().map(|s| s.labels.len()).unwrap_or(0);
            let series_len = self.parsed.as_ref().map(|s| s.series.len()).unwrap_or(0);
            self.slice_visibility = vec![true; len];
            self.series_visibility = vec![true; series_len];
        }
        cx.notify();
    }
}

impl Render for ChartBlockView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let read_only = self.read_only;
        let seed = self.block_range.start;

        let actions = (!read_only).then(|| {
            h_flex()
                .gap_1()
                .child(
                    Button::new(("chart-edit", seed))
                        .xsmall()
                        .ghost()
                        .label("Edit")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.read_only {
                                cx.emit(ChartWidgetEvent::EditRequested {
                                    session_key: this.session_key.clone(),
                                    block_range: this.block_range.clone(),
                                    yaml_range: this.yaml_range.clone(),
                                    yaml: this.yaml.clone(),
                                });
                            }
                        })),
                )
                .child(
                    Button::new(("chart-delete", seed))
                        .xsmall()
                        .ghost()
                        .label("Delete")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.read_only {
                                cx.emit(ChartWidgetEvent::DeleteRequested {
                                    session_key: this.session_key.clone(),
                                    block_range: this.block_range.clone(),
                                });
                            }
                        })),
                )
        });

        let body = match &self.parsed {
            Ok(spec) => {
                let visible_series_count = spec
                    .series
                    .iter()
                    .enumerate()
                    .filter(|&(idx, _)| self.series_visibility.get(idx).copied().unwrap_or(true))
                    .count();
                let axis_layout = compute_chart_axis_layout(spec, visible_series_count);
                let plot_surface = theme.secondary;
                let plot_inner = render_chart_plot(
                    seed,
                    spec,
                    Some(&self.slice_visibility),
                    Some(&self.series_visibility),
                );
                let plot = if axis_layout.horizontal_scroll {
                    let scroll_handle = self.scroll_handle.clone();
                    div()
                        .relative()
                        .w_full()
                        .h(px(250.0))
                        .child(
                            div()
                                .id(("chart-hscroll", seed))
                                .size_full()
                                .overflow_x_scroll()
                                .restrict_scroll_to_axis()
                                .track_scroll(&self.scroll_handle)
                                .on_scroll(cx.listener(
                                    move |_this, event: &ScrollEvent, window, cx| {
                                        if handle_gated_horizontal_wheel(
                                            &scroll_handle,
                                            event,
                                            window,
                                        ) {
                                            cx.stop_propagation();
                                            cx.notify();
                                        }
                                    },
                                ))
                                .child(
                                    div()
                                        .w_full()
                                        .min_w(px(axis_layout.min_plot_width_px))
                                        .h(px(250.0))
                                        .child(plot_inner),
                                ),
                        )
                        .child(horizontal_fade_overlay(
                            self.scroll_handle.clone(),
                            plot_surface,
                            DEFAULT_HORIZONTAL_FADE_WIDTH_PX,
                            px(0.0),
                        ))
                        .into_any_element()
                } else {
                    div()
                        .w_full()
                        .h(px(250.0))
                        .child(plot_inner)
                        .into_any_element()
                };

                // Interactive toggleable legend: slice percentages for Pie/Doughnut, series toggles for Bar/Line/Area
                let legend = if spec.kind.is_pie() && spec.show_legend {
                    let shares = pie_shares(&spec.series[0].values, &self.slice_visibility);
                    let show_pct = spec.show_percentages;
                    Some(h_flex().flex_wrap().gap_2().mt_2().children(
                        spec.labels.iter().enumerate().map(|(idx, label)| {
                            let visible = *self.slice_visibility.get(idx).unwrap_or(&true);
                            let swatch = parse_hex_hsla(
                                spec.series[0]
                                    .slice_colors
                                    .get(idx)
                                    .map(String::as_str)
                                    .unwrap_or(CHART_COLORS[idx % CHART_COLORS.len()]),
                            );
                            let pct = format_percentage(shares.get(idx).copied().unwrap_or(0.0));
                            let mut btn = h_flex()
                                .id(("chart-legend-item", seed * 100 + idx))
                                .items_center()
                                .gap_1p5()
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .cursor_pointer()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(div().w(px(9.0)).h(px(9.0)).rounded(px(3.0)).bg(swatch))
                                .child(label.clone())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(slot) = this.slice_visibility.get_mut(idx) {
                                        *slot = !*slot;
                                        cx.notify();
                                    }
                                }));
                            if show_pct {
                                btn = btn.child(div().font_semibold().child(pct));
                            }
                            if !visible {
                                btn = btn.opacity(0.45).line_through();
                            }
                            btn
                        }),
                    ))
                } else if !spec.kind.is_pie() && spec.show_legend {
                    Some(h_flex().flex_wrap().gap_2().mt_2().children(
                        spec.series.iter().enumerate().map(|(idx, series)| {
                            let visible = *self.series_visibility.get(idx).unwrap_or(&true);
                            let swatch = parse_hex_hsla(&series.color);
                            let mut btn = h_flex()
                                .id(("chart-series-legend", seed * 100 + idx))
                                .items_center()
                                .gap_1p5()
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .cursor_pointer()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(div().w(px(9.0)).h(px(9.0)).rounded(px(3.0)).bg(swatch))
                                .child(series.label.clone())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(slot) = this.series_visibility.get_mut(idx) {
                                        *slot = !*slot;
                                        cx.notify();
                                    }
                                }));
                            if !visible {
                                btn = btn.opacity(0.45).line_through();
                            }
                            btn
                        }),
                    ))
                } else {
                    None
                };

                v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .child(spec.title.clone().unwrap_or_default()),
                            )
                            .children(actions),
                    )
                    .child(plot)
                    .children(legend)
                    .into_any_element()
            }
            Err(err) => v_flex()
                .w_full()
                .gap_2()
                .child(h_flex().w_full().justify_end().children(actions))
                .child(render_chart_error_box(err, cx))
                .into_any_element(),
        };

        v_flex()
            .w_full()
            .my_3()
            .p_4()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_yaml_and_json_chart_specs() {
        let yaml = r#"
type: pie
data:
  labels: [Alpha, Beta, Gamma]
  datasets:
    - label: Share
      data: [25, 50, 25]
options:
  plugins:
    title:
      display: true
      text: Distribution
collectives:
  showPercentages: true
"#;
        let spec = parse_chart_spec(yaml).unwrap();
        assert_eq!(spec.kind, ChartKind::Pie);
        assert_eq!(spec.title.as_deref(), Some("Distribution"));
        assert_eq!(spec.labels, vec!["Alpha", "Beta", "Gamma"]);
        assert_eq!(spec.series[0].values, vec![25.0, 50.0, 25.0]);

        let json = r#"{"type":"doughnut","data":{"labels":["A","B"],"datasets":[{"data":[1,3]}]}}"#;
        let d = parse_chart_spec(json).unwrap();
        assert_eq!(d.kind, ChartKind::Doughnut);

        let area = parse_chart_spec(
            "type: line\ndata:\n  labels: [A]\n  datasets:\n    - data: [1]\n      fill: true\n",
        )
        .unwrap();
        assert_eq!(area.kind, ChartKind::Area);

        assert!(parse_chart_spec("- just\n- a\n- list").is_err());
    }

    #[test]
    fn computes_pie_shares_and_wcag_contrast() {
        let shares = pie_shares(&[25.0, 50.0, 25.0], &[true, false, true]);
        assert_eq!(shares, vec![50.0, 0.0, 50.0]);
        assert_eq!(format_percentage(33.34), "33.3%");
        assert_eq!(format_percentage(50.0), "50%");

        assert!(wcag_prefers_dark_text("#ffffff"));
        assert!(!wcag_prefers_dark_text("#000000"));
    }

    #[test]
    fn serializes_and_reparses_cleanly() {
        let spec = parse_chart_spec("type: bar\ndata:\n  labels: [A, B]\n  datasets:\n    - label: Sales\n      data: [10, 20]\n").unwrap();
        let yaml = serialize_chart_spec(&spec);
        let reparsed = parse_chart_spec(&yaml).unwrap();
        assert_eq!(reparsed.kind, ChartKind::Bar);
        assert_eq!(reparsed.series[0].values, vec![10.0, 20.0]);
    }

    #[test]
    fn multi_series_bar_with_legend_hides_cluttered_x_labels_and_enables_hscroll() {
        let yaml = r#"
type: bar
data:
  labels: [Empty, 100 files, 500 files, 1000 files, Heavy]
  datasets:
    - label: Idle Avg (MB)
      data: [60, 190, 80, 210, 200]
    - label: Stress Avg (MB)
      data: [62, 205, 84, 218, 210]
    - label: Overall Peak (MB)
      data: [85, 237, 102, 228, 226]
options:
  plugins:
    legend:
      display: true
"#;
        let spec = parse_chart_spec(yaml).unwrap();
        let layout = compute_chart_axis_layout(&spec, spec.series.len());
        assert!(!layout.show_x_axis_labels);
        assert!(layout.horizontal_scroll);
        assert!(layout.min_plot_width_px >= 800.0);
    }

    #[test]
    fn multi_series_bar_without_legend_uses_group_tick_margin() {
        let yaml = r#"
type: bar
data:
  labels: [Q1, Q2, Q3]
  datasets:
    - label: A
      data: [10, 20, 30]
    - label: B
      data: [15, 25, 35]
    - label: C
      data: [12, 22, 32]
options:
  plugins:
    legend:
      display: false
"#;
        let spec = parse_chart_spec(yaml).unwrap();
        let layout = compute_chart_axis_layout(&spec, spec.series.len());
        assert!(layout.show_x_axis_labels);
        assert_eq!(layout.tick_margin, 3);
        assert!(layout.horizontal_scroll);
    }

    #[test]
    fn compact_single_series_bar_and_pie_do_not_scroll_horizontally() {
        let bar = parse_chart_spec(
            "type: bar\ndata:\n  labels: [Q1, Q2, Q3, Q4]\n  datasets:\n    - label: Sales\n      data: [10, 20, 30, 40]\n",
        )
        .unwrap();
        let bar_layout = compute_chart_axis_layout(&bar, 1);
        assert!(bar_layout.show_x_axis_labels);
        assert!(!bar_layout.horizontal_scroll);
        assert_eq!(bar_layout.min_plot_width_px, 0.0);

        let pie = parse_chart_spec(
            "type: pie\ndata:\n  labels: [A, B, C, D, E, F, G, H]\n  datasets:\n    - data: [1, 2, 3, 4, 5, 6, 7, 8]\n",
        )
        .unwrap();
        let pie_layout = compute_chart_axis_layout(&pie, 1);
        assert!(!pie_layout.show_x_axis_labels);
        assert!(!pie_layout.horizontal_scroll);
    }

    #[test]
    fn wide_line_and_long_label_single_bar_enable_horizontal_scroll() {
        let line = parse_chart_spec(
            "type: line\ndata:\n  labels: [Jan, Feb, Mar, Apr, May, Jun, Jul, Aug]\n  datasets:\n    - label: Trend\n      data: [1, 2, 3, 4, 5, 6, 7, 8]\n",
        )
        .unwrap();
        let line_layout = compute_chart_axis_layout(&line, 1);
        assert!(line_layout.show_x_axis_labels);
        assert!(line_layout.horizontal_scroll);
        assert!(line_layout.min_plot_width_px >= 576.0);

        let long_bar = parse_chart_spec(
            "type: bar\ndata:\n  labels: [\"Scenario One Baseline\", \"Scenario Two Stress\", \"Scenario Three Recovery\", \"Scenario Four Peak\", \"Scenario Five Sustained\"]\n  datasets:\n    - label: RAM\n      data: [50, 120, 80, 210, 190]\n",
        )
        .unwrap();
        let long_layout = compute_chart_axis_layout(&long_bar, 1);
        assert!(long_layout.show_x_axis_labels);
        assert!(long_layout.horizontal_scroll);
        assert!(long_layout.min_plot_width_px > 560.0);
    }
}
