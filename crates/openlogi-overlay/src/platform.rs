//! Native window policy for the standalone Actions Ring overlay.

/// Keep the overlay out of the Dock and app switcher.
#[cfg(target_os = "macos")]
pub fn configure_application() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

    if let Some(marker) = MainThreadMarker::new() {
        NSApplication::sharedApplication(marker)
            .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    }
}

/// Make the transparent ring panel borderless and remove its native shadow.
#[cfg(target_os = "macos")]
pub fn configure_windows() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSWindowStyleMask};

    if let Some(marker) = MainThreadMarker::new() {
        for window in NSApplication::sharedApplication(marker).windows() {
            window.setStyleMask(NSWindowStyleMask::NonactivatingPanel);
            window.setHasShadow(false);
        }
    }
}

/// No native application policy is required away from macOS.
#[cfg(not(target_os = "macos"))]
pub fn configure_application() {}

/// Hide the Windows 11 DWM square border around the transparent ring HWND.
#[cfg(target_os = "windows")]
pub fn configure_windows() {
    windows_overlay::hide_native_chrome();
}

/// Other GPUI backends need no additional native window configuration here.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn configure_windows() {}

/// Owner of the native click-away event monitor; dropping it removes the
/// monitor. Create and drop on the main thread.
#[cfg(target_os = "macos")]
pub struct ClickAwayMonitor(objc2::rc::Retained<objc2::runtime::AnyObject>);

#[cfg(target_os = "macos")]
impl Drop for ClickAwayMonitor {
    #[expect(
        unsafe_code,
        reason = "NSEvent::removeMonitor is plain AppKit FFI; the token is exactly what addGlobalMonitor returned"
    )]
    fn drop(&mut self) {
        // SAFETY: `self.0` is the monitor token returned by
        // `addGlobalMonitorForEventsMatchingMask_handler`, removed only once.
        unsafe { objc2_app_kit::NSEvent::removeMonitor(&self.0) };
    }
}

/// Invoke `on_mouse_down` for every mouse-down that macOS delivers to *other*
/// applications, for as long as the returned monitor is held.
///
/// Global `NSEvent` monitors never see events routed to this process's own
/// windows and cannot consume the events they observe — together exactly the
/// ring's click-away contract: clicks on the ring keep hitting the GPUI
/// handlers they always did, while a click anywhere else can dismiss the ring
/// without being swallowed. Must be called on the main thread (returns `None`
/// off it); the handler runs on the main run loop.
#[cfg(target_os = "macos")]
pub fn watch_clicks_outside(on_mouse_down: impl Fn() + 'static) -> Option<ClickAwayMonitor> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSEvent, NSEventMask};

    MainThreadMarker::new()?;
    let handler: block2::RcBlock<dyn Fn(std::ptr::NonNull<NSEvent>)> =
        block2::RcBlock::new(move |_event| on_mouse_down());
    NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
        NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown,
        &handler,
    )
    .map(ClickAwayMonitor)
}

/// Owner of the native click-away mouse hook; dropping it unhooks and joins
/// the dedicated thread.
#[cfg(target_os = "windows")]
pub struct ClickAwayMonitor {
    thread_id: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

#[cfg(target_os = "windows")]
impl Drop for ClickAwayMonitor {
    fn drop(&mut self) {
        windows_overlay::stop_click_away(self.thread_id);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Invoke `on_mouse_down` for every mouse-down whose hit-test is *not* this
/// process, for as long as the returned monitor is held.
///
/// Low-level hooks see every mouse event, including those aimed at the ring,
/// so the hook hit-tests first: clicks on this process keep hitting the GPUI
/// handlers they always did. The hook never consumes the event, so a click
/// elsewhere still lands where the user aimed it.
#[cfg(target_os = "windows")]
pub fn watch_clicks_outside(
    on_mouse_down: impl Fn() + Send + Sync + 'static,
) -> Option<ClickAwayMonitor> {
    let (thread_id, join) = windows_overlay::watch_clicks_outside(on_mouse_down)?;
    Some(ClickAwayMonitor {
        thread_id,
        join: Some(join),
    })
}

/// Away from macOS/Windows no global click monitor is available; the ring
/// keeps its in-window dismissal paths (center ×, slot activation, timeout).
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub struct ClickAwayMonitor(());

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn watch_clicks_outside(_on_mouse_down: impl Fn() + 'static) -> Option<ClickAwayMonitor> {
    None
}

/// One display's global geometry, in the same top-left-origin global point
/// space that `openlogi_hook::cursor_position()` reports.
pub struct CursorDisplay {
    /// Native display id; on macOS the `CGDirectDisplayID`, numerically equal
    /// to GPUI's `DisplayId` for the same display.
    pub id: u64,
    /// Global origin (top-left corner) of the display, in points.
    pub origin: (f64, f64),
    /// Display size in points.
    pub size: (f64, f64),
}

/// Find the display whose global bounds contain the point `(x, y)`.
///
/// GPUI's `PlatformDisplay::bounds()` zeroes every display's origin (window
/// bounds are display-relative), so mapping a global cursor position to its
/// display has to go through CoreGraphics.
#[cfg(target_os = "macos")]
#[expect(
    unsafe_code,
    reason = "CGGetActiveDisplayList/CGDisplayBounds are plain C FFI; GPUI exposes no global display bounds"
)]
pub fn display_containing(x: f64, y: f64) -> Option<CursorDisplay> {
    use core_graphics::display::{CGDisplayBounds, CGGetActiveDisplayList};

    const MAX_DISPLAYS: u32 = 32;
    let mut ids = [0u32; MAX_DISPLAYS as usize];
    let mut count = 0u32;
    // SAFETY: the list write is bounded by the capacity we pass; `count`
    // reports how many entries were actually filled.
    let result = unsafe { CGGetActiveDisplayList(MAX_DISPLAYS, ids.as_mut_ptr(), &raw mut count) };
    if result != 0 {
        return None;
    }
    ids.iter().take(count as usize).find_map(|&id| {
        // SAFETY: side-effect-free C getter on an id from the active list.
        let bounds = unsafe { CGDisplayBounds(id) };
        let contains = x >= bounds.origin.x
            && x < bounds.origin.x + bounds.size.width
            && y >= bounds.origin.y
            && y < bounds.origin.y + bounds.size.height;
        contains.then(|| CursorDisplay {
            id: u64::from(id),
            origin: (bounds.origin.x, bounds.origin.y),
            size: (bounds.size.width, bounds.size.height),
        })
    })
}

/// Away from macOS the GPUI display list already carries global origins, so
/// there is nothing to resolve natively.
#[cfg(not(target_os = "macos"))]
pub fn display_containing(_x: f64, _y: f64) -> Option<CursorDisplay> {
    None
}

/// Win32 DWM chrome and the `WH_MOUSE_LL` click-away hook.
#[cfg(target_os = "windows")]
mod windows_overlay {
    #![expect(
        unsafe_code,
        reason = "Win32 DWM attributes and WH_MOUSE_LL are C FFI; localized here"
    )]

    use std::sync::{Arc, Mutex, mpsc};
    use std::thread::{self, JoinHandle};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DwmSetWindowAttribute,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, EnumWindows, GetMessageW, GetWindowThreadProcessId,
        HC_ACTION, IsWindowVisible, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW,
        PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_MOUSE_LL,
        WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_USER, WM_XBUTTONDOWN,
        WindowFromPoint,
    };

    type ClickCb = Arc<dyn Fn() + Send + Sync + 'static>;

    static CALLBACK: Mutex<Option<ClickCb>> = Mutex::new(None);

    pub(super) fn hide_native_chrome() {
        // SAFETY: the callback only inspects HWNDs for the duration of this
        // enumeration and writes no caller memory.
        unsafe {
            let _ = EnumWindows(Some(hide_chrome_enum), 0);
        }
    }

    unsafe extern "system" fn hide_chrome_enum(hwnd: HWND, _lparam: LPARAM) -> i32 {
        // SAFETY: `hwnd` is a live top-level window from EnumWindows; pid is a
        // writable u32. Visibility and process-id queries have no other
        // preconditions.
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &raw mut pid);
            if pid == GetCurrentProcessId() {
                hide_hwnd_chrome(hwnd);
            }
        }
        1
    }

    fn hide_hwnd_chrome(hwnd: HWND) {
        let border = DWMWA_COLOR_NONE;
        // SAFETY: `hwnd` is a visible window of this process; `border` lives
        // for the call and is a COLORREF (4 bytes), matching DWMWA_BORDER_COLOR.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR.cast_unsigned(),
                std::ptr::from_ref(&border).cast(),
                4,
            );
        }
        let corners = DWMWCP_DONOTROUND;
        // SAFETY: same HWND contract; `corners` is a DWORD matching the DWM
        // corner-preference attribute size.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE.cast_unsigned(),
                std::ptr::from_ref(&corners).cast(),
                4,
            );
        }
    }

    pub(super) fn watch_clicks_outside(
        on_mouse_down: impl Fn() + Send + Sync + 'static,
    ) -> Option<(u32, JoinHandle<()>)> {
        let callback: ClickCb = Arc::new(on_mouse_down);
        let (ready_tx, ready_rx) = mpsc::channel();
        let join = thread::Builder::new()
            .name("openlogi-overlay-click-away".into())
            .spawn(move || hook_thread(callback, ready_tx))
            .ok()?;
        match ready_rx.recv() {
            Ok(Some(thread_id)) => Some((thread_id, join)),
            _ => None,
        }
    }

    pub(super) fn stop_click_away(thread_id: u32) {
        // SAFETY: `thread_id` is the hook thread's id, whose message queue was
        // created before the ready channel fired; WM_QUIT ends that loop.
        unsafe {
            let _ = PostThreadMessageW(thread_id, WM_QUIT, 0, 0);
        }
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "callback and ready are moved onto the hook thread"
    )]
    fn hook_thread(callback: ClickCb, ready: mpsc::Sender<Option<u32>>) {
        match CALLBACK.lock() {
            Ok(mut slot) if slot.is_none() => {
                *slot = Some(callback);
            }
            _ => {
                let _ = ready.send(None);
                return;
            }
        }

        // SAFETY: GetCurrentThreadId has no preconditions.
        let thread_id = unsafe { GetCurrentThreadId() };
        let mut bootstrap_msg = MSG::default();
        // SAFETY: a null HWND peeks this thread's queue; PM_NOREMOVE only
        // inspects. Creating the queue here means PostThreadMessageW from Drop
        // cannot race queue creation and be lost.
        unsafe {
            PeekMessageW(
                &raw mut bootstrap_msg,
                std::ptr::null_mut(),
                WM_USER,
                WM_USER,
                PM_NOREMOVE,
            );
        }

        // SAFETY: `mouse_proc` is a valid HOOKPROC; a null module handle plus
        // thread id 0 install a global low-level mouse hook. Null means failure.
        let hook = unsafe {
            SetWindowsHookExW(
                WH_MOUSE_LL,
                Some(mouse_proc),
                std::ptr::null_mut::<core::ffi::c_void>(),
                0,
            )
        };
        if hook.is_null() {
            clear_callback();
            let _ = ready.send(None);
            return;
        }

        let _ = ready.send(Some(thread_id));
        let mut msg = MSG::default();
        loop {
            // SAFETY: `msg` is a live MSG; a null HWND retrieves this thread's
            // messages. Returns <= 0 on WM_QUIT or error.
            let result = unsafe { GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) };
            if result <= 0 {
                break;
            }
            // SAFETY: `msg` was just filled by GetMessageW.
            unsafe {
                TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }

        // SAFETY: `hook` is the live handle returned above, unhooked once as
        // the thread exits.
        unsafe {
            UnhookWindowsHookEx(hook);
        }
        clear_callback();
    }

    fn clear_callback() {
        if let Ok(mut slot) = CALLBACK.lock() {
            *slot = None;
        }
    }

    fn call_next(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: a null `hhk` is the documented way to invoke the next hook;
        // the arguments are forwarded verbatim from the OS callback.
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    /// # Safety
    /// Must only be installed as a `WH_MOUSE_LL` hook. When `code == HC_ACTION`,
    /// Windows guarantees `lparam` points to a live `MSLLHOOKSTRUCT`.
    unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code != HC_ACTION.cast_signed() {
            return call_next(code, wparam, lparam);
        }
        // SAFETY: `code == HC_ACTION` on a WH_MOUSE_LL hook, so `lparam` is the
        // live MSLLHOOKSTRUCT pointer (or null, which we skip).
        let Some(data) = (unsafe { hook_data(lparam) }) else {
            return call_next(code, wparam, lparam);
        };
        if is_mouse_down(wparam) && !click_is_on_this_process(data.pt) {
            let callback = CALLBACK.lock().ok().and_then(|slot| slot.clone());
            if let Some(callback) = callback {
                callback();
            }
        }
        call_next(code, wparam, lparam)
    }

    /// # Safety
    /// `lparam` must be the `lParam` of a `WH_MOUSE_LL` `HC_ACTION` callback.
    unsafe fn hook_data(lparam: LPARAM) -> Option<MSLLHOOKSTRUCT> {
        if lparam == 0 {
            return None;
        }
        // SAFETY: by this function's contract `lparam` is non-zero and points
        // to a live MSLLHOOKSTRUCT; we copy it by value and drop the pointer.
        Some(unsafe { *(lparam as *const MSLLHOOKSTRUCT) })
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "WPARAM is pointer-sized by ABI but mouse messages fit in u32"
    )]
    fn is_mouse_down(wparam: WPARAM) -> bool {
        matches!(
            wparam as u32,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        )
    }

    fn click_is_on_this_process(pt: POINT) -> bool {
        // SAFETY: WindowFromPoint takes the point by value.
        let hwnd = unsafe { WindowFromPoint(pt) };
        if hwnd.is_null() {
            return false;
        }
        let mut pid = 0u32;
        // SAFETY: `hwnd` is a live window from WindowFromPoint; pid is writable.
        unsafe {
            GetWindowThreadProcessId(hwnd, &raw mut pid);
        }
        // SAFETY: GetCurrentProcessId has no preconditions.
        pid == unsafe { GetCurrentProcessId() }
    }
}
