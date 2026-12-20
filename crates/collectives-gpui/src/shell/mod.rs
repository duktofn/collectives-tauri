use crate::state::BackendRuntime;
use gpui_kit::{Context, IntoElement, ParentElement, Render, Styled, Window, div, px, rgb};

/// Root GPUI workspace view (scaffolded in TASK-145; expanded in Wave 2).
pub struct CollectivesShellView {
    #[allow(dead_code)]
    runtime: BackendRuntime,
}

impl CollectivesShellView {
    pub fn new(runtime: BackendRuntime) -> Self {
        Self { runtime }
    }
}

impl Render for CollectivesShellView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x18181b))
            .text_color(rgb(0xf4f4f5))
            .text_size(px(14.0))
            .child("Collectives GPUI")
    }
}
