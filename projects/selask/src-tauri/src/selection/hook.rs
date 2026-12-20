//! @brief Low-level Win32 mouse and keyboard hooks (strictly < 1ms, offloaded via channel).

use std::sync::mpsc::SyncSender;

/// @brief Bounded queue size between Win32 hook thread and selection worker thread.
pub const HOOK_CHANNEL_CAPACITY: usize = 128;

/// @brief Lightweight raw input events forwarded out of low-level Win32 hook callbacks.
#[derive(Debug, Clone, Copy)]
pub enum RawInputEvent {
    LeftDown { x: i32, y: i32 },
    LeftUp {
        x: i32,
        y: i32,
        ctrl: bool,
        alt: bool,
        win: bool,
    },
    MouseDown { x: i32, y: i32 },
    EscapePressed,
    KeyActivity,
}

/// @brief Handle controlling the dedicated Win32 hook thread lifecycle.
pub struct HookHandle {
    #[cfg(windows)]
    thread_id: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

impl HookHandle {
    /// @brief Spawn the Win32 `WH_MOUSE_LL` and `WH_KEYBOARD_LL` message loop thread.
    pub fn start(sender: SyncSender<RawInputEvent>) -> Self {
        #[cfg(windows)]
        {
            win_impl::start_hooks(sender)
        }
        #[cfg(not(windows))]
        {
            let _ = sender;
            Self {}
        }
    }

    /// @brief Post `WM_QUIT` to the hook thread so it unhooks and exits cleanly.
    pub fn stop(&self) {
        #[cfg(windows)]
        {
            win_impl::stop_hooks(&self.thread_id);
        }
    }
}

impl Drop for HookHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
mod win_impl {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc::SyncSender;
    use std::sync::{Arc, OnceLock};
    use std::thread;

    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
        VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW,
        TranslateMessage, UnhookWindowsHookEx, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
        MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    use super::{HookHandle, RawInputEvent};

    static EVENT_SENDER: OnceLock<SyncSender<RawInputEvent>> = OnceLock::new();

    pub fn start_hooks(sender: SyncSender<RawInputEvent>) -> HookHandle {
        let _ = EVENT_SENDER.set(sender);
        let thread_id = Arc::new(AtomicU32::new(0));
        let tid_clone = Arc::clone(&thread_id);
        let _ = thread::Builder::new()
            .name("selask-win-hooks".to_string())
            .spawn(move || run_hook_loop(tid_clone));
        HookHandle { thread_id }
    }

    pub fn stop_hooks(thread_id: &AtomicU32) {
        let tid = thread_id.swap(0, Ordering::SeqCst);
        if tid != 0 {
            // SAFETY: Posts a standard quit message to the hook thread's message queue.
            let _ = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
    }

    fn run_hook_loop(thread_id: Arc<AtomicU32>) {
        // SAFETY: Reads the current thread identifier for clean shutdown via `PostThreadMessageW`.
        let tid = unsafe { GetCurrentThreadId() };
        thread_id.store(tid, Ordering::SeqCst);

        // SAFETY: Installs global low-level mouse and keyboard hooks backed by non-blocking procs.
        let mouse_hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0) };
        let key_hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0) };
        if let Err(err) = &mouse_hook {
            crate::log_error!("selection", "failed to install mouse hook: {err}");
        }
        if let Err(err) = &key_hook {
            crate::log_error!("selection", "failed to install keyboard hook: {err}");
        }

        let mut msg = MSG::default();
        // SAFETY: Standard Win32 message pump required to receive low-level hook callbacks.
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if let Ok(hook) = mouse_hook {
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
        if let Ok(hook) = key_hook {
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
        crate::log_info!("selection", "win32 low-level hooks exited");
    }

    fn emit_non_blocking(event: RawInputEvent) {
        if let Some(tx) = EVENT_SENDER.get() {
            let _ = tx.try_send(event);
        }
    }

    fn is_key_down(vk: u16) -> bool {
        // SAFETY: Read-only instantaneous key-state query (< 1us).
        (unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000) != 0
    }

    unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 && lparam.0 != 0 {
            // SAFETY: `lparam` points to `MSLLHOOKSTRUCT` for `HC_ACTION` in `WH_MOUSE_LL`.
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let (x, y) = (info.pt.x, info.pt.y);
            match wparam.0 as u32 {
                WM_LBUTTONDOWN => {
                    emit_non_blocking(RawInputEvent::MouseDown { x, y });
                    emit_non_blocking(RawInputEvent::LeftDown { x, y });
                }
                WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                    emit_non_blocking(RawInputEvent::MouseDown { x, y });
                }
                WM_LBUTTONUP => {
                    emit_non_blocking(RawInputEvent::LeftUp {
                        x,
                        y,
                        ctrl: is_key_down(VK_CONTROL.0),
                        alt: is_key_down(VK_MENU.0),
                        win: is_key_down(VK_LWIN.0) || is_key_down(VK_RWIN.0),
                    });
                }
                _ => {}
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 && lparam.0 != 0 {
            let msg = wparam.0 as u32;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            if is_down || is_up {
                // SAFETY: `lparam` points to `KBDLLHOOKSTRUCT` for `HC_ACTION` in `WH_KEYBOARD_LL`.
                let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                if (info.flags.0 & LLKHF_INJECTED.0) == 0 {
                    let vk = info.vkCode as u16;
                    if is_down && vk == VK_ESCAPE.0 {
                        emit_non_blocking(RawInputEvent::EscapePressed);
                    } else if !is_modifier_vk(vk) {
                        emit_non_blocking(RawInputEvent::KeyActivity);
                    }
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    fn is_modifier_vk(vk: u16) -> bool {
        matches!(
            vk,
            x if x == VK_SHIFT.0
                || x == VK_LSHIFT.0
                || x == VK_RSHIFT.0
                || x == VK_CONTROL.0
                || x == VK_LCONTROL.0
                || x == VK_RCONTROL.0
                || x == VK_MENU.0
                || x == VK_LMENU.0
                || x == VK_RMENU.0
                || x == VK_LWIN.0
                || x == VK_RWIN.0
        )
    }
}
