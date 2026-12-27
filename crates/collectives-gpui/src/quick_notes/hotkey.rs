//! System-wide global hotkey listener (`Ctrl+Shift+Q`) for Quick Notes.
//!
//! Uses Win32 `RegisterHotKey` on a lightweight dedicated message-loop thread on Windows,
//! and provides a clean no-op stub on non-Windows targets.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::thread::JoinHandle;

/// Default modifier mask: `Ctrl + Shift` with `MOD_NOREPEAT` so holding the key does not re-trigger.
#[cfg(windows)]
pub const DEFAULT_HOTKEY_MODIFIERS: u32 = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
/// Default virtual-key code: `'Q'` (`0x51`).
#[cfg(windows)]
pub const DEFAULT_HOTKEY_VK: u32 = VK_Q;
/// Thread-local hotkey identifier passed to `RegisterHotKey` / `UnregisterHotKey`.
#[cfg(windows)]
pub const DEFAULT_HOTKEY_ID: i32 = 0x4351; // "CQ"

#[cfg(windows)]
pub const MOD_ALT: u32 = 0x0001;
#[cfg(windows)]
pub const MOD_CONTROL: u32 = 0x0002;
#[cfg(windows)]
pub const MOD_SHIFT: u32 = 0x0004;
#[cfg(windows)]
pub const MOD_NOREPEAT: u32 = 0x4000;
#[cfg(windows)]
pub const VK_Q: u32 = 0x51;

#[cfg(windows)]
const WM_QUIT: u32 = 0x0012;
#[cfg(windows)]
const WM_HOTKEY: u32 = 0x0312;
#[cfg(windows)]
const PM_NOREMOVE: u32 = 0x0000;

#[cfg(windows)]
mod win32 {
    #[repr(C)]
    pub(super) struct Point {
        pub x: i32,
        pub y: i32,
    }

    #[repr(C)]
    pub(super) struct Msg {
        pub hwnd: isize,
        pub message: u32,
        pub w_param: usize,
        pub l_param: isize,
        pub time: u32,
        pub pt: Point,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        pub(super) fn RegisterHotKey(hwnd: isize, id: i32, fs_modifiers: u32, vk: u32) -> i32;
        pub(super) fn UnregisterHotKey(hwnd: isize, id: i32) -> i32;
        pub(super) fn GetMessageW(
            msg: *mut Msg,
            hwnd: isize,
            msg_filter_min: u32,
            msg_filter_max: u32,
        ) -> i32;
        pub(super) fn PeekMessageW(
            msg: *mut Msg,
            hwnd: isize,
            msg_filter_min: u32,
            msg_filter_max: u32,
            remove_msg: u32,
        ) -> i32;
        pub(super) fn PostThreadMessageW(
            id_thread: u32,
            msg: u32,
            w_param: usize,
            l_param: isize,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub(super) fn GetCurrentThreadId() -> u32;
        pub(super) fn GetLastError() -> u32;
    }
}

/// Active handle for the system-wide Quick Notes global hotkey.
///
/// Dropping this handle cleanly unregisters the hotkey and stops the background listener thread.
pub struct GlobalQuickNoteHotkey {
    triggered: Arc<AtomicBool>,
    #[cfg(windows)]
    thread_id: Option<u32>,
    #[cfg(windows)]
    thread: Option<JoinHandle<()>>,
}

impl GlobalQuickNoteHotkey {
    /// Register the default `Ctrl+Shift+Q` system-wide hotkey on Windows (no-op on other OSes).
    pub fn register_default() -> Result<Self, String> {
        #[cfg(windows)]
        {
            Self::register_with(
                DEFAULT_HOTKEY_ID,
                DEFAULT_HOTKEY_MODIFIERS,
                DEFAULT_HOTKEY_VK,
            )
        }
        #[cfg(not(windows))]
        {
            Ok(Self::noop())
        }
    }

    /// Create an inactive no-op handle (used on non-Windows platforms and in tests).
    pub fn noop() -> Self {
        Self {
            triggered: Arc::new(AtomicBool::new(false)),
            #[cfg(windows)]
            thread_id: None,
            #[cfg(windows)]
            thread: None,
        }
    }

    /// Register a specific Win32 hotkey combination on a dedicated message-loop thread.
    #[cfg(windows)]
    pub fn register_with(hotkey_id: i32, modifiers: u32, vk: u32) -> Result<Self, String> {
        let triggered = Arc::new(AtomicBool::new(false));
        let triggered_bg = triggered.clone();
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<u32, String>>(1);

        let handle = std::thread::Builder::new()
            .name("collectives-quick-notes-hotkey".into())
            .spawn(move || {
                // Force creation of the thread's Win32 message queue before exposing `thread_id`
                // so `PostThreadMessageW(WM_QUIT)` on Drop can never race queue initialization.
                let mut msg = win32::Msg {
                    hwnd: 0,
                    message: 0,
                    w_param: 0,
                    l_param: 0,
                    time: 0,
                    pt: win32::Point { x: 0, y: 0 },
                };
                unsafe {
                    win32::PeekMessageW(&mut msg, 0, 0, 0, PM_NOREMOVE);
                }

                let thread_id = unsafe { win32::GetCurrentThreadId() };
                let registered = unsafe { win32::RegisterHotKey(0, hotkey_id, modifiers, vk) };
                if registered == 0 {
                    let err = unsafe { win32::GetLastError() };
                    let _ = ready_tx.send(Err(format!(
                        "RegisterHotKey failed with Win32 error code {err}"
                    )));
                    return;
                }

                if ready_tx.send(Ok(thread_id)).is_err() {
                    unsafe {
                        win32::UnregisterHotKey(0, hotkey_id);
                    }
                    return;
                }

                loop {
                    let status = unsafe { win32::GetMessageW(&mut msg, 0, 0, 0) };
                    if status <= 0 {
                        // 0 = WM_QUIT, -1 = Win32 error; exit cleanly in both cases.
                        break;
                    }
                    if msg.message == WM_HOTKEY && msg.w_param == hotkey_id as usize {
                        triggered_bg.store(true, Ordering::Release);
                    }
                }

                unsafe {
                    win32::UnregisterHotKey(0, hotkey_id);
                }
            })
            .map_err(|e| format!("Failed to spawn global hotkey thread: {e}"))?;

        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                triggered,
                thread_id: Some(thread_id),
                thread: Some(handle),
            }),
            Ok(Err(err)) => {
                let _ = handle.join();
                Err(err)
            }
            Err(_) => {
                let _ = handle.join();
                Err("Global hotkey thread terminated unexpectedly before ready".into())
            }
        }
    }

    /// Returns `true` once if the global hotkey fired since the previous poll, resetting the flag.
    pub fn take_triggered(&self) -> bool {
        self.triggered.swap(false, Ordering::AcqRel)
    }

    /// Returns `true` when an active OS hotkey thread is running.
    pub fn is_active(&self) -> bool {
        #[cfg(windows)]
        {
            self.thread_id.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

impl Drop for GlobalQuickNoteHotkey {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            if let Some(thread_id) = self.thread_id.take() {
                unsafe {
                    win32::PostThreadMessageW(thread_id, WM_QUIT, 0, 0);
                }
            }
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_hotkey_lifecycle_is_clean() {
        let hotkey = GlobalQuickNoteHotkey::noop();
        assert!(!hotkey.is_active());
        assert!(!hotkey.take_triggered());
        drop(hotkey);
    }

    #[cfg(windows)]
    #[test]
    fn windows_hotkey_registers_polls_and_shuts_down_cleanly() {
        // Use an obscure key combo (Ctrl+Shift+Alt+F23) so tests do not collide with the user's
        // desktop or a running Collectives instance holding Ctrl+Shift+Q.
        const VK_F23: u32 = 0x86;
        let mods = MOD_CONTROL | MOD_SHIFT | MOD_ALT | MOD_NOREPEAT;

        let hotkey = GlobalQuickNoteHotkey::register_with(0x4352, mods, VK_F23)
            .expect("registering test hotkey should succeed");
        assert!(hotkey.is_active());
        assert!(!hotkey.take_triggered());

        // Drop must post WM_QUIT, unregister the hotkey, and join cleanly without hanging.
        drop(hotkey);

        // Re-registering the exact same combo immediately proves UnregisterHotKey ran on Drop.
        let re_registered = GlobalQuickNoteHotkey::register_with(0x4352, mods, VK_F23)
            .expect("re-registering after Drop should succeed");
        assert!(re_registered.is_active());
        drop(re_registered);
    }
}
