//! Native in-app media decoding and playback engines:
//! - Static images (PNG, WebP, JPEG/JPG) and animated GIF frame extraction (`DecodedImageAsset`)
//! - Audio playback (`AudioPlayerEngine`, MP3 & WAV via `rodio 0.23` / `symphonia`)
//! - Windows native MP4 video + synchronized audio playback (`VideoPlayerEngine`,
//!   Windows Media Foundation `IMFSourceReader` -> BGRA `RenderImage` + `rodio` audio sync)

use gpui_kit::RenderImage;
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, Frame, ImageReader, RgbaImage};
use smallvec::smallvec;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Image & Animated GIF Decoding + Zoom State
// ---------------------------------------------------------------------------

pub const MIN_IMAGE_ZOOM: f32 = 0.10;
pub const MAX_IMAGE_ZOOM: f32 = 8.00;
const ZOOM_STEP_FACTOR: f32 = 1.25;

/// Zoom mode for the standalone image & animated GIF viewer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ImageZoomMode {
    Fit,
    Scale(f32),
}

impl ImageZoomMode {
    pub fn zoom_in(self) -> Self {
        let base = match self {
            Self::Fit => 1.0,
            Self::Scale(s) => s,
        };
        Self::Scale((base * ZOOM_STEP_FACTOR).clamp(MIN_IMAGE_ZOOM, MAX_IMAGE_ZOOM))
    }

    pub fn zoom_out(self) -> Self {
        let base = match self {
            Self::Fit => 1.0,
            Self::Scale(s) => s,
        };
        Self::Scale((base / ZOOM_STEP_FACTOR).clamp(MIN_IMAGE_ZOOM, MAX_IMAGE_ZOOM))
    }

    pub fn actual_size() -> Self {
        Self::Scale(1.0)
    }

    pub fn label(self) -> String {
        match self {
            Self::Fit => "Fit".to_string(),
            Self::Scale(s) => format!("{}%", (s * 100.0).round() as u32),
        }
    }

    /// Compute rendered pixel dimensions `(w, h)` for a natural image size within a viewport.
    pub fn rendered_size(
        self,
        natural_w: u32,
        natural_h: u32,
        viewport_w: f32,
        viewport_h: f32,
    ) -> (f32, f32) {
        let nw = (natural_w.max(1)) as f32;
        let nh = (natural_h.max(1)) as f32;
        match self {
            Self::Fit => {
                let vw = viewport_w.max(64.0);
                let vh = viewport_h.max(64.0);
                let scale = (vw / nw).min(vh / nh).min(1.0);
                ((nw * scale).max(1.0), (nh * scale).max(1.0))
            }
            Self::Scale(s) => {
                let clamped = s.clamp(MIN_IMAGE_ZOOM, MAX_IMAGE_ZOOM);
                ((nw * clamped).max(1.0), (nh * clamped).max(1.0))
            }
        }
    }
}

/// Decoded static image or animated GIF ready for GPUI rendering.
#[derive(Clone)]
pub struct DecodedImageAsset {
    pub frames: Vec<Arc<RenderImage>>,
    pub delays: Vec<Duration>,
    pub width: u32,
    pub height: u32,
    pub file_size: u64,
    pub format_label: String,
}

impl DecodedImageAsset {
    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub fn frame_at(&self, index: usize) -> Option<Arc<RenderImage>> {
        self.frames.get(index % self.frames.len().max(1)).cloned()
    }

    pub fn delay_at(&self, index: usize) -> Duration {
        self.delays
            .get(index % self.delays.len().max(1))
            .copied()
            .unwrap_or(Duration::from_millis(100))
    }
}

/// Convert an `RgbaImage` (R, G, B, A) into a GPUI `RenderImage` (B, G, R, A).
pub fn rgba_image_to_render_image(mut rgba: RgbaImage) -> Arc<RenderImage> {
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec![Frame::new(rgba)]))
}

/// Convert a BGRA byte buffer (`width * height * 4`) into a GPUI `RenderImage`.
pub fn bgra_bytes_to_render_image(
    width: u32,
    height: u32,
    bgra: Vec<u8>,
) -> Option<Arc<RenderImage>> {
    let img = RgbaImage::from_raw(width, height, bgra)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(img)])))
}

/// Decode a `.png`, `.webp`, `.jpeg`, `.jpg`, or animated `.gif` file into BGRA `RenderImage` frames.
pub fn decode_image_file(path: &Path) -> Result<DecodedImageAsset, String> {
    let file_size = std::fs::metadata(path)
        .map_err(|e| format!("Could not read image metadata '{}': {e}", path.display()))?
        .len();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    if ext == "gif" {
        return decode_gif_file(path, file_size);
    }

    let reader = ImageReader::open(path)
        .map_err(|e| format!("Could not open image '{}': {e}", path.display()))?
        .with_guessed_format()
        .map_err(|e| format!("Could not detect image format '{}': {e}", path.display()))?;
    let format_label = reader
        .format()
        .map(|f| format!("{f:?}").to_ascii_uppercase())
        .unwrap_or_else(|| ext.to_ascii_uppercase());
    let dynamic = reader
        .decode()
        .map_err(|e| format!("Could not decode image '{}': {e}", path.display()))?;
    let rgba = dynamic.to_rgba8();
    let (width, height) = rgba.dimensions();
    let render = rgba_image_to_render_image(rgba);

    Ok(DecodedImageAsset {
        frames: vec![render],
        delays: vec![Duration::from_millis(100)],
        width,
        height,
        file_size,
        format_label,
    })
}

fn decode_gif_file(path: &Path, file_size: u64) -> Result<DecodedImageAsset, String> {
    const MAX_GIF_FRAMES: usize = 600;
    let file =
        File::open(path).map_err(|e| format!("Could not open GIF '{}': {e}", path.display()))?;
    let decoder = GifDecoder::new(BufReader::new(file))
        .map_err(|e| format!("Could not parse GIF '{}': {e}", path.display()))?;
    let raw_frames = decoder
        .into_frames()
        .take(MAX_GIF_FRAMES)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Could not decode GIF frames '{}': {e}", path.display()))?;
    if raw_frames.is_empty() {
        return Err(format!("GIF '{}' contains no frames", path.display()));
    }
    let (width, height) = raw_frames[0].buffer().dimensions();
    let mut frames = Vec::with_capacity(raw_frames.len());
    let mut delays = Vec::with_capacity(raw_frames.len());

    for frame in raw_frames {
        let (numer, denom) = frame.delay().numer_denom_ms();
        let ms = match numer.checked_div(denom) {
            None | Some(0) => 100,
            Some(computed) => computed.max(16),
        };
        delays.push(Duration::from_millis(ms as u64));
        frames.push(rgba_image_to_render_image(frame.into_buffer()));
    }

    Ok(DecodedImageAsset {
        frames,
        delays,
        width,
        height,
        file_size,
        format_label: "GIF".to_string(),
    })
}

// ---------------------------------------------------------------------------
// Time Formatting Helper
// ---------------------------------------------------------------------------

pub fn format_media_duration(duration: Duration) -> String {
    let total_secs = duration.as_secs();
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

// ---------------------------------------------------------------------------
// Audio Metadata & Playback Engine (MP3 & WAV via `rodio 0.23`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioMetadata {
    pub sample_rate: u32,
    pub channels: u16,
    pub duration: Option<Duration>,
    pub file_size: u64,
    pub format_label: String,
}

/// Probe an `.mp3` or `.wav` (or `.mp4` audio track) file for duration and stream parameters
/// without opening an OS audio output device (safe in headless tests!).
pub fn probe_audio_metadata(path: &Path) -> Result<AudioMetadata, String> {
    use rodio::Source as _;

    let file_size = std::fs::metadata(path)
        .map_err(|e| format!("Could not read audio file '{}': {e}", path.display()))?
        .len();
    let file = File::open(path)
        .map_err(|e| format!("Could not open audio file '{}': {e}", path.display()))?;
    let decoder = rodio::Decoder::try_from(file)
        .map_err(|e| format!("Could not decode audio '{}': {e}", path.display()))?;
    let sample_rate = decoder.sample_rate().get();
    let channels = decoder.channels().get();
    let duration = decoder.total_duration();
    let format_label = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "AUDIO".to_string());

    Ok(AudioMetadata {
        sample_rate,
        channels,
        duration,
        file_size,
        format_label,
    })
}

#[derive(Debug, Clone)]
pub struct PlaybackSnapshot {
    pub playing: bool,
    pub position: Duration,
    pub duration: Duration,
    pub volume: f32,
    pub muted: bool,
    pub ended: bool,
    pub error: Option<String>,
}

/// Dedicated audio playback controller with clean `Drop` teardown.
pub struct AudioPlayerEngine {
    path: PathBuf,
    metadata: AudioMetadata,
    sink: Option<rodio::MixerDeviceSink>,
    player: Option<rodio::Player>,
    playing: bool,
    position: Duration,
    volume: f32,
    muted: bool,
    ended: bool,
    error: Option<String>,
}

impl AudioPlayerEngine {
    /// Open and probe an audio file (lazy audio device initialization on first `play()`).
    pub fn open(path: PathBuf) -> Result<Self, String> {
        let metadata = probe_audio_metadata(&path)?;
        Ok(Self {
            path,
            metadata,
            sink: None,
            player: None,
            playing: false,
            position: Duration::ZERO,
            volume: 0.85,
            muted: false,
            ended: false,
            error: None,
        })
    }

    pub fn metadata(&self) -> &AudioMetadata {
        &self.metadata
    }

    fn ensure_backend_loaded(&mut self, start_at: Duration) -> Result<(), String> {
        if self.sink.is_none() {
            let mut sink = rodio::DeviceSinkBuilder::open_default_sink()
                .map_err(|e| format!("Audio output device unavailable: {e}"))?;
            sink.log_on_drop(false);
            let player = rodio::Player::connect_new(sink.mixer());
            self.sink = Some(sink);
            self.player = Some(player);
        }

        let player = self
            .player
            .as_ref()
            .ok_or_else(|| "Audio player not initialized".to_string())?;
        player.clear();
        let file = File::open(&self.path)
            .map_err(|e| format!("Could not open audio file '{}': {e}", self.path.display()))?;
        let decoder = rodio::Decoder::try_from(file)
            .map_err(|e| format!("Could not decode audio '{}': {e}", self.path.display()))?;
        player.set_volume(if self.muted { 0.0 } else { self.volume });
        player.pause();
        player.append(decoder);
        if start_at > Duration::ZERO {
            let _ = player.try_seek(start_at);
        }
        self.position = start_at;
        self.ended = false;
        Ok(())
    }

    pub fn play(&mut self) {
        self.error = None;
        let needs_reload =
            self.player.is_none() || self.ended || self.player.as_ref().is_some_and(|p| p.empty());
        if needs_reload {
            let start = if self.ended {
                Duration::ZERO
            } else {
                self.position
            };
            if let Err(err) = self.ensure_backend_loaded(start) {
                self.error = Some(err);
                self.playing = false;
                return;
            }
        }
        if let Some(player) = &self.player {
            player.set_volume(if self.muted { 0.0 } else { self.volume });
            player.play();
            self.playing = true;
            self.ended = false;
        }
    }

    pub fn pause(&mut self) {
        if let Some(player) = &self.player {
            self.position = player.get_pos();
            player.pause();
        }
        self.playing = false;
    }

    pub fn toggle_play_pause(&mut self) {
        if self.playing {
            self.pause();
        } else {
            self.play();
        }
    }

    pub fn seek(&mut self, target: Duration) {
        let clamped = self
            .metadata
            .duration
            .map(|d| target.min(d))
            .unwrap_or(target);
        self.position = clamped;
        self.ended = false;
        let was_playing = self.playing;
        if let Some(player) = &self.player {
            let need_reload = player.empty() || player.try_seek(clamped).is_err();
            if need_reload && let Err(err) = self.ensure_backend_loaded(clamped) {
                self.error = Some(err);
                self.playing = false;
                return;
            }
            if was_playing && let Some(p) = &self.player {
                p.play();
            }
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        if self.volume > 0.0 {
            self.muted = false;
        }
        if let Some(player) = &self.player {
            player.set_volume(if self.muted { 0.0 } else { self.volume });
        }
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        if let Some(player) = &self.player {
            player.set_volume(if self.muted { 0.0 } else { self.volume });
        }
    }

    pub fn stop(&mut self) {
        if let Some(player) = self.player.take() {
            player.stop();
        }
        if let Some(mut sink) = self.sink.take() {
            sink.log_on_drop(false);
        }
        self.playing = false;
    }

    pub fn poll_snapshot(&mut self) -> PlaybackSnapshot {
        if let Some(player) = &self.player
            && self.playing
        {
            if player.empty() {
                self.playing = false;
                self.ended = true;
                if let Some(dur) = self.metadata.duration {
                    self.position = dur;
                }
            } else {
                self.position = player.get_pos();
            }
        }
        let duration = self
            .metadata
            .duration
            .unwrap_or(self.position)
            .max(self.position);
        PlaybackSnapshot {
            playing: self.playing,
            position: self.position,
            duration,
            volume: self.volume,
            muted: self.muted,
            ended: self.ended,
            error: self.error.clone(),
        }
    }
}

impl Drop for AudioPlayerEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---------------------------------------------------------------------------
// Video Playback Engine (Windows Media Foundation MP4 + Synced Rodio Audio)
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct VideoFrameSnapshot {
    pub frame: Option<Arc<RenderImage>>,
    pub frame_seq: u64,
    pub width: u32,
    pub height: u32,
    pub file_size: u64,
    pub playing: bool,
    pub position: Duration,
    pub duration: Duration,
    pub volume: f32,
    pub muted: bool,
    pub has_audio: bool,
    pub ended: bool,
    pub error: Option<String>,
}

enum VideoCommand {
    Play,
    Pause,
    Seek(Duration),
    SetVolume(f32),
    SetMuted(bool),
    Shutdown,
}

struct VideoSharedState {
    frame: Option<Arc<RenderImage>>,
    frame_seq: u64,
    width: u32,
    height: u32,
    file_size: u64,
    playing: bool,
    position: Duration,
    duration: Duration,
    volume: f32,
    muted: bool,
    has_audio: bool,
    ended: bool,
    error: Option<String>,
}

/// Native MP4 video player (Windows Media Foundation `IMFSourceReader` + `rodio` audio sync).
pub struct VideoPlayerEngine {
    shared: Arc<Mutex<VideoSharedState>>,
    tx: Option<Sender<VideoCommand>>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl VideoPlayerEngine {
    pub fn open(path: PathBuf) -> Self {
        let file_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let shared = Arc::new(Mutex::new(VideoSharedState {
            frame: None,
            frame_seq: 0,
            width: 0,
            height: 0,
            file_size,
            playing: false,
            position: Duration::ZERO,
            duration: Duration::ZERO,
            volume: 0.85,
            muted: false,
            has_audio: false,
            ended: false,
            error: None,
        }));
        let stop_flag = Arc::new(AtomicBool::new(false));

        #[cfg(windows)]
        {
            let (tx, rx) = mpsc::channel();
            let shared_bg = shared.clone();
            let stop_bg = stop_flag.clone();
            let worker = std::thread::Builder::new()
                .name("collectives-mp4-player".to_string())
                .spawn(move || {
                    windows_mf::run_video_worker(path, shared_bg, stop_bg, rx);
                })
                .ok();
            Self {
                shared,
                tx: Some(tx),
                stop_flag,
                worker,
            }
        }

        #[cfg(not(windows))]
        {
            if let Ok(mut st) = shared.lock() {
                st.error = Some(
                    "In-app MP4 playback is currently supported on Windows. Use 'Open externally' to play this video."
                        .to_string(),
                );
            }
            Self {
                shared,
                tx: None,
                stop_flag,
                worker: None,
            }
        }
    }

    pub fn play(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(VideoCommand::Play);
        }
    }

    pub fn pause(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(VideoCommand::Pause);
        }
    }

    pub fn toggle_play_pause(&self) {
        let is_playing = self.shared.lock().map(|s| s.playing).unwrap_or(false);
        if is_playing {
            self.pause();
        } else {
            self.play();
        }
    }

    pub fn seek(&self, pos: Duration) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(VideoCommand::Seek(pos));
        }
    }

    pub fn set_volume(&self, volume: f32) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(VideoCommand::SetVolume(volume.clamp(0.0, 1.0)));
        }
    }

    pub fn toggle_mute(&self) {
        let muted = self.shared.lock().map(|s| s.muted).unwrap_or(false);
        if let Some(tx) = &self.tx {
            let _ = tx.send(VideoCommand::SetMuted(!muted));
        }
    }

    pub fn snapshot(&self) -> VideoFrameSnapshot {
        match self.shared.lock() {
            Ok(st) => VideoFrameSnapshot {
                frame: st.frame.clone(),
                frame_seq: st.frame_seq,
                width: st.width,
                height: st.height,
                file_size: st.file_size,
                playing: st.playing,
                position: st.position,
                duration: st.duration,
                volume: st.volume,
                muted: st.muted,
                has_audio: st.has_audio,
                ended: st.ended,
                error: st.error.clone(),
            },
            Err(_) => VideoFrameSnapshot {
                frame: None,
                frame_seq: 0,
                width: 0,
                height: 0,
                file_size: 0,
                playing: false,
                position: Duration::ZERO,
                duration: Duration::ZERO,
                volume: 0.85,
                muted: false,
                has_audio: false,
                ended: false,
                error: Some("Video player state lock error".into()),
            },
        }
    }

    pub fn shutdown(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(VideoCommand::Shutdown);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for VideoPlayerEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(windows)]
mod windows_mf {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Media::MediaFoundation::{
        IMFAttributes, IMFSourceReader, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
        MF_MT_SUBTYPE, MF_PD_DURATION, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
        MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
        MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION,
        MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video,
        MFSTARTUP_NOSOCKET, MFShutdown, MFStartup, MFVideoFormat_RGB32,
    };
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows::core::{GUID, PCWSTR};

    struct ComMfGuard {
        com_ok: bool,
        mf_ok: bool,
    }

    impl Drop for ComMfGuard {
        fn drop(&mut self) {
            unsafe {
                if self.mf_ok {
                    let _ = MFShutdown();
                }
                if self.com_ok {
                    CoUninitialize();
                }
            }
        }
    }

    struct SyncedAudio {
        path: PathBuf,
        sink: Option<rodio::MixerDeviceSink>,
        player: Option<rodio::Player>,
        available: bool,
        volume: f32,
        muted: bool,
    }

    impl SyncedAudio {
        fn probe(path: PathBuf) -> Self {
            let available = File::open(&path)
                .ok()
                .and_then(|f| rodio::Decoder::try_from(f).ok())
                .is_some();
            Self {
                path,
                sink: None,
                player: None,
                available,
                volume: 0.85,
                muted: false,
            }
        }

        fn load_at(&mut self, pos: Duration, play_now: bool) {
            if !self.available {
                return;
            }
            if self.sink.is_none() {
                if let Ok(mut sink) = rodio::DeviceSinkBuilder::open_default_sink() {
                    sink.log_on_drop(false);
                    let player = rodio::Player::connect_new(sink.mixer());
                    self.sink = Some(sink);
                    self.player = Some(player);
                } else {
                    self.available = false;
                    return;
                }
            }
            if let Some(player) = &self.player {
                player.clear();
                if let Ok(file) = File::open(&self.path)
                    && let Ok(decoder) = rodio::Decoder::try_from(file)
                {
                    player.set_volume(if self.muted { 0.0 } else { self.volume });
                    player.pause();
                    player.append(decoder);
                    if pos > Duration::ZERO {
                        let _ = player.try_seek(pos);
                    }
                    if play_now {
                        player.play();
                    }
                }
            }
        }

        fn play(&mut self, pos: Duration) {
            if !self.available {
                return;
            }
            let needs_load =
                self.player.is_none() || self.player.as_ref().is_some_and(|p| p.empty());
            if needs_load {
                self.load_at(pos, true);
            } else if let Some(player) = &self.player {
                player.set_volume(if self.muted { 0.0 } else { self.volume });
                player.play();
            }
        }

        fn pause(&mut self) {
            if let Some(player) = &self.player {
                player.pause();
            }
        }

        fn seek(&mut self, pos: Duration, playing: bool) {
            if !self.available {
                return;
            }
            if let Some(player) = &self.player
                && !player.empty()
                && player.try_seek(pos).is_ok()
            {
                if playing {
                    player.play();
                } else {
                    player.pause();
                }
                return;
            }
            self.load_at(pos, playing);
        }

        fn set_volume(&mut self, vol: f32) {
            self.volume = vol.clamp(0.0, 1.0);
            if self.volume > 0.0 {
                self.muted = false;
            }
            if let Some(player) = &self.player {
                player.set_volume(if self.muted { 0.0 } else { self.volume });
            }
        }

        fn set_muted(&mut self, muted: bool) {
            self.muted = muted;
            if let Some(player) = &self.player {
                player.set_volume(if self.muted { 0.0 } else { self.volume });
            }
        }

        fn current_pos(&self) -> Option<Duration> {
            let player = self.player.as_ref()?;
            if player.empty() {
                None
            } else {
                Some(player.get_pos())
            }
        }

        fn stop(&mut self) {
            if let Some(player) = self.player.take() {
                player.stop();
            }
            if let Some(mut sink) = self.sink.take() {
                sink.log_on_drop(false);
            }
        }
    }

    impl Drop for SyncedAudio {
        fn drop(&mut self) {
            self.stop();
        }
    }

    fn read_video_format(reader: &IMFSourceReader) -> Result<(u32, u32, i32), String> {
        unsafe {
            let current = reader
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
                .map_err(|e| format!("Failed to read video media type: {e}"))?;
            let frame_size = current
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map_err(|e| format!("Failed to query video frame size: {e}"))?;
            let width = (frame_size >> 32) as u32;
            let height = (frame_size & 0xFFFF_FFFF) as u32;
            let stride = current
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or((width * 4) as i32);
            Ok((width, height, stride))
        }
    }

    fn read_duration(reader: &IMFSourceReader) -> Duration {
        unsafe {
            if let Ok(prop) = reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            {
                let hns: i64 = (&prop).try_into().unwrap_or(0);
                if hns > 0 {
                    // 100-nanosecond units -> nanoseconds
                    return Duration::from_nanos((hns as u64).saturating_mul(100));
                }
            }
        }
        Duration::ZERO
    }

    fn seek_reader(reader: &IMFSourceReader, pos: Duration) -> Result<(), String> {
        let hns = (pos.as_nanos() / 100).min(i64::MAX as u128) as i64;
        let prop = PROPVARIANT::from(hns);
        unsafe {
            reader
                .SetCurrentPosition(&GUID::zeroed(), &prop)
                .map_err(|e| format!("Video seek failed: {e}"))
        }
    }

    enum NextFrame {
        Frame {
            image: Arc<RenderImage>,
            timestamp: Duration,
            width: u32,
            height: u32,
        },
        EndOfStream,
    }

    fn read_next_video_frame(
        reader: &IMFSourceReader,
        width: &mut u32,
        height: &mut u32,
        stride: &mut i32,
    ) -> Result<NextFrame, String> {
        loop {
            let mut flags: u32 = 0;
            let mut timestamp_hns: i64 = 0;
            let mut sample = None;
            unsafe {
                reader
                    .ReadSample(
                        MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut timestamp_hns),
                        Some(&mut sample),
                    )
                    .map_err(|e| format!("Video ReadSample failed: {e}"))?;
            }
            if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0
                && let Ok((w, h, s)) = read_video_format(reader)
            {
                *width = w;
                *height = h;
                *stride = s;
            }
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                return Ok(NextFrame::EndOfStream);
            }
            let Some(sample) = sample else {
                continue;
            };

            let w = *width;
            let h = *height;
            if w == 0 || h == 0 {
                continue;
            }
            let row_bytes = (w as usize).saturating_mul(4);
            let mut bgra = vec![0u8; row_bytes.saturating_mul(h as usize)];

            unsafe {
                let buffer = sample
                    .ConvertToContiguousBuffer()
                    .map_err(|e| format!("Video buffer conversion failed: {e}"))?;
                let mut data_ptr = std::ptr::null_mut();
                let mut cur_len: u32 = 0;
                buffer
                    .Lock(&mut data_ptr, None, Some(&mut cur_len))
                    .map_err(|e| format!("Video buffer lock failed: {e}"))?;
                let slice = std::slice::from_raw_parts(data_ptr, cur_len as usize);
                let src_stride = *stride;
                let abs_stride = src_stride.unsigned_abs() as usize;
                let effective_stride = if abs_stride >= row_bytes {
                    abs_stride
                } else {
                    row_bytes
                };
                let bottom_up = src_stride < 0;

                for y in 0..(h as usize) {
                    let src_y = if bottom_up {
                        (h as usize - 1).saturating_sub(y)
                    } else {
                        y
                    };
                    let src_start = src_y.saturating_mul(effective_stride);
                    let src_end = src_start.saturating_add(row_bytes);
                    let dst_start = y.saturating_mul(row_bytes);
                    if src_end <= slice.len() {
                        let dst_row = &mut bgra[dst_start..dst_start + row_bytes];
                        dst_row.copy_from_slice(&slice[src_start..src_end]);
                        // MFVideoFormat_RGB32 is BGRA with undefined alpha byte; force opaque 0xFF.
                        for px in dst_row.as_chunks_mut::<4>().0 {
                            px[3] = 0xFF;
                        }
                    }
                }
                let _ = buffer.Unlock();
            }

            let ts = if timestamp_hns > 0 {
                Duration::from_nanos((timestamp_hns as u64).saturating_mul(100))
            } else {
                Duration::ZERO
            };
            if let Some(image) = bgra_bytes_to_render_image(w, h, bgra) {
                return Ok(NextFrame::Frame {
                    image,
                    timestamp: ts,
                    width: w,
                    height: h,
                });
            }
        }
    }

    pub(super) fn run_video_worker(
        path: PathBuf,
        shared: Arc<Mutex<VideoSharedState>>,
        stop_flag: Arc<AtomicBool>,
        rx: Receiver<VideoCommand>,
    ) {
        let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
        let mf_ok = unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).is_ok() };
        let _guard = ComMfGuard { com_ok, mf_ok };

        if !mf_ok {
            if let Ok(mut st) = shared.lock() {
                st.error = Some("Failed to initialize Windows Media Foundation.".into());
            }
            return;
        }

        let reader: IMFSourceReader = match open_mf_reader(&path) {
            Ok(r) => r,
            Err(err) => {
                if let Ok(mut st) = shared.lock() {
                    st.error = Some(err);
                }
                return;
            }
        };

        let (mut width, mut height, mut stride) = match read_video_format(&reader) {
            Ok(fmt) => fmt,
            Err(err) => {
                if let Ok(mut st) = shared.lock() {
                    st.error = Some(err);
                }
                return;
            }
        };
        let duration = read_duration(&reader);
        let mut audio = SyncedAudio::probe(path);

        if let Ok(mut st) = shared.lock() {
            st.width = width;
            st.height = height;
            st.duration = duration;
            st.has_audio = audio.available;
        }

        // Decode poster frame immediately so the video preview shows before Play is clicked.
        if let Ok(NextFrame::Frame {
            image,
            timestamp,
            width: w,
            height: h,
        }) = read_next_video_frame(&reader, &mut width, &mut height, &mut stride)
            && let Ok(mut st) = shared.lock()
        {
            st.frame = Some(image);
            st.frame_seq = st.frame_seq.wrapping_add(1);
            st.width = w;
            st.height = h;
            st.position = timestamp;
        }
        let _ = seek_reader(&reader, Duration::ZERO);

        let mut playing = false;
        let mut ended = false;
        let mut position = Duration::ZERO;
        let mut clock_origin = Instant::now();
        let mut clock_base = Duration::ZERO;
        let mut pending_frame: Option<(Arc<RenderImage>, Duration, u32, u32)> = None;

        while !stop_flag.load(Ordering::Relaxed) {
            // Drain commands
            let cmd = if playing {
                rx.try_recv().ok()
            } else {
                match rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(c) => Some(c),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => Some(VideoCommand::Shutdown),
                }
            };

            if let Some(cmd) = cmd {
                match cmd {
                    VideoCommand::Shutdown => break,
                    VideoCommand::Play => {
                        if ended {
                            position = Duration::ZERO;
                            ended = false;
                            pending_frame = None;
                            let _ = seek_reader(&reader, Duration::ZERO);
                        }
                        playing = true;
                        clock_origin = Instant::now();
                        clock_base = position;
                        audio.play(position);
                        if let Ok(mut st) = shared.lock() {
                            st.playing = true;
                            st.ended = false;
                        }
                    }
                    VideoCommand::Pause => {
                        playing = false;
                        audio.pause();
                        if let Ok(mut st) = shared.lock() {
                            st.playing = false;
                            st.position = position;
                        }
                    }
                    VideoCommand::Seek(target) => {
                        let clamped = if duration > Duration::ZERO {
                            target.min(duration)
                        } else {
                            target
                        };
                        position = clamped;
                        ended = false;
                        pending_frame = None;
                        let _ = seek_reader(&reader, clamped);
                        audio.seek(clamped, playing);
                        clock_origin = Instant::now();
                        clock_base = clamped;
                        // Show frame at seek position immediately even while paused.
                        if let Ok(NextFrame::Frame {
                            image,
                            timestamp,
                            width: w,
                            height: h,
                        }) = read_next_video_frame(&reader, &mut width, &mut height, &mut stride)
                            && let Ok(mut st) = shared.lock()
                        {
                            st.frame = Some(image);
                            st.frame_seq = st.frame_seq.wrapping_add(1);
                            st.width = w;
                            st.height = h;
                            st.position = timestamp.max(clamped);
                            st.ended = false;
                        }
                    }
                    VideoCommand::SetVolume(vol) => {
                        audio.set_volume(vol);
                        if let Ok(mut st) = shared.lock() {
                            st.volume = audio.volume;
                            st.muted = audio.muted;
                        }
                    }
                    VideoCommand::SetMuted(muted) => {
                        audio.set_muted(muted);
                        if let Ok(mut st) = shared.lock() {
                            st.muted = audio.muted;
                        }
                    }
                }
                continue;
            }

            if !playing {
                continue;
            }

            // Compute master presentation clock (prefer live audio position when available).
            let now_pos = audio
                .current_pos()
                .unwrap_or_else(|| clock_base + clock_origin.elapsed());
            position = if duration > Duration::ZERO {
                now_pos.min(duration)
            } else {
                now_pos
            };

            if pending_frame.is_none() {
                match read_next_video_frame(&reader, &mut width, &mut height, &mut stride) {
                    Ok(NextFrame::Frame {
                        image,
                        timestamp,
                        width: w,
                        height: h,
                    }) => {
                        pending_frame = Some((image, timestamp, w, h));
                    }
                    Ok(NextFrame::EndOfStream) => {
                        playing = false;
                        ended = true;
                        audio.pause();
                        if let Ok(mut st) = shared.lock() {
                            st.playing = false;
                            st.ended = true;
                            st.position = if duration > Duration::ZERO {
                                duration
                            } else {
                                position
                            };
                        }
                        continue;
                    }
                    Err(err) => {
                        playing = false;
                        audio.pause();
                        if let Ok(mut st) = shared.lock() {
                            st.playing = false;
                            st.error = Some(err);
                        }
                        continue;
                    }
                }
            }

            if let Some((_, frame_ts, _, _)) = &pending_frame {
                if *frame_ts <= position + Duration::from_millis(8) {
                    let (image, ts, w, h) = pending_frame.take().unwrap();
                    if let Ok(mut st) = shared.lock() {
                        st.frame = Some(image);
                        st.frame_seq = st.frame_seq.wrapping_add(1);
                        st.width = w;
                        st.height = h;
                        st.position = position.max(ts);
                    }
                } else {
                    let wait = frame_ts
                        .saturating_sub(position)
                        .min(Duration::from_millis(12));
                    if let Ok(mut st) = shared.lock() {
                        st.position = position;
                    }
                    std::thread::sleep(wait);
                }
            }
        }

        audio.stop();
    }

    fn open_mf_reader(path: &Path) -> Result<IMFSourceReader, String> {
        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1)
                .map_err(|e| format!("MFCreateAttributes failed: {e}"))?;
            let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned null".to_string())?;
            attrs
                .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
                .map_err(|e| format!("Failed to enable MF video processing: {e}"))?;

            let wide_path: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let reader = MFCreateSourceReaderFromURL(PCWSTR(wide_path.as_ptr()), &attrs)
                .map_err(|e| format!("Could not open video '{}': {e}", path.display()))?;

            let output_type =
                MFCreateMediaType().map_err(|e| format!("MFCreateMediaType failed: {e}"))?;
            output_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| format!("SetGUID major type failed: {e}"))?;
            output_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(|e| format!("SetGUID RGB32 subtype failed: {e}"))?;
            reader
                .SetCurrentMediaType(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    None,
                    &output_type,
                )
                .map_err(|e| format!("Could not configure RGB32 video output: {e}"))?;

            Ok(reader)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, ImageBuffer, Rgba};

    #[test]
    fn image_zoom_mode_clamps_bounds_and_computes_fit() {
        let mut z = ImageZoomMode::Fit;
        assert_eq!(z.label(), "Fit");
        let (fw, fh) = z.rendered_size(1600, 800, 800.0, 600.0);
        assert!((fw - 800.0).abs() < 0.5);
        assert!((fh - 400.0).abs() < 0.5);

        // Small image stays at 1:1 in Fit mode (never upscaled past 100%)
        let (sw, sh) = z.rendered_size(200, 100, 800.0, 600.0);
        assert!((sw - 200.0).abs() < 0.5);
        assert!((sh - 100.0).abs() < 0.5);

        for _ in 0..40 {
            z = z.zoom_in();
        }
        assert_eq!(z, ImageZoomMode::Scale(MAX_IMAGE_ZOOM));

        for _ in 0..80 {
            z = z.zoom_out();
        }
        assert_eq!(z, ImageZoomMode::Scale(MIN_IMAGE_ZOOM));
        assert_eq!(ImageZoomMode::actual_size().label(), "100%");
    }

    #[test]
    fn decodes_synthetic_png_and_multi_frame_animated_gif() {
        let temp = tempfile::tempdir().unwrap();

        // Synthetic 4x3 PNG
        let png_path = temp.path().join("sample.png");
        let img = ImageBuffer::from_pixel(4, 3, Rgba([255u8, 0, 128, 255]));
        img.save(&png_path).unwrap();
        let decoded_png = decode_image_file(&png_path).unwrap();
        assert_eq!(decoded_png.width, 4);
        assert_eq!(decoded_png.height, 3);
        assert_eq!(decoded_png.frame_count(), 1);
        assert!(!decoded_png.is_animated());

        // Verify RGBA -> BGRA swap (R=255, G=0, B=128, A=255 => B=128, G=0, R=255, A=255)
        let bytes = decoded_png.frames[0].as_bytes(0).unwrap();
        assert_eq!(&bytes[0..4], &[128, 0, 255, 255]);

        // Synthetic 2-frame animated GIF
        let gif_path = temp.path().join("anim.gif");
        {
            let file = File::create(&gif_path).unwrap();
            let mut enc = GifEncoder::new(file);
            enc.set_repeat(Repeat::Infinite).unwrap();
            let f1 = Frame::from_parts(
                ImageBuffer::from_pixel(3, 2, Rgba([255, 0, 0, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(80, 1),
            );
            let f2 = Frame::from_parts(
                ImageBuffer::from_pixel(3, 2, Rgba([0, 255, 0, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(120, 1),
            );
            enc.encode_frames(vec![f1, f2]).unwrap();
        }
        let decoded_gif = decode_image_file(&gif_path).unwrap();
        assert_eq!(decoded_gif.width, 3);
        assert_eq!(decoded_gif.height, 2);
        assert_eq!(decoded_gif.frame_count(), 2);
        assert!(decoded_gif.is_animated());
        assert!(decoded_gif.delay_at(0) >= Duration::from_millis(50));
        assert!(decoded_gif.delay_at(1) >= Duration::from_millis(100));
    }

    #[test]
    fn probes_synthetic_wav_duration_and_stream_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let wav_path = temp.path().join("tone.wav");

        // Write a minimal valid 1-second 16-bit PCM mono 8000 Hz WAV file
        let sample_rate: u32 = 8000;
        let num_channels: u16 = 1;
        let bits_per_sample: u16 = 16;
        let num_samples: u32 = sample_rate; // 1.0 second
        let data_bytes: u32 =
            num_samples * u32::from(num_channels) * u32::from(bits_per_sample / 8);
        let byte_rate: u32 = sample_rate * u32::from(num_channels) * u32::from(bits_per_sample / 8);
        let block_align: u16 = num_channels * (bits_per_sample / 8);

        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&num_channels.to_le_bytes());
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&byte_rate.to_le_bytes());
        wav.extend_from_slice(&block_align.to_le_bytes());
        wav.extend_from_slice(&bits_per_sample.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        wav.resize(wav.len() + data_bytes as usize, 0);
        std::fs::write(&wav_path, &wav).unwrap();

        let meta = probe_audio_metadata(&wav_path).unwrap();
        assert_eq!(meta.sample_rate, 8000);
        assert_eq!(meta.channels, 1);
        assert_eq!(meta.format_label, "WAV");
        let dur = meta.duration.expect("WAV duration must be known");
        assert!(
            (dur.as_secs_f32() - 1.0).abs() < 0.05,
            "expected ~1.0s WAV duration, got {dur:?}"
        );
        assert_eq!(format_media_duration(Duration::from_secs(65)), "01:05");
        assert_eq!(format_media_duration(Duration::from_secs(3661)), "1:01:01");

        // Verify AudioPlayerEngine headless state machine (no OS audio device opened until play())
        let mut engine = AudioPlayerEngine::open(wav_path).unwrap();
        let snap = engine.poll_snapshot();
        assert!(!snap.playing);
        assert!(!snap.muted);
        assert!(snap.duration >= Duration::from_millis(950));

        engine.set_volume(0.5);
        assert!((engine.poll_snapshot().volume - 0.5).abs() < 0.001);
        engine.toggle_mute();
        assert!(engine.poll_snapshot().muted);
        engine.seek(Duration::from_millis(400));
        assert_eq!(engine.poll_snapshot().position, Duration::from_millis(400));
        engine.seek(Duration::from_secs(99));
        assert!(engine.poll_snapshot().position <= Duration::from_millis(1050));
        engine.stop();
        assert!(!engine.poll_snapshot().playing);
    }
}
