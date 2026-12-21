use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::chart::{AreaChart, BarChart, LineChart, PieChart};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, Window, div, px,
};
use serde_yaml::Value;

use crate::theme::{SimpleOption, hsla_from_css};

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

    pub fn from_wire(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "bar" => Some(ChartKind::Bar),
            "line" => Some(ChartKind::Line),
            "area" => Some(ChartKind::Area),
            "pie" => Some(ChartKind::Pie),
            "doughnut" => Some(ChartKind::Doughnut),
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

#[derive(Debug, Clone)]
struct PreviewDatum {
    label: String,
    value: f64,
    color: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartEditorTab {
    Visual,
    Yaml,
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
            let color = extract_color(border_val.or(bg_val), 0, &fallback);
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
        if draft.kind.uses_slice_colors() {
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
            ds.insert(
                Value::String("fill".into()),
                Value::Bool(draft.kind == ChartKind::Area),
            );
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

/// `ChartEditorDialog` with Visual & YAML tabs and 120ms debounced live preview powered by
/// `gpui_kit::component::chart::{BarChart, LineChart, AreaChart, PieChart}`.
pub struct ChartEditorDialog {
    initial_source: String,
    pub tab: ChartEditorTab,
    pub draft: ChartDraft,
    pub preview_draft: Option<ChartDraft>,
    pub yaml_source: String,
    pub error: Option<String>,
    _preview_task: Option<Task<()>>,
    kind_select: Entity<SelectState<SearchableVec<SimpleOption>>>,
    title_input: Entity<InputState>,
    yaml_editor: Entity<TextareaState>,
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

        let kind_opts = [
            ChartKind::Bar,
            ChartKind::Line,
            ChartKind::Area,
            ChartKind::Pie,
            ChartKind::Doughnut,
        ]
        .into_iter()
        .map(|k| SimpleOption {
            value: k.as_str().into(),
            label: k.label().into(),
        })
        .collect::<Vec<_>>();
        let kind_ix = match draft.kind {
            ChartKind::Bar => 0,
            ChartKind::Line => 1,
            ChartKind::Area => 2,
            ChartKind::Pie => 3,
            ChartKind::Doughnut => 4,
        };
        let kind_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(kind_opts),
                Some(gpui_kit::component::IndexPath::default().row(kind_ix)),
                window,
                cx,
            )
        });
        let title_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Optional chart title")
                .default_value(draft.title.clone())
        });
        let yaml_editor = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("type: bar\ndata:\n  labels: [A, B]")
                .default_value(source.clone())
        });

        let mut subs = Vec::new();
        subs.push(
            cx.subscribe(&kind_select, |this, _, event: &SelectEvent<_>, cx| {
                if let SelectEvent::Confirm(Some(val)) = event
                    && let Some(kind) = ChartKind::from_wire(val)
                {
                    this.draft.kind = kind;
                    this.error = None;
                    this.schedule_preview(cx);
                }
            }),
        );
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
        if tab == ChartEditorTab::Yaml {
            yaml_editor.update(cx, |s, cx| s.focus(window, cx));
        } else {
            focus_handle.focus(window, cx);
        }

        Self {
            initial_source: source.clone(),
            tab,
            draft,
            preview_draft,
            yaml_source: source,
            error: initial_error,
            _preview_task: None,
            kind_select,
            title_input,
            yaml_editor,
            focus_handle,
            on_save: Rc::new(on_save),
            on_close: Rc::new(on_close),
            _subs: subs,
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
                    let kind_ix = match d.kind {
                        ChartKind::Bar => 0,
                        ChartKind::Line => 1,
                        ChartKind::Area => 2,
                        ChartKind::Pie => 3,
                        ChartKind::Doughnut => 4,
                    };
                    self.draft = d;
                    self.kind_select.update(cx, |s, cx| {
                        s.set_selected_index(
                            Some(gpui_kit::component::IndexPath::default().row(kind_ix)),
                            window,
                            cx,
                        );
                    });
                    self.title_input
                        .update(cx, |s, cx| s.set_value(title, window, cx));
                    self.tab = ChartEditorTab::Visual;
                    self.error = None;
                }
                Err(err) => self.error = Some(err),
            },
        }
        self.schedule_preview(cx);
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

    fn build_preview_element(draft: &ChartDraft, cx: &App) -> gpui_kit::AnyElement {
        let theme = cx.theme();
        let series = draft.series.first();
        let rows: Vec<PreviewDatum> = draft
            .labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let value = series
                    .and_then(|s| s.values.get(i))
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .unwrap_or(0.0);
                let color = if draft.kind.uses_slice_colors() {
                    series
                        .and_then(|s| s.colors.get(i))
                        .cloned()
                        .unwrap_or_else(|| CHART_COLORS[i % CHART_COLORS.len()].to_string())
                } else {
                    series
                        .map(|s| s.color.clone())
                        .unwrap_or_else(|| CHART_COLORS[0].to_string())
                };
                PreviewDatum {
                    label: label.clone(),
                    value,
                    color,
                }
            })
            .collect();

        let fallback = theme.primary;
        let chart_el = match draft.kind {
            ChartKind::Bar => BarChart::new(rows.clone())
                .appear(false)
                .band(|d| SharedString::from(d.label.clone()))
                .value(|d| d.value)
                .fill(move |d, _, _, _| hsla_from_css(&d.color, fallback))
                .value_axis(true)
                .into_any_element(),
            ChartKind::Line => {
                let stroke = hsla_from_css(
                    series.map(|s| s.color.as_str()).unwrap_or(CHART_COLORS[0]),
                    fallback,
                );
                LineChart::new(rows.clone())
                    .appear(false)
                    .x(|d| SharedString::from(d.label.clone()))
                    .y(|d| d.value)
                    .stroke(stroke)
                    .dot()
                    .linear()
                    .into_any_element()
            }
            ChartKind::Area => {
                let stroke = hsla_from_css(
                    series.map(|s| s.color.as_str()).unwrap_or(CHART_COLORS[0]),
                    fallback,
                );
                AreaChart::new(rows.clone())
                    .appear(false)
                    .x(|d| SharedString::from(d.label.clone()))
                    .y(|d| d.value)
                    .stroke(stroke)
                    .fill(stroke.alpha(0.25))
                    .linear()
                    .into_any_element()
            }
            ChartKind::Pie | ChartKind::Doughnut => {
                let mut pie = PieChart::new(rows.clone())
                    .appear(false)
                    .value(|d| d.value.max(0.0) as f32)
                    .color(move |d| hsla_from_css(&d.color, fallback))
                    .label(|d| SharedString::from(d.label.clone()));
                if draft.kind == ChartKind::Doughnut {
                    pie = pie.inner_radius_ratio(0.55);
                }
                pie.into_any_element()
            }
        };

        let values: Vec<f64> = rows.iter().map(|r| r.value).collect();
        let shares = pie_shares(&values);

        div()
            .flex()
            .flex_col()
            .gap_3()
            .when(!draft.title.trim().is_empty(), |col| {
                col.child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(SharedString::from(draft.title.trim().to_string())),
                )
            })
            .child(div().w_full().h(px(180.0)).child(chart_el))
            .when(draft.legend, |col| {
                col.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(rows.iter().enumerate().map(|(i, row)| {
                            let label = if draft.kind.is_pie() && draft.percentages {
                                format!("{} ({:.1}%)", row.label, shares[i])
                            } else {
                                row.label.clone()
                            };
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(
                                    div()
                                        .size(px(8.0))
                                        .rounded_full()
                                        .bg(hsla_from_css(&row.color, fallback)),
                                )
                                .child(label)
                        })),
                )
            })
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

        div()
            .w_full()
            .max_w(px(740.0))
            .max_h(px(680.0))
            .flex()
            .flex_col()
            .rounded_lg()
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
                    this.save_and_close(window, cx);
                    return;
                }
                // Only handle tab arrow keys when the dialog shell (not a text input) owns focus.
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
                    .items_start()
                    .justify_between()
                    .px_6()
                    .pt_5()
                    .pb_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child("Edit chart"),
                            )
                            .child(
                                div().text_xs().text_color(theme.muted_foreground).child(
                                    "Changes save automatically when you close this window.",
                                ),
                            ),
                    )
                    .child(
                        Button::new("chart-close")
                            .ghost()
                            .small()
                            .icon(IconName::X)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_and_close(window, cx)),
                            ),
                    ),
            )
            // Tabs
            .child(
                div()
                    .flex()
                    .gap_2()
                    .px_6()
                    .pb_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        Button::new("chart-tab-visual")
                            .ghost()
                            .small()
                            .label("Chart settings")
                            .when(self.tab == ChartEditorTab::Visual, |b| {
                                b.bg(theme.secondary_active)
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.switch_tab(ChartEditorTab::Visual, window, cx);
                            })),
                    )
                    .child(
                        Button::new("chart-tab-yaml")
                            .ghost()
                            .small()
                            .label("YAML")
                            .when(self.tab == ChartEditorTab::Yaml, |b| {
                                b.bg(theme.secondary_active)
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.switch_tab(ChartEditorTab::Yaml, window, cx);
                            })),
                    ),
            )
            // 2-column body: sticky live preview | controls
            .child(
                div()
                    .id("chart-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_5()
                    .flex()
                    .gap_4()
                    // Left preview
                    .child(
                        div()
                            .w(px(240.0))
                            .flex_shrink_0()
                            .p_3()
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.secondary)
                            .child(preview_el.unwrap_or_else(|| {
                                div()
                                    .h(px(180.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Fix errors to preview chart")
                                    .into_any_element()
                            })),
                    )
                    // Right controls
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .when_some(self.error.clone(), |col, err| {
                                col.child(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(theme.danger.alpha(0.12))
                                        .border_1()
                                        .border_color(theme.danger)
                                        .text_xs()
                                        .text_color(theme.danger)
                                        .child(err),
                                )
                            })
                            .child(match self.tab {
                                ChartEditorTab::Yaml => div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Chart YAML"),
                                    )
                                    .child(Textarea::new(&self.yaml_editor).h(px(260.0)))
                                    .into_any_element(),
                                ChartEditorTab::Visual => {
                                    let label_count = self.draft.labels.len();
                                    let series_count = self.draft.series.len();
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_3()
                                        .child(
                                            div()
                                                .flex()
                                                .gap_3()
                                                .child(
                                                    div()
                                                        .w(px(140.0))
                                                        .flex()
                                                        .flex_col()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme.muted_foreground)
                                                                .child("Chart type"),
                                                        )
                                                        .child(Select::new(&self.kind_select)),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .flex()
                                                        .flex_col()
                                                        .gap_1()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme.muted_foreground)
                                                                .child("Title"),
                                                        )
                                                        .child(Input::new(&self.title_input)),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap_4()
                                                .child(
                                                    Switch::new("chart-legend")
                                                        .checked(self.draft.legend)
                                                        .label("Show legend")
                                                        .on_change(cx.listener(
                                                            |this, v: &bool, _, cx| {
                                                                this.draft.legend = *v;
                                                                this.schedule_preview(cx);
                                                            },
                                                        )),
                                                )
                                                .when(self.draft.kind.is_pie(), |row| {
                                                    row.child(
                                                        Switch::new("chart-pct")
                                                            .checked(self.draft.percentages)
                                                            .label("Show percentages")
                                                            .on_change(cx.listener(
                                                                |this, v: &bool, _, cx| {
                                                                    this.draft.percentages = *v;
                                                                    this.schedule_preview(cx);
                                                                },
                                                            )),
                                                    )
                                                }),
                                        )
                                        // Series summary + add/remove
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                        .child(format!("Series ({series_count})")),
                                                )
                                                .child(
                                                    Button::new("chart-add-series")
                                                        .ghost()
                                                        .xsmall()
                                                        .label("Add series")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            let idx = this.draft.series.len();
                                                            let fill = CHART_COLORS
                                                                [idx % CHART_COLORS.len()]
                                                            .to_string();
                                                            let len = this.draft.labels.len();
                                                            this.draft.series.push(
                                                                ChartSeriesDraft {
                                                                    id: uuid::Uuid::new_v4()
                                                                        .to_string(),
                                                                    name: format!(
                                                                        "Series {}",
                                                                        idx + 1
                                                                    ),
                                                                    values: vec!["0".into(); len],
                                                                    color: fill.clone(),
                                                                    colors: vec![fill; len],
                                                                },
                                                            );
                                                            this.schedule_preview(cx);
                                                        })),
                                                ),
                                        )
                                        .children(self.draft.series.iter().enumerate().map(
                                            |(s_idx, s)| {
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .px_3()
                                                    .py_2()
                                                    .rounded_md()
                                                    .border_1()
                                                    .border_color(theme.border)
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .child(
                                                                div()
                                                                    .size(px(10.0))
                                                                    .rounded_full()
                                                                    .bg(hsla_from_css(
                                                                        &s.color,
                                                                        theme.primary,
                                                                    )),
                                                            )
                                                            .child(div().text_xs().child(
                                                                SharedString::from(s.name.clone()),
                                                            )),
                                                    )
                                                    .child(
                                                        Button::new(SharedString::from(format!(
                                                            "chart-rm-series-{s_idx}"
                                                        )))
                                                        .ghost()
                                                        .xsmall()
                                                        .icon(IconName::Trash)
                                                        .disabled(series_count <= 1)
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if this.draft.series.len() > 1 {
                                                                    this.draft.series.remove(s_idx);
                                                                    this.schedule_preview(cx);
                                                                }
                                                            },
                                                        )),
                                                    )
                                            },
                                        ))
                                        // Rows summary + add/remove
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                                        .child(format!(
                                                            "Data ({label_count} rows)"
                                                        )),
                                                )
                                                .child(
                                                    Button::new("chart-add-row")
                                                        .ghost()
                                                        .xsmall()
                                                        .label("Add row")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            let row = this.draft.labels.len();
                                                            this.draft
                                                                .labels
                                                                .push(format!("Item {}", row + 1));
                                                            for s in &mut this.draft.series {
                                                                s.values.push("0".into());
                                                                s.colors.push(
                                                                    CHART_COLORS
                                                                        [row % CHART_COLORS.len()]
                                                                    .to_string(),
                                                                );
                                                            }
                                                            this.schedule_preview(cx);
                                                        })),
                                                ),
                                        )
                                        .children((0..label_count).map(|row| {
                                            let label = self.draft.labels[row].clone();
                                            let val_preview = self
                                                .draft
                                                .series
                                                .first()
                                                .and_then(|s| s.values.get(row))
                                                .cloned()
                                                .unwrap_or_default();
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .px_3()
                                                .py_1()
                                                .rounded_sm()
                                                .border_1()
                                                .border_color(theme.border)
                                                .text_xs()
                                                .child(label)
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .text_color(theme.muted_foreground)
                                                                .child(val_preview),
                                                        )
                                                        .child(
                                                            Button::new(SharedString::from(
                                                                format!("chart-rm-row-{row}"),
                                                            ))
                                                            .ghost()
                                                            .xsmall()
                                                            .icon(IconName::Trash)
                                                            .disabled(label_count <= 1)
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if this.draft.labels.len() > 1 {
                                                                        this.draft
                                                                            .labels
                                                                            .remove(row);
                                                                        for s in
                                                                            &mut this.draft.series
                                                                        {
                                                                            if row < s.values.len()
                                                                            {
                                                                                s.values
                                                                                    .remove(row);
                                                                            }
                                                                            if row < s.colors.len()
                                                                            {
                                                                                s.colors
                                                                                    .remove(row);
                                                                            }
                                                                        }
                                                                        this.schedule_preview(cx);
                                                                    }
                                                                },
                                                            )),
                                                        ),
                                                )
                                        }))
                                        .into_any_element()
                                }
                            }),
                    ),
            )
            // Footer
            .child(
                div()
                    .flex()
                    .justify_end()
                    .px_6()
                    .py_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(Button::new("chart-done").primary().label("Done").on_click(
                        cx.listener(|this, _, window, cx| {
                            this.save_and_close(window, cx);
                        }),
                    )),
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
