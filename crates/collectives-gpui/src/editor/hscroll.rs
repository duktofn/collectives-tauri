//! Shared horizontal scroll wheel gating (`Shift + Scroll`) and edge-fade
//! overflow indicators for wide tables, wide charts, and the topbar tab strip (`TASK-173`).

use gpui_kit::{
    AnyElement, Bounds, Hsla, IntoElement as _, Pixels, ScrollEvent, ScrollHandle, Styled as _,
    Window, canvas, fill, linear_color_stop, linear_gradient, point, px, size,
};

/// Minimum horizontal overflow / scroll distance (in logical pixels) before edge fades appear.
pub const HORIZONTAL_FADE_THRESHOLD_PX: f32 = 2.0;

/// Default width (in logical pixels) of each horizontal edge-fade gradient overlay.
pub const DEFAULT_HORIZONTAL_FADE_WIDTH_PX: f32 = 32.0;

/// Visibility state of the left and right horizontal overflow fade overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HorizontalFadeState {
    pub show_left: bool,
    pub show_right: bool,
}

impl HorizontalFadeState {
    pub const NONE: Self = Self {
        show_left: false,
        show_right: false,
    };

    /// Compute edge-fade visibility from GPUI's `ScrollHandle` geometry:
    /// - `offset_x`: `scroll_handle.offset().x` (`0.0` at left edge, `-max_scroll_x` at right edge)
    /// - `max_scroll_x`: `scroll_handle.max_offset().x` (`>= 0.0`, positive when content overflows)
    pub fn from_scroll(offset_x: f32, max_scroll_x: f32) -> Self {
        Self::from_scroll_with_threshold(offset_x, max_scroll_x, HORIZONTAL_FADE_THRESHOLD_PX)
    }

    /// Compute edge-fade visibility using a custom pixel threshold.
    pub fn from_scroll_with_threshold(offset_x: f32, max_scroll_x: f32, threshold: f32) -> Self {
        let threshold = threshold.max(0.0);
        if !offset_x.is_finite() || !max_scroll_x.is_finite() || max_scroll_x <= threshold {
            return Self::NONE;
        }
        let scrolled_x = (-offset_x).clamp(0.0, max_scroll_x);
        let remaining_right = (max_scroll_x - scrolled_x).max(0.0);
        Self {
            show_left: scrolled_x > threshold,
            show_right: remaining_right > threshold,
        }
    }

    /// Read live edge-fade visibility directly from a GPUI `ScrollHandle`.
    pub fn from_handle(handle: &ScrollHandle) -> Self {
        let offset_x: f32 = handle.offset().x.into();
        let max_scroll_x: f32 = handle.max_offset().x.into();
        Self::from_scroll(offset_x, max_scroll_x)
    }
}

/// Decision for handling a wheel / trackpad `ScrollEvent` on an embedded horizontal scroll
/// container (wide tables, wide charts) nested inside a vertically scrolling note.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HorizontalWheelAction {
    /// Do not consume horizontally; let the event bubble to the parent vertical editor scroll.
    PassThrough,
    /// GPUI's native `overflow_x_scroll().restrict_scroll_to_axis()` listener already applied
    /// `delta.x`; clamp the offset and stop propagation so parent vertical containers do not move.
    ConsumeNativeHorizontal,
    /// Manually apply this horizontal pixel delta (e.g., `Shift + Wheel` on a device/platform
    /// that did not swap `delta.y` into `delta.x`) and stop propagation.
    ApplyHorizontalDelta(f32),
}

/// Classify how an embedded horizontal scroll container should react to a `ScrollEvent`.
///
/// Rules:
/// - Plain vertical wheel (`!shift_held`, `delta_x == 0` or `|delta_y| >= |delta_x|`) ALWAYS
///   passes through so the parent note scrolls smoothly vertically without moving the widget.
/// - `Shift + Wheel` scrolls horizontally (reusing GPUI's native `delta_x` when Windows already
///   swapped the wheel axis, or converting `delta_y` into horizontal delta when `delta_x == 0`).
/// - Genuine trackpad / horizontal mouse wheel (`|delta_x| > |delta_y|` with `delta_x != 0`)
///   consumes horizontally without vertical bleed.
pub fn classify_horizontal_wheel(
    delta_x: f32,
    delta_y: f32,
    shift_held: bool,
    max_scroll_x: f32,
) -> HorizontalWheelAction {
    if !max_scroll_x.is_finite()
        || !delta_x.is_finite()
        || !delta_y.is_finite()
        || max_scroll_x <= 0.5
    {
        return HorizontalWheelAction::PassThrough;
    }

    const EPS: f32 = 0.001;
    if shift_held {
        if delta_x.abs() > EPS {
            return HorizontalWheelAction::ConsumeNativeHorizontal;
        }
        if delta_y.abs() > EPS {
            return HorizontalWheelAction::ApplyHorizontalDelta(delta_y);
        }
        return HorizontalWheelAction::PassThrough;
    }

    if delta_x.abs() > EPS && delta_x.abs() > delta_y.abs() {
        HorizontalWheelAction::ConsumeNativeHorizontal
    } else {
        HorizontalWheelAction::PassThrough
    }
}

/// Apply gated horizontal scrolling to `scroll_handle` for an embedded wide widget
/// (paired with `.overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&scroll_handle)`).
///
/// Returns `true` when the event was consumed horizontally (caller should call
/// `cx.stop_propagation()` and `cx.notify()`).
pub fn handle_gated_horizontal_wheel(
    scroll_handle: &ScrollHandle,
    event: &ScrollEvent,
    window: &Window,
) -> bool {
    let delta = event.delta.pixel_delta(window.line_height());
    let dx: f32 = delta.x.into();
    let dy: f32 = delta.y.into();
    let max_x = f32::from(scroll_handle.max_offset().x).max(0.0);

    match classify_horizontal_wheel(dx, dy, event.modifiers.shift, max_x) {
        HorizontalWheelAction::PassThrough => false,
        HorizontalWheelAction::ConsumeNativeHorizontal => {
            let current = scroll_handle.offset();
            let clamped_x = f32::from(current.x).clamp(-max_x, 0.0);
            if (clamped_x - f32::from(current.x)).abs() > 0.01 {
                scroll_handle.set_offset(point(px(clamped_x), current.y));
            }
            true
        }
        HorizontalWheelAction::ApplyHorizontalDelta(horiz_delta) => {
            let current = scroll_handle.offset();
            let next_x = (f32::from(current.x) + horiz_delta).clamp(-max_x, 0.0);
            scroll_handle.set_offset(point(px(next_x), current.y));
            true
        }
    }
}

/// Render non-blocking (`pointer-events: none`) left/right horizontal edge-fade gradient overlays
/// that read live `ScrollHandle` geometry during `paint` — staying exact on the very first frame,
/// after resizes, and on every scroll step without interfering with clicks, hovers, or tooltips.
///
/// Place as the trailing sibling inside a `.relative()` wrapper around the tracked scroll container.
pub fn horizontal_fade_overlay(
    scroll_handle: ScrollHandle,
    surface: Hsla,
    fade_width_px: f32,
    vertical_inset: Pixels,
) -> AnyElement {
    canvas(
        move |_bounds, _window, _cx| (),
        move |bounds, (), window, _cx| {
            let fade = HorizontalFadeState::from_handle(&scroll_handle);
            if !fade.show_left && !fade.show_right {
                return;
            }
            let avail_w = f32::from(bounds.size.width);
            let avail_h =
                (f32::from(bounds.size.height) - f32::from(vertical_inset) * 2.0).max(0.0);
            if avail_w <= 2.0 || avail_h <= 0.0 {
                return;
            }
            // Cap each fade strip at one third of container width so left and right never overlap.
            let strip_w = fade_width_px.max(0.0).min(avail_w / 3.0);
            if strip_w <= 0.5 {
                return;
            }

            let y = bounds.origin.y + vertical_inset;
            let transparent = surface.opacity(0.0);

            if fade.show_left {
                let left_bounds = Bounds {
                    origin: point(bounds.origin.x, y),
                    size: size(px(strip_w), px(avail_h)),
                };
                window.paint_quad(fill(
                    left_bounds,
                    linear_gradient(
                        90.0,
                        linear_color_stop(surface, 0.0),
                        linear_color_stop(transparent, 1.0),
                    ),
                ));
            }

            if fade.show_right {
                let right_x = bounds.origin.x + bounds.size.width - px(strip_w);
                let right_bounds = Bounds {
                    origin: point(right_x, y),
                    size: size(px(strip_w), px(avail_h)),
                };
                window.paint_quad(fill(
                    right_bounds,
                    linear_gradient(
                        90.0,
                        linear_color_stop(transparent, 0.0),
                        linear_color_stop(surface, 1.0),
                    ),
                ));
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fade_state_none_when_content_fits_or_invalid() {
        assert_eq!(
            HorizontalFadeState::from_scroll(0.0, 0.0),
            HorizontalFadeState::NONE
        );
        assert_eq!(
            HorizontalFadeState::from_scroll(0.0, 1.5),
            HorizontalFadeState::NONE
        );
        assert_eq!(
            HorizontalFadeState::from_scroll(-10.0, -5.0),
            HorizontalFadeState::NONE
        );
        assert_eq!(
            HorizontalFadeState::from_scroll(f32::NAN, 100.0),
            HorizontalFadeState::NONE
        );
        assert_eq!(
            HorizontalFadeState::from_scroll(0.0, f32::INFINITY),
            HorizontalFadeState::NONE
        );
    }

    #[test]
    fn fade_state_right_only_at_left_edge() {
        assert_eq!(
            HorizontalFadeState::from_scroll(0.0, 200.0),
            HorizontalFadeState {
                show_left: false,
                show_right: true,
            }
        );
        // Overscrolled slightly past left edge still shows right only
        assert_eq!(
            HorizontalFadeState::from_scroll(12.0, 200.0),
            HorizontalFadeState {
                show_left: false,
                show_right: true,
            }
        );
    }

    #[test]
    fn fade_state_both_edges_in_middle() {
        assert_eq!(
            HorizontalFadeState::from_scroll(-80.0, 200.0),
            HorizontalFadeState {
                show_left: true,
                show_right: true,
            }
        );
    }

    #[test]
    fn fade_state_left_only_at_right_edge() {
        assert_eq!(
            HorizontalFadeState::from_scroll(-200.0, 200.0),
            HorizontalFadeState {
                show_left: true,
                show_right: false,
            }
        );
        // Within threshold of right edge hides right fade
        assert_eq!(
            HorizontalFadeState::from_scroll(-198.5, 200.0),
            HorizontalFadeState {
                show_left: true,
                show_right: false,
            }
        );
        // Overscrolled past right edge still shows left only
        assert_eq!(
            HorizontalFadeState::from_scroll(-240.0, 200.0),
            HorizontalFadeState {
                show_left: true,
                show_right: false,
            }
        );
    }

    #[test]
    fn plain_vertical_wheel_always_passes_through() {
        assert_eq!(
            classify_horizontal_wheel(0.0, -60.0, false, 300.0),
            HorizontalWheelAction::PassThrough
        );
        assert_eq!(
            classify_horizontal_wheel(0.0, 60.0, false, 300.0),
            HorizontalWheelAction::PassThrough
        );
        // Diagonal gesture dominated by vertical delta passes through to note scroll
        assert_eq!(
            classify_horizontal_wheel(4.0, -30.0, false, 300.0),
            HorizontalWheelAction::PassThrough
        );
        // Equal magnitude diagonal passes through
        assert_eq!(
            classify_horizontal_wheel(10.0, -10.0, false, 300.0),
            HorizontalWheelAction::PassThrough
        );
    }

    #[test]
    fn shift_wheel_scrolls_horizontally_on_both_swapped_and_unswapped_platforms() {
        // Windows WM_MOUSEWHEEL + Shift: platform already puts delta into x
        assert_eq!(
            classify_horizontal_wheel(-60.0, 0.0, true, 300.0),
            HorizontalWheelAction::ConsumeNativeHorizontal
        );
        // Platform / trackpad keeping delta in y while Shift is held
        assert_eq!(
            classify_horizontal_wheel(0.0, -60.0, true, 300.0),
            HorizontalWheelAction::ApplyHorizontalDelta(-60.0)
        );
        assert_eq!(
            classify_horizontal_wheel(0.0, 45.0, true, 300.0),
            HorizontalWheelAction::ApplyHorizontalDelta(45.0)
        );
    }

    #[test]
    fn genuine_horizontal_trackpad_or_hwheel_consumes_horizontally() {
        assert_eq!(
            classify_horizontal_wheel(-25.0, 0.0, false, 300.0),
            HorizontalWheelAction::ConsumeNativeHorizontal
        );
        assert_eq!(
            classify_horizontal_wheel(25.0, -5.0, false, 300.0),
            HorizontalWheelAction::ConsumeNativeHorizontal
        );
    }

    #[test]
    fn non_overflowing_container_always_passes_through() {
        assert_eq!(
            classify_horizontal_wheel(-60.0, 0.0, true, 0.0),
            HorizontalWheelAction::PassThrough
        );
        assert_eq!(
            classify_horizontal_wheel(0.0, -60.0, true, 0.2),
            HorizontalWheelAction::PassThrough
        );
        assert_eq!(
            classify_horizontal_wheel(-30.0, 0.0, false, 0.0),
            HorizontalWheelAction::PassThrough
        );
    }
}
