use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::chart::{AreaChart, BarChart, LineChart, PieChart};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div, px,
};
use serde_yaml::Value;

use crate::theme::hsla_from_css;

pub const CHART_PREVIEW_DEBOUNCE_MS: u64 = 120;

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
    pub const ALL: [ChartKind; 5] = [
        ChartKind::Bar,
        ChartKind::Line,
        ChartKind::Area,
        ChartKind::Pie,
        ChartKind::Doughnut,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ChartKind::Bar => "bar",
            ChartKind::Line => "line",
            ChartKind::Area => "area",
            ChartKind::Pie => "pie",
            ChartKind::Doughnut => "doughnut",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ChartKind::Bar => "Bar",
            ChartKind::Line => "Line",
            ChartKind::Area => "Area",
            ChartKind::Pie => "Pie",
            ChartKind::Doughnut => "Doughnut",
        }
    }

    pub fn is_pie(self) -> bool {
        matches!(self, ChartKind::Pie | ChartKind::Doughnut)
    }

    pub fn uses_slice_colors(self) -> bool {
        self == ChartKind::Bar || self.is_pie()
    }

    /// True when each data row/slice uses its own color (Pie, Doughnut, or single-series Bar).
    /// Multi-series Bar, Line, and Area charts color by series instead.
    pub fn uses_per_slice_colors(self, series_count: usize) -> bool {
        self.is_pie() || (self == ChartKind::Bar && series_count <= 1)
    }

    pub fn from_wire(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "bar" => Some(ChartKind::Bar),
            "line" => Some(ChartKind::Line),
            "area" => Some(ChartKind::Area),
            "pie" => Some(ChartKind::Pie),
            "doughnut" | "donut" => Some(ChartKind::Doughnut),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartSeriesDraft {
    pub id: String,
    pub name: String,
    pub values: Vec<String>,
    pub color: String,
    pub colors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChartDraft {
    pub kind: ChartKind,
    pub title: String,
    pub legend: bool,
    pub percentages: bool,
    pub labels: Vec<String>,
    pub series: Vec<ChartSeriesDraft>,
}

impl Default for ChartDraft {
    fn default() -> Self {
        Self {
            kind: ChartKind::Bar,
            title: String::new(),
            legend: true,
            percentages: true,
            labels: vec!["Item 1".into(), "Item 2".into(), "Item 3".into()],
            series: vec![ChartSeriesDraft {
                id: "series-0".into(),
                name: "Series 1".into(),
                values: vec!["12".into(), "19".into(), "8".into()],
                color: CHART_COLORS[0].into(),
                colors: vec![
                    CHART_COLORS[0].into(),
                    CHART_COLORS[1].into(),
                    CHART_COLORS[2].into(),
                ],
            }],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartEditorTab {
    Visual,
    Yaml,
}

/// Abbreviate an X-axis tick label safely on Unicode char boundaries so narrow preview axes
/// never collide or overlap neighboring ticks.
pub fn abbreviate_axis_label(label: &str, max_chars: usize) -> String {
    let trimmed = label.trim();
    if max_chars == 0 {
        return String::new();
    }
    let count = trimmed.chars().count();
    if count <= max_chars {
        return trimmed.to_string();
    }
    let keep = max_chars.saturating_sub(1).max(1);
    let mut out: String = trimmed.chars().take(keep).collect();
    out.push('…');
    out
}

fn next_palette_color(current: &str) -> String {
    let idx = CHART_COLORS
        .iter()
        .position(|c| c.eq_ignore_ascii_case(current.trim()))
        .map(|i| (i + 1) % CHART_COLORS.len())
        .unwrap_or(0);
    CHART_COLORS[idx].to_string()
}

pub fn parse_chart_yaml(source: &str) -> Result<Value, String> {
    let parsed: Value = serde_yaml::from_str(source).map_err(|e| format!("Invalid YAML: {e}"))?;
    if !parsed.is_mapping() {
        return Err("Chart source must define a configuration object.".into());
    }
    Ok(parsed)
}

pub fn chart_draft_from_yaml(source: &str) -> Result<ChartDraft, String> {
    let root = parse_chart_yaml(source)?;
    let map = root
        .as_mapping()
        .ok_or_else(|| "Chart source must define a configuration object.".to_string())?;
    let raw_type = map
        .get(Value::String("type".into()))
        .and_then(Value::as_str)
        .unwrap_or("bar");
    let mut kind = ChartKind::from_wire(raw_type)
        .ok_or_else(|| "This chart type can be edited in the YAML tab.".to_string())?;

    let data_map = map
        .get(Value::String("data".into()))
        .and_then(Value::as_mapping);
    let raw_labels = data_map
        .and_then(|d| d.get(Value::String("labels".into())))
        .and_then(Value::as_sequence)
        .cloned()
        .unwrap_or_default();
    let raw_datasets = data_map
        .and_then(|d| d.get(Value::String("datasets".into())))
        .and_then(Value::as_sequence)
        .cloned()
        .unwrap_or_default();

    for ds in &raw_datasets {
        if let Some(ds_map) = ds.as_mapping() {
            if let Some(t) = ds_map
                .get(Value::String("type".into()))
                .and_then(Value::as_str)
                && t != raw_type
            {
                return Err("Use YAML for mixed chart types or object-based data.".into());
            }
            if let Some(seq) = ds_map
                .get(Value::String("data".into()))
                .and_then(Value::as_sequence)
                && seq.iter().any(|v| v.is_mapping())
            {
                return Err("Use YAML for mixed chart types or object-based data.".into());
            }
            if kind == ChartKind::Line
                && let Some(fill) = ds_map.get(Value::String("fill".into()))
                && fill != &Value::Bool(false)
                && !fill.is_null()
            {
                kind = ChartKind::Area;
            }
        }
    }

    let max_ds_len = raw_datasets
        .iter()
        .filter_map(|d| {
            d.as_mapping()?
                .get(Value::String("data".into()))?
                .as_sequence()
        })
        .map(Vec::len)
        .max()
        .unwrap_or(0);
    let row_count = raw_labels.len().max(max_ds_len).max(1);
    let labels: Vec<String> = (0..row_count)
        .map(|i| {
            raw_labels
                .get(i)
                .map(yaml_scalar_to_string)
                .unwrap_or_else(|| format!("Item {}", i + 1))
        })
        .collect();

    let mut series = Vec::new();
    let multi_series = raw_datasets.len() > 1;
    let first_seq_color = raw_datasets.first().and_then(|ds| {
        let m = ds.as_mapping()?;
        let raw = m
            .get(Value::String("borderColor".into()))
            .or_else(|| m.get(Value::String("backgroundColor".into())))?;
        raw.as_sequence()?.first()?.as_str().map(str::to_string)
    });

    if raw_datasets.is_empty() {
        series.push(ChartSeriesDraft {
            id: "series-0".into(),
            name: "Series 1".into(),
            values: vec!["0".into(); row_count],
            color: CHART_COLORS[0].into(),
            colors: (0..row_count)
                .map(|r| CHART_COLORS[r % CHART_COLORS.len()].to_string())
                .collect(),
        });
    } else {
        for (idx, ds) in raw_datasets.iter().enumerate() {
            let fallback = CHART_COLORS[idx % CHART_COLORS.len()].to_string();
            let ds_map = ds.as_mapping();
            let name = ds_map
                .and_then(|m| m.get(Value::String("label".into())))
                .map(yaml_scalar_to_string)
                .unwrap_or_else(|| format!("Series {}", idx + 1));
            let values_seq = ds_map
                .and_then(|m| m.get(Value::String("data".into())))
                .and_then(Value::as_sequence);
            let values = (0..row_count)
                .map(|r| {
                    values_seq
                        .and_then(|s| s.get(r))
                        .map(yaml_scalar_to_string)
                        .unwrap_or_else(|| "0".into())
                })
                .collect();
            let bg_val = ds_map.and_then(|m| m.get(Value::String("backgroundColor".into())));
            let border_val = ds_map.and_then(|m| m.get(Value::String("borderColor".into())));
            let color_source = border_val.or(bg_val);
            let mut color = extract_color(color_source, 0, &fallback);
            // Legacy multi-series Bar YAML sometimes wrote the same slice-color array onto every
            // dataset; give sibling series distinct palette colors automatically.
            if multi_series
                && idx > 0
                && matches!(color_source, Some(Value::Sequence(_)))
                && first_seq_color
                    .as_deref()
                    .is_some_and(|first| first.eq_ignore_ascii_case(&color))
            {
                color = fallback;
            }
            let colors = (0..row_count)
                .map(|r| extract_color(bg_val, r, CHART_COLORS[r % CHART_COLORS.len()]))
                .collect();
            series.push(ChartSeriesDraft {
                id: format!("series-{idx}"),
                name,
                values,
                color,
                colors,
            });
        }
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
        .and_then(|t| t.get(Value::String("text".into())))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let legend = plugins
        .and_then(|p| p.get(Value::String("legend".into())))
        .and_then(Value::as_mapping)
        .and_then(|l| l.get(Value::String("display".into())))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let percentages = map
        .get(Value::String("collectives".into()))
        .and_then(Value::as_mapping)
        .and_then(|c| c.get(Value::String("showPercentages".into())))
        .and_then(Value::as_bool)
        .unwrap_or(true);

    Ok(ChartDraft {
        kind,
        title,
        legend,
        percentages,
        labels,
        series,
    })
}

pub fn validate_chart_draft(draft: &ChartDraft) -> Result<(), String> {
    if draft.labels.is_empty() || draft.series.is_empty() {
        return Err("Add at least one row and one series.".into());
    }
    if draft.labels.iter().any(|l| l.trim().is_empty()) {
        return Err("Enter a label for every row.".into());
    }
    for (s_idx, series) in draft.series.iter().enumerate() {
        for row in 0..draft.labels.len() {
            let raw = series.values.get(row).map(String::as_str).unwrap_or("");
            let val = raw
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| {
                    let sname = if series.name.trim().is_empty() {
                        format!("series {}", s_idx + 1)
                    } else {
                        series.name.clone()
                    };
                    format!("Enter a valid number for {sname}, row {}.", row + 1)
                })?;
            if draft.kind.is_pie() && val < 0.0 {
                return Err("Pie values must be zero or positive.".into());
            }
        }
    }
    Ok(())
}

pub fn serialize_chart_draft(draft: &ChartDraft) -> Result<String, String> {
    validate_chart_draft(draft)?;
    let wire_type = if draft.kind == ChartKind::Area {
        "line"
    } else {
        draft.kind.as_str()
    };
    let per_slice = draft.kind.uses_per_slice_colors(draft.series.len());

    let mut datasets = Vec::with_capacity(draft.series.len());
    for (idx, series) in draft.series.iter().enumerate() {
        let mut ds = serde_yaml::Mapping::new();
        let label = if series.name.trim().is_empty() {
            format!("Series {}", idx + 1)
        } else {
            series.name.trim().to_string()
        };
        ds.insert(Value::String("label".into()), Value::String(label));
        let data: Vec<Value> = (0..draft.labels.len())
            .map(|r| {
                let n = series.values[r].trim().parse::<f64>().unwrap_or(0.0);
                Value::Number(serde_yaml::Number::from(n))
            })
            .collect();
        ds.insert(Value::String("data".into()), Value::Sequence(data));
        if per_slice {
            let cols: Vec<Value> =
                (0..draft.labels.len())
                    .map(|r| {
                        Value::String(
                            series.colors.get(r).cloned().unwrap_or_else(|| {
                                CHART_COLORS[r % CHART_COLORS.len()].to_string()
                            }),
                        )
                    })
                    .collect();
            ds.insert(
                Value::String("backgroundColor".into()),
                Value::Sequence(cols.clone()),
            );
            if draft.kind == ChartKind::Bar {
                ds.insert(Value::String("borderColor".into()), Value::Sequence(cols));
            }
        } else {
            ds.insert(
                Value::String("borderColor".into()),
                Value::String(series.color.clone()),
            );
            ds.insert(
                Value::String("backgroundColor".into()),
                Value::String(series.color.clone()),
            );
            if draft.kind != ChartKind::Bar {
                ds.insert(
                    Value::String("fill".into()),
                    Value::Bool(draft.kind == ChartKind::Area),
                );
            }
        }
        datasets.push(Value::Mapping(ds));
    }

    let mut data_map = serde_yaml::Mapping::new();
    data_map.insert(
        Value::String("labels".into()),
        Value::Sequence(
            draft
                .labels
                .iter()
                .map(|l| Value::String(l.clone()))
                .collect(),
        ),
    );
    data_map.insert(Value::String("datasets".into()), Value::Sequence(datasets));

    let mut title_map = serde_yaml::Mapping::new();
    title_map.insert(
        Value::String("display".into()),
        Value::Bool(!draft.title.trim().is_empty()),
    );
    title_map.insert(
        Value::String("text".into()),
        Value::String(draft.title.trim().to_string()),
    );

    let mut legend_map = serde_yaml::Mapping::new();
    legend_map.insert(Value::String("display".into()), Value::Bool(draft.legend));

    let mut plugins_map = serde_yaml::Mapping::new();
    plugins_map.insert(Value::String("title".into()), Value::Mapping(title_map));
    plugins_map.insert(Value::String("legend".into()), Value::Mapping(legend_map));

    let mut options_map = serde_yaml::Mapping::new();
    options_map.insert(Value::String("plugins".into()), Value::Mapping(plugins_map));

    let mut collectives_map = serde_yaml::Mapping::new();
    collectives_map.insert(
        Value::String("showPercentages".into()),
        Value::Bool(draft.percentages),
    );

    let mut root = serde_yaml::Mapping::new();
    root.insert(
        Value::String("type".into()),
        Value::String(wire_type.into()),
    );
    root.insert(Value::String("data".into()), Value::Mapping(data_map));
    root.insert(Value::String("options".into()), Value::Mapping(options_map));
    root.insert(
        Value::String("collectives".into()),
        Value::Mapping(collectives_map),
    );

    serde_yaml::to_string(&Value::Mapping(root))
        .map_err(|e| format!("Failed to serialize chart YAML: {e}"))
}

pub fn pie_shares(values: &[f64]) -> Vec<f64> {
    let total: f64 = values
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .sum();
    values
        .iter()
        .copied()
        .map(|v| {
            if total > 0.0 && v.is_finite() && v > 0.0 {
                (v / total) * 100.0
            } else {
                0.0
            }
        })
        .collect()
}

fn format_compact_value(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    if v.fract().abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    }
}

fn yaml_scalar_to_string(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        other => serde_yaml::to_string(other)
            .unwrap_or_default()
            .trim()
            .to_string(),
    }
}

fn extract_color(val: Option<&Value>, index: usize, fallback: &str) -> String {
    match val {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Sequence(seq)) if !seq.is_empty() => seq[index % seq.len()]
            .as_str()
            .unwrap_or(fallback)
            .to_string(),
        _ => fallback.to_string(),
    }
}

/// Interactive `ChartEditorDialog` with Visual & YAML tabs, overflow-free sticky live preview,
/// multi-series support, clickable color swatches, and an editable spreadsheet-style data grid.
pub struct ChartEditorDialog {
    initial_source: String,
    pub tab: ChartEditorTab,
    pub draft: ChartDraft,
    pub preview_draft: Option<ChartDraft>,
    pub yaml_source: String,
    pub error: Option<String>,
    _preview_task: Option<Task<()>>,
    title_input: Entity<InputState>,
    yaml_editor: Entity<TextareaState>,
    series_name_inputs: Vec<Entity<InputState>>,
    row_label_inputs: Vec<Entity<InputState>>,
    cell_value_inputs: Vec<Vec<Entity<InputState>>>,
    _grid_subs: Vec<Subscription>,
    focus_handle: FocusHandle,
    on_save: Rc<dyn Fn(String) -> bool>,
    on_close: Rc<dyn Fn(&mut Window, &mut App)>,
    _subs: Vec<Subscription>,
}

impl ChartEditorDialog {
    pub fn new(
        source: String,
        on_save: impl Fn(String) -> bool + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (draft, initial_error, tab) = match chart_draft_from_yaml(&source) {
            Ok(d) => (d, None, ChartEditorTab::Visual),
            Err(err) => (ChartDraft::default(), Some(err), ChartEditorTab::Yaml),
        };
        let preview_draft = if tab == ChartEditorTab::Visual {
            validate_chart_draft(&draft).ok().map(|_| draft.clone())
        } else {
            None
        };

        let title_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Optional chart title…")
                .default_value(draft.title.clone())
        });
        let yaml_editor = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("type: bar\ndata:\n  labels: [A, B]")
                .default_value(source.clone())
        });

        let mut subs = Vec::new();
        subs.push(
            cx.subscribe(&title_input, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.draft.title = input.read(cx).value().to_string();
                    this.schedule_preview(cx);
                }
            }),
        );
        subs.push(
            cx.subscribe(&yaml_editor, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.yaml_source = input.read(cx).value().to_string();
                    this.error = None;
                    this.schedule_preview(cx);
                }
            }),
        );

        let focus_handle = cx.focus_handle();
        let mut dialog = Self {
            initial_source: source.clone(),
            tab,
            draft,
            preview_draft,
            yaml_source: source,
            error: initial_error,
            _preview_task: None,
            title_input,
            yaml_editor,
            series_name_inputs: Vec::new(),
            row_label_inputs: Vec::new(),
            cell_value_inputs: Vec::new(),
            _grid_subs: Vec::new(),
            focus_handle: focus_handle.clone(),
            on_save: Rc::new(on_save),
            on_close: Rc::new(on_close),
            _subs: subs,
        };

        dialog.rebuild_visual_inputs(window, cx);

        if dialog.tab == ChartEditorTab::Yaml {
            dialog.yaml_editor.update(cx, |s, cx| s.focus(window, cx));
        } else {
            focus_handle.focus(window, cx);
        }

        dialog
    }

    fn rebuild_visual_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.series_name_inputs.clear();
        self.row_label_inputs.clear();
        self.cell_value_inputs.clear();
        self._grid_subs.clear();

        for (s_idx, series) in self.draft.series.iter().enumerate() {
            let initial_name = series.name.clone();
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(format!("Series {}", s_idx + 1))
                    .default_value(initial_name)
            });
            let sub = cx.subscribe(&input, move |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(target) = this.draft.series.get_mut(s_idx)
                {
                    target.name = state.read(cx).value().to_string();
                    this.schedule_preview(cx);
                }
            });
            self.series_name_inputs.push(input);
            self._grid_subs.push(sub);
        }

        let row_count = self.draft.labels.len();
        let series_count = self.draft.series.len();

        for row in 0..row_count {
            let initial_label = self.draft.labels[row].clone();
            let label_input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(format!("Row {}", row + 1))
                    .default_value(initial_label)
            });
            let label_sub =
                cx.subscribe(&label_input, move |this, state, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change)
                        && let Some(target) = this.draft.labels.get_mut(row)
                    {
                        *target = state.read(cx).value().to_string();
                        this.schedule_preview(cx);
                    }
                });
            self.row_label_inputs.push(label_input);
            self._grid_subs.push(label_sub);

            let mut row_vals = Vec::with_capacity(series_count);
            for s_idx in 0..series_count {
                let initial_val = self.draft.series[s_idx]
                    .values
                    .get(row)
                    .cloned()
                    .unwrap_or_else(|| "0".into());
                let val_input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder("0")
                        .default_value(initial_val)
                });
                let val_sub =
                    cx.subscribe(&val_input, move |this, state, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Change)
                            && let Some(s) = this.draft.series.get_mut(s_idx)
                        {
                            if row >= s.values.len() {
                                s.values.resize(row + 1, "0".into());
                            }
                            s.values[row] = state.read(cx).value().to_string();
                            this.schedule_preview(cx);
                        }
                    });
                row_vals.push(val_input);
                self._grid_subs.push(val_sub);
            }
            self.cell_value_inputs.push(row_vals);
        }
    }

    fn schedule_preview(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self._preview_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(CHART_PREVIEW_DEBOUNCE_MS))
                .await;
            let _ = this.update(cx, |this, cx| {
                let candidate = match this.tab {
                    ChartEditorTab::Visual => {
                        validate_chart_draft(&this.draft).map(|_| this.draft.clone())
                    }
                    ChartEditorTab::Yaml => {
                        chart_draft_from_yaml(&this.yaml_source).and_then(|d| {
                            validate_chart_draft(&d)?;
                            Ok(d)
                        })
                    }
                };
                match candidate {
                    Ok(valid) => {
                        this.preview_draft = Some(valid);
                        this.error = None;
                    }
                    Err(err) => {
                        this.preview_draft = None;
                        this.error = Some(err);
                    }
                }
                cx.notify();
            });
        }));
    }

    fn switch_tab(&mut self, next: ChartEditorTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab == next {
            return;
        }
        match next {
            ChartEditorTab::Yaml => match serialize_chart_draft(&self.draft) {
                Ok(yaml) => {
                    self.yaml_source = yaml.clone();
                    self.yaml_editor
                        .update(cx, |s, cx| s.set_value(yaml, window, cx));
                    self.tab = ChartEditorTab::Yaml;
                    self.error = None;
                }
                Err(err) => self.error = Some(err),
            },
            ChartEditorTab::Visual => match chart_draft_from_yaml(&self.yaml_source) {
                Ok(d) => {
                    let title = d.title.clone();
                    self.draft = d;
                    self.title_input
                        .update(cx, |s, cx| s.set_value(title, window, cx));
                    self.rebuild_visual_inputs(window, cx);
                    self.tab = ChartEditorTab::Visual;
                    self.error = None;
                }
                Err(err) => self.error = Some(err),
            },
        }
        self.schedule_preview(cx);
    }

    fn discard_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on_close = self.on_close.clone();
        window.defer(cx, move |window, cx| on_close(window, cx));
    }

    fn save_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let serialized = match self.tab {
            ChartEditorTab::Yaml => {
                parse_chart_yaml(&self.yaml_source).map(|_| self.yaml_source.clone())
            }
            ChartEditorTab::Visual => serialize_chart_draft(&self.draft),
        };
        match serialized {
            Ok(next_yaml) => {
                if next_yaml != self.initial_source {
                    (self.on_save)(next_yaml);
                }
                let on_close = self.on_close.clone();
                window.defer(cx, move |window, cx| on_close(window, cx));
            }
            Err(err) => {
                self.error = Some(err);
                cx.notify();
            }
        }
    }

    #[inline(never)]
    fn build_preview_element(draft: &ChartDraft, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let fallback = theme.primary;
        let series_count = draft.series.len();
        let per_slice = draft.kind.uses_per_slice_colors(series_count);

        #[derive(Clone)]
        struct MultiDatum {
            tick: SharedString,
            full_label: SharedString,
            values: Vec<f64>,
            slice_color: Hsla,
        }

        let max_tick_chars = match draft.labels.len() {
            0..=4 => 10,
            5..=6 => 7,
            _ => 5,
        };

        let first_series = draft.series.first();
        let data: Vec<MultiDatum> = draft
            .labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let values = draft
                    .series
                    .iter()
                    .map(|s| {
                        s.values
                            .get(i)
                            .and_then(|v| v.trim().parse::<f64>().ok())
                            .unwrap_or(0.0)
                    })
                    .collect();
                let color_css = first_series
                    .and_then(|s| s.colors.get(i))
                    .map(String::as_str)
                    .unwrap_or(CHART_COLORS[i % CHART_COLORS.len()]);
                MultiDatum {
                    tick: SharedString::from(abbreviate_axis_label(label, max_tick_chars)),
                    full_label: SharedString::from(label.clone()),
                    values,
                    slice_color: hsla_from_css(color_css, fallback),
                }
            })
            .collect();

        let chart_el = match draft.kind {
            ChartKind::Bar => {
                if series_count <= 1 {
                    BarChart::new(data.clone())
                        .appear(false)
                        .band(|d| d.tick.clone())
                        .value(|d| d.values.first().copied().unwrap_or(0.0))
                        .fill(|d, _, _, _| d.slice_color)
                        .tooltip_title(|d| d.full_label.clone())
                        .value_axis(true)
                        .padding_inner(0.28)
                        .into_any_element()
                } else {
                    #[derive(Clone)]
                    struct GroupedBar {
                        band: SharedString,
                        tooltip: SharedString,
                        value: f64,
                        color: Hsla,
                    }
                    let group_tick_chars = if draft.labels.len() <= 4 { 7 } else { 5 };
                    let mut grouped = Vec::with_capacity(draft.labels.len() * series_count);
                    for (row_idx, label) in draft.labels.iter().enumerate() {
                        let short = abbreviate_axis_label(label, group_tick_chars);
                        for (s_idx, s) in draft.series.iter().enumerate() {
                            let val = s
                                .values
                                .get(row_idx)
                                .and_then(|v| v.trim().parse::<f64>().ok())
                                .unwrap_or(0.0);
                            let band = if s_idx == 0 {
                                SharedString::from(short.clone())
                            } else {
                                SharedString::from(" ".repeat(s_idx))
                            };
                            grouped.push(GroupedBar {
                                band,
                                tooltip: SharedString::from(format!("{label} — {}", s.name)),
                                value: val,
                                color: hsla_from_css(&s.color, fallback),
                            });
                        }
                    }
                    BarChart::new(grouped)
                        .appear(false)
                        .band(|d| d.band.clone())
                        .value(|d| d.value)
                        .fill(|d, _, _, _| d.color)
                        .tooltip_title(|d| d.tooltip.clone())
                        .value_axis(true)
                        .padding_inner(0.18)
                        .into_any_element()
                }
            }
            ChartKind::Line => {
                if series_count <= 1 {
                    let stroke = hsla_from_css(
                        first_series
                            .map(|s| s.color.as_str())
                            .unwrap_or(CHART_COLORS[0]),
                        fallback,
                    );
                    LineChart::new(data.clone())
                        .appear(false)
                        .x(|d| d.tick.clone())
                        .y(|d| d.values.first().copied().unwrap_or(0.0))
                        .stroke(stroke)
                        .y_axis(true)
                        .dot()
                        .natural()
                        .into_any_element()
                } else {
                    let mut chart = AreaChart::new(data.clone())
                        .appear(false)
                        .x(|d| d.tick.clone())
                        .y_axis(true);
                    for (s_idx, s) in draft.series.iter().enumerate() {
                        let stroke = hsla_from_css(&s.color, fallback);
                        chart = chart
                            .y(move |d: &MultiDatum| d.values.get(s_idx).copied().unwrap_or(0.0))
                            .stroke(stroke)
                            .fill(gpui_kit::transparent_black())
                            .natural();
                    }
                    chart.into_any_element()
                }
            }
            ChartKind::Area => {
                let mut chart = AreaChart::new(data.clone())
                    .appear(false)
                    .x(|d| d.tick.clone())
                    .y_axis(true);
                for (s_idx, s) in draft.series.iter().enumerate() {
                    let stroke = hsla_from_css(&s.color, fallback);
                    chart = chart
                        .y(move |d: &MultiDatum| d.values.get(s_idx).copied().unwrap_or(0.0))
                        .stroke(stroke)
                        .fill(stroke.alpha(0.24))
                        .natural();
                }
                chart.into_any_element()
            }
            ChartKind::Pie | ChartKind::Doughnut => {
                #[derive(Clone)]
                struct PieSlice {
                    value: f32,
                    color: Hsla,
                }
                let slices: Vec<PieSlice> = data
                    .iter()
                    .filter_map(|d| {
                        let v = d.values.first().copied().unwrap_or(0.0);
                        if !v.is_finite() || v <= 0.0 {
                            return None;
                        }
                        Some(PieSlice {
                            value: v as f32,
                            color: d.slice_color,
                        })
                    })
                    .collect();

                if slices.is_empty() {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Enter positive values to render slices")
                        .into_any_element()
                } else {
                    // Intentionally omit outer PieChart leader labels so narrow preview cards
                    // never clip or overflow onto adjacent controls; detailed values & % live
                    // cleanly in the structured legend right below.
                    let mut pie = PieChart::new(slices)
                        .appear(false)
                        .value(|d| d.value)
                        .color(|d| d.color)
                        .pad_angle(0.02);
                    if draft.kind == ChartKind::Doughnut {
                        pie = pie.inner_radius_ratio(0.56);
                    }
                    pie.into_any_element()
                }
            }
        };

        let first_values: Vec<f64> = data
            .iter()
            .map(|d| d.values.first().copied().unwrap_or(0.0))
            .collect();
        let shares = pie_shares(&first_values);

        let legend_el = if !draft.legend {
            None
        } else if per_slice {
            Some(
                div()
                    .id("chart-preview-slice-legend")
                    .w_full()
                    .max_h(px(196.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .children(data.iter().enumerate().map(|(i, row)| {
                        let val_str = format_compact_value(first_values[i]);
                        let pct_str = if draft.kind.is_pie() && draft.percentages {
                            Some(format!("{:.1}%", shares[i]))
                        } else {
                            None
                        };
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .text_xs()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .size(px(8.0))
                                            .flex_shrink_0()
                                            .rounded_full()
                                            .bg(row.slice_color),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_color(theme.foreground)
                                            .child(row.full_label.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_color(theme.muted_foreground)
                                            .child(SharedString::from(val_str)),
                                    )
                                    .when_some(pct_str, |r, pct| {
                                        r.child(
                                            div()
                                                .px_1p5()
                                                .py(px(1.0))
                                                .rounded_sm()
                                                .bg(theme.background)
                                                .border_1()
                                                .border_color(theme.border)
                                                .text_size(px(10.5))
                                                .text_color(theme.foreground)
                                                .child(SharedString::from(pct)),
                                        )
                                    }),
                            )
                    }))
                    .into_any_element(),
            )
        } else {
            Some(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.6))
                    .children(draft.series.iter().map(|s| {
                        div()
                            .px_2()
                            .py(px(3.0))
                            .rounded_md()
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .text_color(theme.foreground)
                            .child(
                                div()
                                    .size(px(8.0))
                                    .rounded_full()
                                    .bg(hsla_from_css(&s.color, fallback)),
                            )
                            .child(SharedString::from(s.name.clone()))
                    }))
                    .into_any_element(),
            )
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(10.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child("LIVE PREVIEW"),
                    )
                    .child(
                        div()
                            .px_2()
                            .py(px(2.0))
                            .rounded_full()
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .text_size(px(10.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.foreground)
                            .child(draft.kind.label()),
                    ),
            )
            .when(!draft.title.trim().is_empty(), |col| {
                col.child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(SharedString::from(draft.title.trim().to_string())),
                )
            })
            .child(
                div()
                    .w_full()
                    .h(px(210.0))
                    .overflow_hidden()
                    .p_1()
                    .child(chart_el),
            )
            .when_some(legend_el, |col, leg| col.child(leg))
            .child(
                div()
                    .pt_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.0))
                    .text_color(theme.muted_foreground)
                    .child(SharedString::from(format!(
                        "{series_count} series · {} {}",
                        draft.labels.len(),
                        if draft.labels.len() == 1 {
                            "row"
                        } else {
                            "rows"
                        }
                    )))
                    .when(draft.kind.is_pie(), |row| {
                        let total: f64 = first_values
                            .iter()
                            .copied()
                            .filter(|v| v.is_finite() && *v > 0.0)
                            .sum();
                        row.child(SharedString::from(format!(
                            "Total: {}",
                            format_compact_value(total)
                        )))
                    }),
            )
            .into_any_element()
    }

    #[inline(never)]
    fn render_visual_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let label_count = self.draft.labels.len();
        let series_count = self.draft.series.len();
        let per_slice = self.draft.kind.uses_per_slice_colors(series_count);

        // Card 1: Chart Type segmented picker, Title, Display switches
        let type_picker = div()
            .w_full()
            .p(px(3.0))
            .rounded_lg()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .gap_1()
            .children(ChartKind::ALL.into_iter().map(|kind| {
                let active = self.draft.kind == kind;
                let primary = theme.primary;
                let hover_bg = theme.secondary_hover;
                let fg = theme.foreground;
                let muted_fg = theme.muted_foreground;
                div()
                    .id(SharedString::from(format!("chart-kind-{}", kind.as_str())))
                    .flex_1()
                    .h(px(28.0))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .cursor_pointer()
                    .when(active, |d| {
                        d.bg(primary.alpha(0.18))
                            .border_1()
                            .border_color(primary.alpha(0.6))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                    })
                    .when(!active, |d| {
                        d.text_color(muted_fg)
                            .hover(move |s| s.bg(hover_bg).text_color(fg))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.draft.kind != kind {
                            this.draft.kind = kind;
                            this.error = None;
                            this.schedule_preview(cx);
                        }
                    }))
                    .child(kind.label())
            }));

        let basics_card = div()
            .w_full()
            .p_4()
            .rounded_xl()
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary.opacity(0.45))
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child("CHART TYPE"),
                    )
                    .child(type_picker),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child("TITLE"),
                    )
                    .child(Input::new(&self.title_input).small()),
            )
            .child(
                div()
                    .pt_1()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_5()
                    .child(
                        Switch::new("chart-legend")
                            .small()
                            .checked(self.draft.legend)
                            .label("Show legend")
                            .on_change(cx.listener(|this, v: &bool, _, cx| {
                                this.draft.legend = *v;
                                this.schedule_preview(cx);
                            })),
                    )
                    .when(self.draft.kind.is_pie(), |row| {
                        row.child(
                            Switch::new("chart-pct")
                                .small()
                                .checked(self.draft.percentages)
                                .label("Show percentages")
                                .on_change(cx.listener(|this, v: &bool, _, cx| {
                                    this.draft.percentages = *v;
                                    this.schedule_preview(cx);
                                })),
                        )
                    }),
            );

        // Card 2: Series list (editable names + clickable color swatches)
        let series_card = div()
            .w_full()
            .p_4()
            .rounded_xl()
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary.opacity(0.45))
            .flex()
            .flex_col()
            .gap_2p5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted_foreground)
                                    .child("SERIES"),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py(px(1.0))
                                    .rounded_full()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_size(px(10.5))
                                    .text_color(theme.muted_foreground)
                                    .child(SharedString::from(series_count.to_string())),
                            ),
                    )
                    .child(
                        Button::new("chart-add-series")
                            .outline()
                            .xsmall()
                            .label("+ Add series")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let idx = this.draft.series.len();
                                let fill = CHART_COLORS[idx % CHART_COLORS.len()].to_string();
                                let len = this.draft.labels.len();
                                this.draft.series.push(ChartSeriesDraft {
                                    id: uuid::Uuid::new_v4().to_string(),
                                    name: format!("Series {}", idx + 1),
                                    values: vec!["0".into(); len],
                                    color: fill.clone(),
                                    colors: (0..len)
                                        .map(|r| CHART_COLORS[r % CHART_COLORS.len()].to_string())
                                        .collect(),
                                });
                                this.rebuild_visual_inputs(window, cx);
                                this.schedule_preview(cx);
                            })),
                    ),
            )
            .children(self.draft.series.iter().enumerate().map(|(s_idx, s)| {
                let swatch_color = hsla_from_css(&s.color, theme.primary);
                let border_hover = theme.primary.alpha(0.7);
                let input_entity = self.series_name_inputs.get(s_idx).cloned();
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id(SharedString::from(format!("chart-series-color-{s_idx}")))
                            .size(px(28.0))
                            .flex_shrink_0()
                            .rounded_md()
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |st| st.border_color(border_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(series) = this.draft.series.get_mut(s_idx) {
                                    series.color = next_palette_color(&series.color);
                                    this.schedule_preview(cx);
                                }
                            }))
                            .child(div().size(px(12.0)).rounded_full().bg(swatch_color)),
                    )
                    .when_some(input_entity, |row, inp| {
                        row.child(div().flex_1().min_w_0().child(Input::new(&inp).small()))
                    })
                    .child(
                        Button::new(SharedString::from(format!("chart-rm-series-{s_idx}")))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Trash)
                            .disabled(series_count <= 1)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if this.draft.series.len() > 1 && s_idx < this.draft.series.len() {
                                    this.draft.series.remove(s_idx);
                                    this.rebuild_visual_inputs(window, cx);
                                    this.schedule_preview(cx);
                                }
                            })),
                    )
            }));

        // Card 3: Spreadsheet-style editable Data Table
        let mut table_header = div()
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .pb_1()
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.muted_foreground);
        if per_slice {
            table_header = table_header.child(div().w(px(28.0)).flex_shrink_0());
        }
        table_header = table_header.child(div().flex_1().min_w(px(120.0)).child("LABEL"));
        for s in &self.draft.series {
            let dot_color = hsla_from_css(&s.color, theme.primary);
            table_header = table_header.child(
                div()
                    .w(px(86.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .overflow_hidden()
                    .when(!per_slice, |d| {
                        d.child(
                            div()
                                .size(px(7.0))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(dot_color),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(SharedString::from(s.name.clone())),
                    ),
            );
        }
        table_header = table_header.child(div().w(px(26.0)).flex_shrink_0());

        let data_card = div()
            .w_full()
            .p_4()
            .rounded_xl()
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary.opacity(0.45))
            .flex()
            .flex_col()
            .gap_2p5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted_foreground)
                                    .child("DATA ROWS"),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py(px(1.0))
                                    .rounded_full()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_size(px(10.5))
                                    .text_color(theme.muted_foreground)
                                    .child(SharedString::from(label_count.to_string())),
                            ),
                    )
                    .child(
                        Button::new("chart-add-row")
                            .outline()
                            .xsmall()
                            .label("+ Add row")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let row = this.draft.labels.len();
                                this.draft.labels.push(format!("Item {}", row + 1));
                                for s in &mut this.draft.series {
                                    s.values.push("0".into());
                                    s.colors
                                        .push(CHART_COLORS[row % CHART_COLORS.len()].to_string());
                                }
                                this.rebuild_visual_inputs(window, cx);
                                this.schedule_preview(cx);
                            })),
                    ),
            )
            .child(table_header)
            .children((0..label_count).map(|row| {
                let slice_color = self
                    .draft
                    .series
                    .first()
                    .and_then(|s| s.colors.get(row))
                    .map(|c| hsla_from_css(c, theme.primary))
                    .unwrap_or_else(|| {
                        hsla_from_css(CHART_COLORS[row % CHART_COLORS.len()], theme.primary)
                    });
                let border_hover = theme.primary.alpha(0.7);
                let label_input = self.row_label_inputs.get(row).cloned();
                let value_inputs = self.cell_value_inputs.get(row).cloned().unwrap_or_default();

                let mut row_el = div().w_full().flex().items_center().gap_2();
                if per_slice {
                    row_el = row_el.child(
                        div()
                            .id(SharedString::from(format!("chart-row-color-{row}")))
                            .size(px(28.0))
                            .flex_shrink_0()
                            .rounded_md()
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |st| st.border_color(border_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(s) = this.draft.series.first_mut() {
                                    if row >= s.colors.len() {
                                        s.colors.resize(
                                            row + 1,
                                            CHART_COLORS[row % CHART_COLORS.len()].to_string(),
                                        );
                                    }
                                    s.colors[row] = next_palette_color(&s.colors[row]);
                                    this.schedule_preview(cx);
                                }
                            }))
                            .child(div().size(px(11.0)).rounded_full().bg(slice_color)),
                    );
                }
                if let Some(inp) = label_input {
                    row_el = row_el.child(
                        div()
                            .flex_1()
                            .min_w(px(120.0))
                            .child(Input::new(&inp).small()),
                    );
                }
                for val_inp in value_inputs {
                    row_el = row_el.child(
                        div()
                            .w(px(86.0))
                            .flex_shrink_0()
                            .child(Input::new(&val_inp).small()),
                    );
                }
                row_el.child(
                    Button::new(SharedString::from(format!("chart-rm-row-{row}")))
                        .ghost()
                        .xsmall()
                        .icon(IconName::Trash)
                        .disabled(label_count <= 1)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if this.draft.labels.len() > 1 && row < this.draft.labels.len() {
                                this.draft.labels.remove(row);
                                for s in &mut this.draft.series {
                                    if row < s.values.len() {
                                        s.values.remove(row);
                                    }
                                    if row < s.colors.len() {
                                        s.colors.remove(row);
                                    }
                                }
                                this.rebuild_visual_inputs(window, cx);
                                this.schedule_preview(cx);
                            }
                        })),
                )
            }));

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3p5()
            .child(basics_card)
            .child(series_card)
            .child(data_card)
            .into_any_element()
    }
}

impl Render for ChartEditorDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let preview_el = self
            .preview_draft
            .as_ref()
            .map(|d| Self::build_preview_element(d, cx));
        let visual_active = self.tab == ChartEditorTab::Visual;
        let yaml_active = self.tab == ChartEditorTab::Yaml;
        let save_bg = theme.primary;
        let save_hover = theme.primary_hover;
        let save_fg = theme.primary_foreground;

        let tab_switcher = div()
            .p(px(3.0))
            .rounded_lg()
            .bg(theme.secondary)
            .border_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .id("chart-tab-visual")
                    .px_3()
                    .h(px(26.0))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .text_xs()
                    .cursor_pointer()
                    .when(visual_active, |d| {
                        d.bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                    })
                    .when(!visual_active, |d| d.text_color(theme.muted_foreground))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.switch_tab(ChartEditorTab::Visual, window, cx);
                    }))
                    .child("Visual"),
            )
            .child(
                div()
                    .id("chart-tab-yaml")
                    .px_3()
                    .h(px(26.0))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .text_xs()
                    .cursor_pointer()
                    .when(yaml_active, |d| {
                        d.bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                    })
                    .when(!yaml_active, |d| d.text_color(theme.muted_foreground))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.switch_tab(ChartEditorTab::Yaml, window, cx);
                    }))
                    .child("YAML"),
            );

        let right_body = match self.tab {
            ChartEditorTab::Yaml => div()
                .w_full()
                .p_4()
                .rounded_xl()
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary.opacity(0.45))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.muted_foreground)
                                .child("CHART YAML CONFIGURATION"),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.muted_foreground)
                                .child("Live-validated every 120ms"),
                        ),
                )
                .child(Textarea::new(&self.yaml_editor).h(px(390.0)))
                .into_any_element(),
            ChartEditorTab::Visual => self.render_visual_controls(cx),
        };

        div()
            .w_full()
            .max_w(px(940.0))
            .max_h(px(700.0))
            .flex()
            .flex_col()
            .rounded_xl()
            .bg(theme.background)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = event.keystroke.key.as_str();
                if key == "escape" {
                    cx.stop_propagation();
                    this.discard_and_close(window, cx);
                    return;
                }
                if this.focus_handle.is_focused(window) {
                    match key {
                        "left" | "home" if this.tab != ChartEditorTab::Visual => {
                            cx.stop_propagation();
                            this.switch_tab(ChartEditorTab::Visual, window, cx);
                        }
                        "right" | "end" if this.tab != ChartEditorTab::Yaml => {
                            cx.stop_propagation();
                            this.switch_tab(ChartEditorTab::Yaml, window, cx);
                        }
                        _ => {}
                    }
                }
            }))
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .px_6()
                    .py_4()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child("Edit chart"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Customize chart type, colors, series, and values with instant preview."),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(tab_switcher)
                            .child(
                                Button::new("chart-close")
                                    .ghost()
                                    .small()
                                    .icon(IconName::X)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.discard_and_close(window, cx);
                                    })),
                            ),
                    ),
            )
            // Body: fixed sticky left preview | scrollable right controls
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_5()
                    .flex()
                    .gap_5()
                    .overflow_hidden()
                    // Left live preview card (overflow_hidden so nothing ever leaks out)
                    .child(
                        div()
                            .w(px(350.0))
                            .flex_shrink_0()
                            .p_4()
                            .rounded_xl()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.secondary)
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .child(preview_el.unwrap_or_else(|| {
                                div()
                                    .flex_1()
                                    .min_h(px(220.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Fix errors to preview chart")
                                    .into_any_element()
                            })),
                    )
                    // Right independently scrollable controls pane
                    .child(
                        div()
                            .id("chart-controls-scroll")
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_y_scroll()
                            .pr_1()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .when_some(self.error.clone(), |col, err| {
                                col.child(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .rounded_lg()
                                        .bg(theme.danger.alpha(0.12))
                                        .border_1()
                                        .border_color(theme.danger)
                                        .text_xs()
                                        .text_color(theme.danger)
                                        .child(err),
                                )
                            })
                            .child(right_body),
                    ),
            )
            // Footer
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_6()
                    .py_3p5()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.secondary.opacity(0.35))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .child(div().size(px(7.0)).rounded_full().bg(if self.error.is_some() {
                                theme.danger
                            } else {
                                hsla_from_css("#10b981", theme.primary)
                            }))
                            .child(
                                div()
                                    .text_color(if self.error.is_some() {
                                        theme.danger
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .child(if self.error.is_some() {
                                        "Check chart configuration before saving"
                                    } else {
                                        "Valid chart · scroll position preserved on save"
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("chart-cancel")
                                    .ghost()
                                    .small()
                                    .label("Cancel")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.discard_and_close(window, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("chart-done")
                                    .h(px(32.0))
                                    .px_4()
                                    .rounded_md()
                                    .bg(save_bg)
                                    .text_color(save_fg)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(save_hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.save_and_close(window, cx);
                                    }))
                                    .child("Save changes"),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_yaml_roundtrips_all_five_kinds() {
        for kind in [
            ChartKind::Bar,
            ChartKind::Line,
            ChartKind::Area,
            ChartKind::Pie,
            ChartKind::Doughnut,
        ] {
            let draft = ChartDraft {
                kind,
                title: format!("{} Title", kind.label()),
                ..Default::default()
            };
            let yaml = serialize_chart_draft(&draft).unwrap();
            let parsed = chart_draft_from_yaml(&yaml).unwrap();
            assert_eq!(parsed.kind, kind);
            assert_eq!(parsed.title, draft.title);
            assert_eq!(parsed.labels, draft.labels);
        }
    }

    #[test]
    fn multi_series_bar_preserves_distinct_series_colors_and_fixes_legacy_arrays() {
        let legacy_yaml = r#"
type: bar
data:
  labels: [GNC, Tản nhiệt, Liên lạc]
  datasets:
    - label: Chu kỳ ngày
      data: [420, 685, 310]
      backgroundColor: ['#4f8ef7', '#f59e0b', '#10b981']
    - label: Chu kỳ tối
      data: [410, 490, 240]
      backgroundColor: ['#4f8ef7', '#f59e0b', '#10b981']
"#;
        let parsed = chart_draft_from_yaml(legacy_yaml).unwrap();
        assert_eq!(parsed.series.len(), 2);
        assert_ne!(parsed.series[0].color, parsed.series[1].color);

        let serialized = serialize_chart_draft(&parsed).unwrap();
        let reparsed = chart_draft_from_yaml(&serialized).unwrap();
        assert_eq!(reparsed.series[0].color, parsed.series[0].color);
        assert_eq!(reparsed.series[1].color, parsed.series[1].color);
    }

    #[test]
    fn abbreviates_unicode_axis_labels_without_panicking() {
        assert_eq!(abbreviate_axis_label("GNC", 7), "GNC");
        assert_eq!(abbreviate_axis_label("Tản nhiệt", 7), "Tản nh…");
        assert_eq!(
            abbreviate_axis_label("Vật liệu vi trọng lực", 10),
            "Vật liệu …"
        );
    }

    #[test]
    fn validates_labels_numbers_and_pie_non_negative() {
        let mut draft = ChartDraft::default();
        draft.labels[0] = "  ".into();
        assert!(validate_chart_draft(&draft).is_err());

        draft.labels[0] = "A".into();
        draft.series[0].values[0] = "not-a-number".into();
        assert!(validate_chart_draft(&draft).is_err());

        draft.kind = ChartKind::Pie;
        draft.series[0].values[0] = "-5".into();
        assert!(validate_chart_draft(&draft).is_err());

        draft.series[0].values[0] = "10".into();
        assert!(validate_chart_draft(&draft).is_ok());
    }

    #[test]
    fn computes_pie_shares_safely() {
        let shares = pie_shares(&[10.0, 30.0, 0.0]);
        assert!((shares[0] - 25.0).abs() < 1e-6);
        assert!((shares[1] - 75.0).abs() < 1e-6);
        assert_eq!(shares[2], 0.0);

        let zeros = pie_shares(&[0.0, 0.0]);
        assert_eq!(zeros, vec![0.0, 0.0]);
    }
}
