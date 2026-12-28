//! Standalone in-app media viewer (`MediaViewerView`) and compact inline Markdown
//! media embed cards (`InlineMediaEmbedView`) for images, animated GIFs, audio
//! (`.mp3`, `.wav`), and video (`.mp4`).

use crate::editor::media_paste::{MediaEmbedKind, MediaEmbedSpec};
use crate::editor::media_playback::{
    AudioPlayerEngine, DecodedImageAsset, ImageZoomMode, VideoPlayerEngine, decode_image_file,
    format_media_duration,
};
use crate::platform::open_external;
use crate::shell::icons::UiIcon;
use crate::types::{DocumentFileKind, format_byte_size};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, Bounds, Context, EventEmitter, InteractiveElement as _, IntoElement, MouseButton,
    ObjectFit, ParentElement as _, Pixels, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Task, Window, canvas, div, img, prelude::FluentBuilder as _, px,
    relative,
};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// Render a clickable horizontal progress/volume bar with pixel-accurate mouse-down fraction reporting.
fn render_seek_bar(
    id: impl Into<gpui_kit::ElementId>,
    fraction: f32,
    height_px: f32,
    track_color: gpui_kit::Hsla,
    fill_color: gpui_kit::Hsla,
    on_seek: impl Fn(f32, &mut Window, &mut gpui_kit::App) + 'static,
) -> AnyElement {
    let clamped = fraction.clamp(0.0, 1.0);
    let bounds_cell: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
    let bounds_paint = bounds_cell.clone();

    div()
        .id(id)
        .relative()
        .flex_1()
        .h(px((height_px + 12.0).max(18.0)))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            cx.stop_propagation();
            let b = bounds_cell.get();
            let width: f32 = b.size.width.into();
            if width > 1.0 {
                let x: f32 = ev.position.x.into();
                let ox: f32 = b.origin.x.into();
                let frac = ((x - ox) / width).clamp(0.0, 1.0);
                on_seek(frac, window, cx);
            }
        })
        .child(
            div()
                .relative()
                .w_full()
                .h(px(height_px))
                .rounded_full()
                .bg(track_color)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(clamped))
                        .rounded_full()
                        .bg(fill_color),
                )
                .child(
                    canvas(
                        move |bounds, _window, _cx| {
                            bounds_paint.set(bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                ),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Standalone Media Viewer (opened directly in a tab)
// ---------------------------------------------------------------------------

enum StandaloneMediaState {
    Empty,
    Image {
        asset: DecodedImageAsset,
        frame_index: usize,
        gif_playing: bool,
        zoom: ImageZoomMode,
    },
    Audio {
        engine: Box<AudioPlayerEngine>,
    },
    Video {
        engine: VideoPlayerEngine,
        last_frame_seq: u64,
    },
    Error {
        message: String,
    },
}

/// Standalone full-pane media viewer hosted by `EditorView` when opening image, GIF,
/// audio (`.mp3`/`.wav`), or video (`.mp4`) files directly in a tab.
pub struct MediaViewerView {
    path: Option<PathBuf>,
    kind: Option<DocumentFileKind>,
    state: StandaloneMediaState,
    playback_task: Option<Task<()>>,
}

impl Default for MediaViewerView {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaViewerView {
    pub fn new() -> Self {
        Self {
            path: None,
            kind: None,
            state: StandaloneMediaState::Empty,
            playback_task: None,
        }
    }

    pub fn current_path(&self) -> Option<&PathBuf> {
        self.path.as_ref()
    }

    /// Stop all audio/video playback, release decoder threads, and clear state.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.playback_task = None;
        self.path = None;
        self.kind = None;
        self.state = StandaloneMediaState::Empty;
        cx.notify();
    }

    /// Open a media file in the standalone viewer, cleanly tearing down any previous media session.
    pub fn open_media(&mut self, path: PathBuf, kind: DocumentFileKind, cx: &mut Context<Self>) {
        self.playback_task = None;
        self.path = Some(path.clone());
        self.kind = Some(kind);

        match kind {
            DocumentFileKind::Image => match decode_image_file(&path) {
                Ok(asset) => {
                    let is_animated = asset.is_animated();
                    self.state = StandaloneMediaState::Image {
                        asset,
                        frame_index: 0,
                        gif_playing: is_animated,
                        zoom: ImageZoomMode::Fit,
                    };
                    if is_animated {
                        self.start_gif_timer(cx);
                    }
                }
                Err(err) => {
                    self.state = StandaloneMediaState::Error { message: err };
                }
            },
            DocumentFileKind::Audio => match AudioPlayerEngine::open(path) {
                Ok(engine) => {
                    self.state = StandaloneMediaState::Audio {
                        engine: Box::new(engine),
                    };
                }
                Err(err) => {
                    self.state = StandaloneMediaState::Error { message: err };
                }
            },
            DocumentFileKind::Video => {
                let engine = VideoPlayerEngine::open(path);
                self.state = StandaloneMediaState::Video {
                    engine,
                    last_frame_seq: 0,
                };
                self.start_video_poll_task(cx);
            }
            DocumentFileKind::Markdown | DocumentFileKind::TextSource | DocumentFileKind::Pdf => {
                self.state = StandaloneMediaState::Empty;
            }
        }
        cx.notify();
    }

    fn start_gif_timer(&mut self, cx: &mut Context<Self>) {
        self.playback_task = Some(cx.spawn(async move |weak, cx| {
            loop {
                let next_delay = weak
                    .update(cx, |this, _| match &this.state {
                        StandaloneMediaState::Image {
                            asset,
                            frame_index,
                            gif_playing: true,
                            ..
                        } if asset.is_animated() => Some(asset.delay_at(*frame_index)),
                        _ => None,
                    })
                    .ok()
                    .flatten();
                let Some(delay) = next_delay else {
                    break;
                };
                cx.background_executor().timer(delay).await;
                let keep_going = weak
                    .update(cx, |this, cx| {
                        if let StandaloneMediaState::Image {
                            asset,
                            frame_index,
                            gif_playing: true,
                            ..
                        } = &mut this.state
                            && asset.is_animated()
                        {
                            *frame_index = (*frame_index + 1) % asset.frame_count();
                            cx.notify();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    fn start_audio_poll_task(&mut self, cx: &mut Context<Self>) {
        self.playback_task = Some(cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let keep_going = weak
                    .update(cx, |this, cx| {
                        if let StandaloneMediaState::Audio { engine } = &mut this.state {
                            let snap = engine.poll_snapshot();
                            cx.notify();
                            snap.playing
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    fn start_video_poll_task(&mut self, cx: &mut Context<Self>) {
        self.playback_task = Some(cx.spawn(async move |weak, cx| {
            let mut idle_ticks = 0u32;
            loop {
                let interval = if idle_ticks < 20 {
                    Duration::from_millis(16)
                } else {
                    Duration::from_millis(60)
                };
                cx.background_executor().timer(interval).await;
                let keep_going = weak
                    .update(cx, |this, cx| {
                        if let StandaloneMediaState::Video {
                            engine,
                            last_frame_seq,
                        } = &mut this.state
                        {
                            let snap = engine.snapshot();
                            let frame_changed = snap.frame_seq != *last_frame_seq;
                            if frame_changed {
                                *last_frame_seq = snap.frame_seq;
                            }
                            if snap.playing || frame_changed || snap.error.is_some() {
                                cx.notify();
                            }
                            if snap.playing {
                                idle_ticks = 0;
                                true
                            } else if snap.frame.is_none()
                                && snap.error.is_none()
                                && idle_ticks < 60
                            {
                                // Keep polling briefly until initial poster frame finishes decoding.
                                idle_ticks += 1;
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    fn file_display_name(&self) -> String {
        self.path
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("Media")
            .to_string()
    }

    fn open_current_externally(&self) {
        if let Some(path) = &self.path {
            let _ = open_external(&path.to_string_lossy());
        }
    }

    fn render_image_viewer(
        &self,
        asset: &DecodedImageAsset,
        frame_index: usize,
        gif_playing: bool,
        zoom: ImageZoomMode,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let file_name = self.file_display_name();
        let meta_text = if asset.is_animated() {
            format!(
                "{} • {} × {} • {} frames • {}",
                asset.format_label,
                asset.width,
                asset.height,
                asset.frame_count(),
                format_byte_size(asset.file_size)
            )
        } else {
            format!(
                "{} • {} × {} • {}",
                asset.format_label,
                asset.width,
                asset.height,
                format_byte_size(asset.file_size)
            )
        };
        let vp = window.viewport_size();
        let avail_w = (f32::from(vp.width) - 340.0).max(240.0);
        let avail_h = (f32::from(vp.height) - 180.0).max(200.0);
        let (draw_w, draw_h) = zoom.rendered_size(asset.width, asset.height, avail_w, avail_h);
        let frame = asset.frame_at(frame_index);

        v_flex()
            .size_full()
            .bg(theme.background)
            .child(
                h_flex()
                    .w_full()
                    .px_4()
                    .py_2p5()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.secondary.opacity(0.4))
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                Icon::default()
                                    .path(UiIcon::Image.asset_path())
                                    .size(px(15.0))
                                    .text_color(theme.accent),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .truncate()
                                    .child(file_name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(meta_text),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .when(asset.is_animated(), |row| {
                                row.child(
                                    Button::new("media-gif-toggle")
                                        .xsmall()
                                        .ghost()
                                        .icon(Icon::default().path(if gif_playing {
                                            UiIcon::Pause.asset_path()
                                        } else {
                                            UiIcon::Play.asset_path()
                                        }))
                                        .label(if gif_playing { "Pause" } else { "Play" })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let should_start =
                                                if let StandaloneMediaState::Image {
                                                    gif_playing,
                                                    ..
                                                } = &mut this.state
                                                {
                                                    *gif_playing = !*gif_playing;
                                                    *gif_playing
                                                } else {
                                                    false
                                                };
                                            if should_start {
                                                this.start_gif_timer(cx);
                                            } else {
                                                this.playback_task = None;
                                            }
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(
                                Button::new("media-zoom-out")
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::default().path(UiIcon::ZoomOut.asset_path()))
                                    .tooltip("Zoom out")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let StandaloneMediaState::Image { zoom, .. } =
                                            &mut this.state
                                        {
                                            *zoom = zoom.zoom_out();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Button::new("media-zoom-100")
                                    .xsmall()
                                    .ghost()
                                    .label(zoom.label())
                                    .tooltip("Actual size (100%)")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let StandaloneMediaState::Image { zoom, .. } =
                                            &mut this.state
                                        {
                                            *zoom = ImageZoomMode::actual_size();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Button::new("media-zoom-in")
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::default().path(UiIcon::ZoomIn.asset_path()))
                                    .tooltip("Zoom in")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let StandaloneMediaState::Image { zoom, .. } =
                                            &mut this.state
                                        {
                                            *zoom = zoom.zoom_in();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Button::new("media-zoom-fit")
                                    .xsmall()
                                    .ghost()
                                    .label("Fit")
                                    .tooltip("Fit to window")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let StandaloneMediaState::Image { zoom, .. } =
                                            &mut this.state
                                        {
                                            *zoom = ImageZoomMode::Fit;
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Button::new("media-open-external")
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::default().path(UiIcon::ExternalLink.asset_path()))
                                    .tooltip("Open externally")
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.open_current_externally();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .id("standalone-image-canvas")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_scroll()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .children(frame.map(|render_img| {
                        div()
                            .rounded_lg()
                            .overflow_hidden()
                            .border_1()
                            .border_color(theme.border)
                            .shadow_sm()
                            .child(
                                img(render_img)
                                    .w(px(draw_w))
                                    .h(px(draw_h))
                                    .object_fit(ObjectFit::Contain),
                            )
                    })),
            )
            .into_any_element()
    }

    fn render_audio_viewer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let file_name = self.file_display_name();
        let (meta_line, snap) = match &mut self.state {
            StandaloneMediaState::Audio { engine } => {
                let m = engine.metadata().clone();
                let channels_str = match m.channels {
                    1 => "Mono",
                    2 => "Stereo",
                    _ => "Multi-ch",
                };
                let line = format!(
                    "{} • {:.1} kHz • {} • {}",
                    m.format_label,
                    m.sample_rate as f32 / 1000.0,
                    channels_str,
                    format_byte_size(m.file_size)
                );
                (line, engine.poll_snapshot())
            }
            _ => return div().into_any_element(),
        };

        let dur_secs = snap.duration.as_secs_f32();
        let frac = if dur_secs > 0.001 {
            (snap.position.as_secs_f32() / dur_secs).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let total_duration = snap.duration;
        let weak_seek = cx.entity().downgrade();
        let weak_vol = cx.entity().downgrade();

        div()
            .size_full()
            .bg(theme.background)
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(560.0))
                    .p_6()
                    .rounded_xl()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary.opacity(0.45))
                    .shadow_md()
                    .gap_5()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_3()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .w(px(48.0))
                                            .h(px(48.0))
                                            .rounded_lg()
                                            .bg(theme.accent.opacity(0.16))
                                            .border_1()
                                            .border_color(theme.accent.opacity(0.35))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                Icon::default()
                                                    .path(UiIcon::Music.asset_path())
                                                    .size(px(22.0))
                                                    .text_color(theme.accent),
                                            ),
                                    )
                                    .child(
                                        v_flex()
                                            .min_w_0()
                                            .gap_0p5()
                                            .child(
                                                div()
                                                    .text_base()
                                                    .font_semibold()
                                                    .text_color(theme.foreground)
                                                    .truncate()
                                                    .child(file_name),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(meta_line),
                                            ),
                                    ),
                            )
                            .child(
                                Button::new("audio-open-external")
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::default().path(UiIcon::ExternalLink.asset_path()))
                                    .tooltip("Open externally")
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.open_current_externally();
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1p5()
                            .child(render_seek_bar(
                                "standalone-audio-seek",
                                frac,
                                6.0,
                                theme.border,
                                theme.accent,
                                move |f, _win, cx| {
                                    let _ = weak_seek.update(cx, |this, cx| {
                                        if let StandaloneMediaState::Audio { engine } =
                                            &mut this.state
                                        {
                                            let target = Duration::from_secs_f32(
                                                total_duration.as_secs_f32() * f,
                                            );
                                            engine.seek(target);
                                            cx.notify();
                                        }
                                    });
                                },
                            ))
                            .child(
                                h_flex()
                                    .justify_between()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(format_media_duration(snap.position))
                                    .child(format_media_duration(snap.duration)),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .child(
                                Button::new("standalone-audio-play")
                                    .small()
                                    .primary()
                                    .icon(Icon::default().path(if snap.playing {
                                        UiIcon::Pause.asset_path()
                                    } else {
                                        UiIcon::Play.asset_path()
                                    }))
                                    .label(if snap.playing { "Pause" } else { "Play" })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let playing_now =
                                            if let StandaloneMediaState::Audio { engine } =
                                                &mut this.state
                                            {
                                                engine.toggle_play_pause();
                                                engine.poll_snapshot().playing
                                            } else {
                                                false
                                            };
                                        if playing_now {
                                            this.start_audio_poll_task(cx);
                                        } else {
                                            this.playback_task = None;
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .w(px(160.0))
                                    .child(
                                        Button::new("standalone-audio-mute")
                                            .xsmall()
                                            .ghost()
                                            .icon(Icon::default().path(
                                                if snap.muted || snap.volume <= 0.001 {
                                                    UiIcon::VolumeX.asset_path()
                                                } else {
                                                    UiIcon::Volume2.asset_path()
                                                },
                                            ))
                                            .tooltip(if snap.muted { "Unmute" } else { "Mute" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let StandaloneMediaState::Audio { engine } =
                                                    &mut this.state
                                                {
                                                    engine.toggle_mute();
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(render_seek_bar(
                                        "standalone-audio-vol",
                                        if snap.muted { 0.0 } else { snap.volume },
                                        4.0,
                                        theme.border,
                                        theme.foreground.opacity(0.8),
                                        move |f, _win, cx| {
                                            let _ = weak_vol.update(cx, |this, cx| {
                                                if let StandaloneMediaState::Audio { engine } =
                                                    &mut this.state
                                                {
                                                    engine.set_volume(f);
                                                    cx.notify();
                                                }
                                            });
                                        },
                                    )),
                            ),
                    )
                    .children(
                        snap.error
                            .map(|err| div().text_xs().text_color(theme.danger).child(err)),
                    ),
            )
            .into_any_element()
    }

    fn render_video_viewer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let file_name = self.file_display_name();
        let snap = match &self.state {
            StandaloneMediaState::Video { engine, .. } => engine.snapshot(),
            _ => return div().into_any_element(),
        };

        let meta_line = if snap.width > 0 && snap.height > 0 {
            format!(
                "MP4 • {} × {} • {}",
                snap.width,
                snap.height,
                format_byte_size(snap.file_size)
            )
        } else {
            format!("MP4 • {}", format_byte_size(snap.file_size))
        };

        let dur_secs = snap.duration.as_secs_f32();
        let frac = if dur_secs > 0.001 {
            (snap.position.as_secs_f32() / dur_secs).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let total_duration = snap.duration;
        let weak_seek = cx.entity().downgrade();
        let weak_vol = cx.entity().downgrade();

        v_flex()
            .size_full()
            .bg(theme.background)
            .child(
                h_flex()
                    .w_full()
                    .px_4()
                    .py_2p5()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.secondary.opacity(0.4))
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                Icon::default()
                                    .path(UiIcon::Film.asset_path())
                                    .size(px(15.0))
                                    .text_color(theme.accent),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .truncate()
                                    .child(file_name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(meta_line),
                            ),
                    )
                    .child(
                        Button::new("video-open-external")
                            .xsmall()
                            .ghost()
                            .icon(Icon::default().path(UiIcon::ExternalLink.asset_path()))
                            .label("Open externally")
                            .on_click(cx.listener(|this, _, _, _| {
                                this.open_current_externally();
                            })),
                    ),
            )
            .child(
                div()
                    .id("standalone-video-stage")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(gpui_kit::rgb(0x0b0b0d))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let StandaloneMediaState::Video { engine, .. } = &this.state {
                            engine.toggle_play_pause();
                        }
                        this.start_video_poll_task(cx);
                        cx.notify();
                    }))
                    .child(if let Some(frame) = snap.frame {
                        img(frame)
                            .size_full()
                            .object_fit(ObjectFit::Contain)
                            .into_any_element()
                    } else if let Some(err) = &snap.error {
                        v_flex()
                            .items_center()
                            .gap_2()
                            .p_6()
                            .child(div().text_sm().text_color(theme.danger).child(err.clone()))
                            .into_any_element()
                    } else {
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child("Loading video…")
                            .into_any_element()
                    }),
            )
            .child(
                v_flex()
                    .w_full()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(theme.secondary.opacity(0.45))
                    .gap_2()
                    .child(render_seek_bar(
                        "standalone-video-seek",
                        frac,
                        6.0,
                        theme.border,
                        theme.accent,
                        move |f, _win, cx| {
                            let _ = weak_seek.update(cx, |this, cx| {
                                if let StandaloneMediaState::Video { engine, .. } = &this.state {
                                    let target =
                                        Duration::from_secs_f32(total_duration.as_secs_f32() * f);
                                    engine.seek(target);
                                }
                                this.start_video_poll_task(cx);
                                cx.notify();
                            });
                        },
                    ))
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_3()
                                    .child(
                                        Button::new("standalone-video-play")
                                            .small()
                                            .primary()
                                            .icon(Icon::default().path(if snap.playing {
                                                UiIcon::Pause.asset_path()
                                            } else {
                                                UiIcon::Play.asset_path()
                                            }))
                                            .label(if snap.playing { "Pause" } else { "Play" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let StandaloneMediaState::Video {
                                                    engine, ..
                                                } = &this.state
                                                {
                                                    engine.toggle_play_pause();
                                                }
                                                this.start_video_poll_task(cx);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div().text_xs().text_color(theme.muted_foreground).child(
                                            format!(
                                                "{} / {}",
                                                format_media_duration(snap.position),
                                                format_media_duration(snap.duration)
                                            ),
                                        ),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .w(px(160.0))
                                    .child(
                                        Button::new("standalone-video-mute")
                                            .xsmall()
                                            .ghost()
                                            .icon(Icon::default().path(
                                                if snap.muted || snap.volume <= 0.001 {
                                                    UiIcon::VolumeX.asset_path()
                                                } else {
                                                    UiIcon::Volume2.asset_path()
                                                },
                                            ))
                                            .tooltip(if snap.muted { "Unmute" } else { "Mute" })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let StandaloneMediaState::Video {
                                                    engine, ..
                                                } = &this.state
                                                {
                                                    engine.toggle_mute();
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(render_seek_bar(
                                        "standalone-video-vol",
                                        if snap.muted { 0.0 } else { snap.volume },
                                        4.0,
                                        theme.border,
                                        theme.foreground.opacity(0.8),
                                        move |f, _win, cx| {
                                            let _ = weak_vol.update(cx, |this, cx| {
                                                if let StandaloneMediaState::Video {
                                                    engine, ..
                                                } = &this.state
                                                {
                                                    engine.set_volume(f);
                                                }
                                                cx.notify();
                                            });
                                        },
                                    )),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for MediaViewerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.state {
            StandaloneMediaState::Empty => div().size_full().into_any_element(),
            StandaloneMediaState::Image {
                asset,
                frame_index,
                gif_playing,
                zoom,
            } => {
                let asset = asset.clone();
                let frame_index = *frame_index;
                let gif_playing = *gif_playing;
                let zoom = *zoom;
                self.render_image_viewer(&asset, frame_index, gif_playing, zoom, window, cx)
            }
            StandaloneMediaState::Audio { .. } => self.render_audio_viewer(cx),
            StandaloneMediaState::Video { .. } => self.render_video_viewer(cx),
            StandaloneMediaState::Error { message } => {
                let theme = cx.theme();
                let msg = message.clone();
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .child(
                        v_flex()
                            .items_center()
                            .gap_3()
                            .p_5()
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.secondary.opacity(0.4))
                            .child(div().text_sm().text_color(theme.danger).child(msg))
                            .child(
                                Button::new("media-error-open-external")
                                    .small()
                                    .ghost()
                                    .icon(Icon::default().path(UiIcon::ExternalLink.asset_path()))
                                    .label("Open externally")
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.open_current_externally();
                                    })),
                            ),
                    )
                    .into_any_element()
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Compact Inline Markdown Embed Card (Images, Animated GIFs, Audio, Video)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum InlineMediaEmbedEvent {
    EditSourceRequested { block_index: usize },
    OpenInTabRequested { path: String },
}

enum InlineMediaContent {
    Missing,
    Image {
        asset: DecodedImageAsset,
        frame_index: usize,
        gif_playing: bool,
    },
    Audio {
        engine: Box<AudioPlayerEngine>,
    },
    Video {
        engine: VideoPlayerEngine,
        last_frame_seq: u64,
    },
    Error(String),
}

/// Interactive media embed rendered inline inside Markdown Write (inactive blocks) and Read views.
pub struct InlineMediaEmbedView {
    block_index: usize,
    spec: MediaEmbedSpec,
    resolved_path: Option<PathBuf>,
    read_only: bool,
    content: InlineMediaContent,
    playback_task: Option<Task<()>>,
}

impl EventEmitter<InlineMediaEmbedEvent> for InlineMediaEmbedView {}

impl InlineMediaEmbedView {
    pub fn new(
        block_index: usize,
        spec: MediaEmbedSpec,
        resolved_path: Option<PathBuf>,
        read_only: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            block_index,
            spec: spec.clone(),
            resolved_path: None,
            read_only,
            content: InlineMediaContent::Missing,
            playback_task: None,
        };
        view.load(spec, resolved_path, read_only, cx);
        view
    }

    pub fn matches(
        &self,
        spec: &MediaEmbedSpec,
        resolved_path: Option<&PathBuf>,
        read_only: bool,
    ) -> bool {
        self.spec == *spec
            && self.resolved_path.as_ref() == resolved_path
            && self.read_only == read_only
    }

    pub fn sync(
        &mut self,
        block_index: usize,
        spec: MediaEmbedSpec,
        resolved_path: Option<PathBuf>,
        read_only: bool,
        cx: &mut Context<Self>,
    ) {
        self.block_index = block_index;
        if self.matches(&spec, resolved_path.as_ref(), read_only) {
            return;
        }
        self.load(spec, resolved_path, read_only, cx);
    }

    fn load(
        &mut self,
        spec: MediaEmbedSpec,
        resolved_path: Option<PathBuf>,
        read_only: bool,
        cx: &mut Context<Self>,
    ) {
        self.playback_task = None;
        self.spec = spec;
        self.resolved_path = resolved_path.clone();
        self.read_only = read_only;

        let Some(path) = resolved_path else {
            self.content = InlineMediaContent::Missing;
            cx.notify();
            return;
        };

        match self.spec.kind {
            MediaEmbedKind::Image | MediaEmbedKind::Gif => match decode_image_file(&path) {
                Ok(asset) => {
                    let is_animated = asset.is_animated();
                    self.content = InlineMediaContent::Image {
                        asset,
                        frame_index: 0,
                        gif_playing: is_animated,
                    };
                    if is_animated {
                        self.start_gif_timer(cx);
                    }
                }
                Err(err) => {
                    self.content = InlineMediaContent::Error(err);
                }
            },
            MediaEmbedKind::Audio => match AudioPlayerEngine::open(path) {
                Ok(engine) => {
                    self.content = InlineMediaContent::Audio {
                        engine: Box::new(engine),
                    };
                }
                Err(err) => {
                    self.content = InlineMediaContent::Error(err);
                }
            },
            MediaEmbedKind::Video => {
                let engine = VideoPlayerEngine::open(path);
                self.content = InlineMediaContent::Video {
                    engine,
                    last_frame_seq: 0,
                };
                self.start_video_poll_task(cx);
            }
        }
        cx.notify();
    }

    fn start_gif_timer(&mut self, cx: &mut Context<Self>) {
        self.playback_task = Some(cx.spawn(async move |weak, cx| {
            loop {
                let next_delay = weak
                    .update(cx, |this, _| match &this.content {
                        InlineMediaContent::Image {
                            asset,
                            frame_index,
                            gif_playing: true,
                        } if asset.is_animated() => Some(asset.delay_at(*frame_index)),
                        _ => None,
                    })
                    .ok()
                    .flatten();
                let Some(delay) = next_delay else {
                    break;
                };
                cx.background_executor().timer(delay).await;
                let keep_going = weak
                    .update(cx, |this, cx| {
                        if let InlineMediaContent::Image {
                            asset,
                            frame_index,
                            gif_playing: true,
                        } = &mut this.content
                            && asset.is_animated()
                        {
                            *frame_index = (*frame_index + 1) % asset.frame_count();
                            cx.notify();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    fn start_audio_poll_task(&mut self, cx: &mut Context<Self>) {
        self.playback_task = Some(cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(90))
                    .await;
                let keep_going = weak
                    .update(cx, |this, cx| {
                        if let InlineMediaContent::Audio { engine } = &mut this.content {
                            let snap = engine.poll_snapshot();
                            cx.notify();
                            snap.playing
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    fn start_video_poll_task(&mut self, cx: &mut Context<Self>) {
        self.playback_task = Some(cx.spawn(async move |weak, cx| {
            let mut idle_ticks = 0u32;
            loop {
                let interval = if idle_ticks < 20 {
                    Duration::from_millis(16)
                } else {
                    Duration::from_millis(60)
                };
                cx.background_executor().timer(interval).await;
                let keep_going = weak
                    .update(cx, |this, cx| {
                        if let InlineMediaContent::Video {
                            engine,
                            last_frame_seq,
                        } = &mut this.content
                        {
                            let snap = engine.snapshot();
                            let frame_changed = snap.frame_seq != *last_frame_seq;
                            if frame_changed {
                                *last_frame_seq = snap.frame_seq;
                            }
                            if snap.playing || frame_changed || snap.error.is_some() {
                                cx.notify();
                            }
                            if snap.playing {
                                idle_ticks = 0;
                                true
                            } else if snap.frame.is_none()
                                && snap.error.is_none()
                                && idle_ticks < 60
                            {
                                idle_ticks += 1;
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        }));
    }

    fn display_label(&self) -> String {
        if let Some(alt) = &self.spec.alt
            && !alt.is_empty()
        {
            return alt.clone();
        }
        self.resolved_path
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| self.spec.target.clone())
    }

    fn render_action_buttons(&self, id_prefix: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let block_index = self.block_index;
        let open_path = self
            .resolved_path
            .as_ref()
            .map(|p| p.to_string_lossy().replace('\\', "/"));

        h_flex()
            .items_center()
            .gap_1()
            .children(open_path.map(|path| {
                Button::new((id_prefix, block_index * 10 + 1))
                    .xsmall()
                    .ghost()
                    .icon(Icon::default().path(UiIcon::Maximize.asset_path()))
                    .tooltip("Open media tab")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(InlineMediaEmbedEvent::OpenInTabRequested { path: path.clone() });
                    }))
            }))
            .when(!self.read_only, |row| {
                row.child(
                    Button::new((id_prefix, block_index * 10 + 2))
                        .xsmall()
                        .ghost()
                        .icon(Icon::default().path(UiIcon::Edit.asset_path()))
                        .tooltip("Edit Markdown embed")
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(InlineMediaEmbedEvent::EditSourceRequested { block_index });
                        })),
                )
            })
            .into_any_element()
    }
}

impl Render for InlineMediaEmbedView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let label = self.display_label();
        let block_idx = self.block_index;

        match &mut self.content {
            InlineMediaContent::Missing => h_flex()
                .w_full()
                .px_3()
                .py_2p5()
                .rounded_lg()
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary.opacity(0.35))
                .justify_between()
                .items_center()
                .gap_2()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            Icon::default()
                                .path(UiIcon::Warning.asset_path())
                                .size(px(14.0))
                                .text_color(theme.warning),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .child(format!("Media not found: {}", self.spec.target)),
                        ),
                )
                .child(self.render_action_buttons("inline-missing", cx))
                .into_any_element(),

            InlineMediaContent::Error(err) => {
                let err_text = err.clone();
                h_flex()
                    .w_full()
                    .px_3()
                    .py_2p5()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary.opacity(0.35))
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.danger)
                            .truncate()
                            .child(err_text),
                    )
                    .child(self.render_action_buttons("inline-err", cx))
                    .into_any_element()
            }

            InlineMediaContent::Image {
                asset,
                frame_index,
                gif_playing,
            } => {
                let is_animated = asset.is_animated();
                let gif_is_playing = *gif_playing;
                let frame = asset.frame_at(*frame_index);
                let max_w = self.spec.width_hint.unwrap_or(680.0).clamp(80.0, 1200.0);
                let natural_w = asset.width.max(1) as f32;
                let natural_h = asset.height.max(1) as f32;
                let scale = (max_w / natural_w).min(520.0 / natural_h).min(1.0);
                let draw_w = (natural_w * scale).max(24.0);
                let draw_h = (natural_h * scale).max(24.0);
                let dims_label = if is_animated {
                    format!(
                        "{} • {}×{} • {}f",
                        asset.format_label,
                        asset.width,
                        asset.height,
                        asset.frame_count()
                    )
                } else {
                    format!("{} • {}×{}", asset.format_label, asset.width, asset.height)
                };

                v_flex()
                    .w_full()
                    .gap_1p5()
                    .my_1()
                    .child(
                        div()
                            .w(px(draw_w))
                            .max_w_full()
                            .rounded_lg()
                            .overflow_hidden()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.secondary.opacity(0.25))
                            .children(frame.map(|render_img| {
                                img(render_img)
                                    .w(px(draw_w))
                                    .h(px(draw_h))
                                    .max_w_full()
                                    .object_fit(ObjectFit::Contain)
                            })),
                    )
                    .child(
                        h_flex()
                            .w(px(draw_w))
                            .max_w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .truncate()
                                            .child(label),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground.opacity(0.75))
                                            .child(dims_label),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .when(is_animated, |row| {
                                        row.child(
                                            Button::new(("inline-gif-play", block_idx))
                                                .xsmall()
                                                .ghost()
                                                .icon(Icon::default().path(if gif_is_playing {
                                                    UiIcon::Pause.asset_path()
                                                } else {
                                                    UiIcon::Play.asset_path()
                                                }))
                                                .tooltip(if gif_is_playing {
                                                    "Pause GIF"
                                                } else {
                                                    "Play GIF"
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    let start = if let InlineMediaContent::Image {
                                                        gif_playing,
                                                        ..
                                                    } = &mut this.content
                                                    {
                                                        *gif_playing = !*gif_playing;
                                                        *gif_playing
                                                    } else {
                                                        false
                                                    };
                                                    if start {
                                                        this.start_gif_timer(cx);
                                                    } else {
                                                        this.playback_task = None;
                                                    }
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .child(self.render_action_buttons("inline-img", cx)),
                            ),
                    )
                    .into_any_element()
            }

            InlineMediaContent::Audio { engine } => {
                let snap = engine.poll_snapshot();
                let dur_secs = snap.duration.as_secs_f32();
                let frac = if dur_secs > 0.001 {
                    (snap.position.as_secs_f32() / dur_secs).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let total_duration = snap.duration;
                let weak_seek = cx.entity().downgrade();

                v_flex()
                    .w_full()
                    .max_w(px(560.0))
                    .p_3()
                    .my_1()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary.opacity(0.4))
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(
                                        Icon::default()
                                            .path(UiIcon::Music.asset_path())
                                            .size(px(14.0))
                                            .text_color(theme.accent),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(theme.foreground)
                                            .truncate()
                                            .child(label),
                                    ),
                            )
                            .child(self.render_action_buttons("inline-audio", cx)),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2p5()
                            .child(
                                Button::new(("inline-audio-play", block_idx))
                                    .xsmall()
                                    .primary()
                                    .icon(Icon::default().path(if snap.playing {
                                        UiIcon::Pause.asset_path()
                                    } else {
                                        UiIcon::Play.asset_path()
                                    }))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        let playing_now =
                                            if let InlineMediaContent::Audio { engine } =
                                                &mut this.content
                                            {
                                                engine.toggle_play_pause();
                                                engine.poll_snapshot().playing
                                            } else {
                                                false
                                            };
                                        if playing_now {
                                            this.start_audio_poll_task(cx);
                                        } else {
                                            this.playback_task = None;
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(render_seek_bar(
                                ("inline-audio-seek", block_idx),
                                frac,
                                5.0,
                                theme.border,
                                theme.accent,
                                move |f, _win, cx| {
                                    let _ = weak_seek.update(cx, |this, cx| {
                                        if let InlineMediaContent::Audio { engine } =
                                            &mut this.content
                                        {
                                            let target = Duration::from_secs_f32(
                                                total_duration.as_secs_f32() * f,
                                            );
                                            engine.seek(target);
                                            cx.notify();
                                        }
                                    });
                                },
                            ))
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                SharedString::from(format!(
                                    "{} / {}",
                                    format_media_duration(snap.position),
                                    format_media_duration(snap.duration)
                                )),
                            ))
                            .child(
                                Button::new(("inline-audio-mute", block_idx))
                                    .xsmall()
                                    .ghost()
                                    .icon(Icon::default().path(
                                        if snap.muted || snap.volume <= 0.001 {
                                            UiIcon::VolumeX.asset_path()
                                        } else {
                                            UiIcon::Volume2.asset_path()
                                        },
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        if let InlineMediaContent::Audio { engine } =
                                            &mut this.content
                                        {
                                            engine.toggle_mute();
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    .into_any_element()
            }

            InlineMediaContent::Video { engine, .. } => {
                let snap = engine.snapshot();
                let dur_secs = snap.duration.as_secs_f32();
                let frac = if dur_secs > 0.001 {
                    (snap.position.as_secs_f32() / dur_secs).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let total_duration = snap.duration;
                let weak_seek = cx.entity().downgrade();
                let card_w = self.spec.width_hint.unwrap_or(640.0).clamp(240.0, 960.0);
                let stage_h = if snap.width > 0 && snap.height > 0 {
                    (card_w * (snap.height as f32 / snap.width as f32)).clamp(160.0, 420.0)
                } else {
                    320.0
                };

                v_flex()
                    .w(px(card_w))
                    .max_w_full()
                    .my_1()
                    .rounded_lg()
                    .overflow_hidden()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary.opacity(0.4))
                    .child(
                        div()
                            .id(("inline-video-stage", block_idx))
                            .w_full()
                            .h(px(stage_h))
                            .bg(gpui_kit::rgb(0x0b0b0d))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                if let InlineMediaContent::Video { engine, .. } = &this.content {
                                    engine.toggle_play_pause();
                                }
                                this.start_video_poll_task(cx);
                                cx.notify();
                            }))
                            .child(if let Some(frame) = snap.frame {
                                img(frame)
                                    .size_full()
                                    .object_fit(ObjectFit::Contain)
                                    .into_any_element()
                            } else if let Some(err) = snap.error {
                                div()
                                    .px_4()
                                    .text_xs()
                                    .text_color(theme.danger)
                                    .child(err)
                                    .into_any_element()
                            } else {
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Loading video…")
                                    .into_any_element()
                            }),
                    )
                    .child(
                        v_flex()
                            .px_3()
                            .py_2()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Button::new(("inline-video-play", block_idx))
                                            .xsmall()
                                            .primary()
                                            .icon(Icon::default().path(if snap.playing {
                                                UiIcon::Pause.asset_path()
                                            } else {
                                                UiIcon::Play.asset_path()
                                            }))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                if let InlineMediaContent::Video {
                                                    engine, ..
                                                } = &this.content
                                                {
                                                    engine.toggle_play_pause();
                                                }
                                                this.start_video_poll_task(cx);
                                                cx.notify();
                                            })),
                                    )
                                    .child(render_seek_bar(
                                        ("inline-video-seek", block_idx),
                                        frac,
                                        5.0,
                                        theme.border,
                                        theme.accent,
                                        move |f, _win, cx| {
                                            let _ = weak_seek.update(cx, |this, cx| {
                                                if let InlineMediaContent::Video {
                                                    engine, ..
                                                } = &this.content
                                                {
                                                    let target = Duration::from_secs_f32(
                                                        total_duration.as_secs_f32() * f,
                                                    );
                                                    engine.seek(target);
                                                }
                                                this.start_video_poll_task(cx);
                                                cx.notify();
                                            });
                                        },
                                    ))
                                    .child(
                                        div().text_xs().text_color(theme.muted_foreground).child(
                                            format!(
                                                "{} / {}",
                                                format_media_duration(snap.position),
                                                format_media_duration(snap.duration)
                                            ),
                                        ),
                                    )
                                    .child(
                                        Button::new(("inline-video-mute", block_idx))
                                            .xsmall()
                                            .ghost()
                                            .icon(Icon::default().path(
                                                if snap.muted || snap.volume <= 0.001 {
                                                    UiIcon::VolumeX.asset_path()
                                                } else {
                                                    UiIcon::Volume2.asset_path()
                                                },
                                            ))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                if let InlineMediaContent::Video {
                                                    engine, ..
                                                } = &this.content
                                                {
                                                    engine.toggle_mute();
                                                }
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_1p5()
                                            .min_w_0()
                                            .child(
                                                Icon::default()
                                                    .path(UiIcon::Film.asset_path())
                                                    .size(px(12.0))
                                                    .text_color(theme.muted_foreground),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .truncate()
                                                    .child(label),
                                            ),
                                    )
                                    .child(self.render_action_buttons("inline-video", cx)),
                            ),
                    )
                    .into_any_element()
            }
        }
    }
}
