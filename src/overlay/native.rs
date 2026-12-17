//! Common native-window ownership and presentation for text and custom widgets.
//! Drawing, hit actions, target selection and capture policy remain with callers.
use super::widget::WidgetBounds;
use std::io;
use windows_sys::Win32::{
    Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
};

#[derive(Clone, Copy, Debug)]
pub enum Input {
    Passthrough,
    Interactive,
}

/// Owned by the creating thread; its raw HWND intentionally makes it !Send.
pub struct Window {
    hwnd: HWND,
}
impl Window {
    /// Create a hidden layered tool window without activating the application.
    ///
    /// # Safety
    /// The callback must obey the Win32 window-procedure contract, tolerate
    /// initialization before user data is attached, and never unwind. The class
    /// name must uniquely identify that callback. Any attached user data must
    /// remain valid until this owner is dropped on the creating thread.
    pub unsafe fn create(
        class: &str,
        title: &str,
        procedure: WNDPROC,
        input: Input,
    ) -> io::Result<Self> {
        if class.is_empty() || class.contains('\0') || title.contains('\0') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Nom de fenêtre invalide",
            ));
        }
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let class = wide(class);
        let title = wide(title);
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            if instance.is_null() {
                return Err(io::Error::last_os_error());
            }
            let definition = WNDCLASSW {
                lpfnWndProc: procedure,
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            if RegisterClassW(&definition) == 0 && GetLastError() != 1410 {
                return Err(io::Error::last_os_error());
            }
            let input_style = match input {
                Input::Passthrough => WS_EX_TRANSPARENT,
                Input::Interactive => 0,
            };
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | input_style,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { hwnd })
        }
    }
    pub fn handle(&self) -> HWND {
        self.hwnd
    }

    /// Bound dispatch so a continuously dirty window cannot starve visibility,
    /// data refresh, input polling or shutdown in the owning loop.
    pub fn dispatch_messages(&self) {
        unsafe {
            let mut message: MSG = std::mem::zeroed();
            for _ in 0..32 {
                if PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    /// Apply the explicit non-activating Z order, then verify it. A successful
    /// SetWindowPos alone is not proof that the widget is above its target.
    pub fn show(&self, bounds: WidgetBounds) -> io::Result<()> {
        if bounds.width <= 0 || bounds.height <= 0 {
            self.hide();
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Dimensions de fenêtre invalides",
            ));
        }
        unsafe {
            if SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING,
            ) == 0
            {
                let error = io::Error::last_os_error();
                self.hide();
                return Err(error);
            }
            if GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST as isize == 0 {
                self.hide();
                return Err(io::Error::other(
                    "La fenêtre du widget n’a pas pu passer au-dessus de sa cible",
                ));
            }
        }
        Ok(())
    }
    pub fn hide(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows_sys::Win32::Graphics::Gdi::*;

    unsafe extern "system" fn procedure(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            match message {
                WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
                WM_NCHITTEST => HTCLIENT as LRESULT,
                WM_PAINT => {
                    let mut paint: PAINTSTRUCT = std::mem::zeroed();
                    let dc = BeginPaint(hwnd, &mut paint);
                    let mut bounds: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut bounds);
                    let brush = CreateSolidBrush(0x00241d18);
                    FillRect(dc, &bounds, brush);
                    DeleteObject(brush);
                    EndPaint(hwnd, &paint);
                    0
                }
                _ => DefWindowProcW(hwnd, message, w, l),
            }
        }
    }
    #[test]
    fn hidden_window_styles_and_ownership_apply_to_both_input_modes() {
        for input in [Input::Passthrough, Input::Interactive] {
            let window = unsafe {
                Window::create("AetherisNativeStyleTest", "Test", Some(procedure), input).unwrap()
            };
            let hwnd = window.handle();
            unsafe {
                let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                let required = WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
                assert_eq!(style & required, required);
                assert_eq!(
                    style & WS_EX_TRANSPARENT != 0,
                    matches!(input, Input::Passthrough)
                );
                assert_eq!(IsWindowVisible(hwnd), 0);
                assert!(
                    window
                        .show(WidgetBounds {
                            x: 0,
                            y: 0,
                            width: 0,
                            height: 10
                        })
                        .is_err()
                );
                assert_eq!(IsWindowVisible(hwnd), 0);
                assert_ne!(IsWindow(hwnd), 0);
            }
            drop(window);
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        }
    }
    #[test]
    fn dispatch_does_not_drain_an_entire_self_replenishing_queue() {
        static HANDLED: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "system" fn repost(
            hwnd: HWND,
            message: u32,
            w: WPARAM,
            l: LPARAM,
        ) -> LRESULT {
            unsafe {
                if message == WM_APP {
                    if HANDLED.fetch_add(1, Ordering::SeqCst) < 99 {
                        PostMessageW(hwnd, WM_APP, 0, 0);
                    }
                    0
                } else {
                    DefWindowProcW(hwnd, message, w, l)
                }
            }
        }
        let window = unsafe {
            Window::create(
                "AetherisNativeDispatchTest",
                "Test",
                Some(repost),
                Input::Interactive,
            )
            .unwrap()
        };
        unsafe {
            PostMessageW(window.handle(), WM_APP, 0, 0);
        }
        window.dispatch_messages();
        let handled = HANDLED.load(Ordering::SeqCst);
        assert!(
            handled > 0 && handled < 99,
            "Le rafraîchissement doit reprendre avant épuisement de la file"
        );
    }

    #[test]
    #[ignore = "temporarily uses the interactive Windows desktop"]
    fn native_window_is_topmost_hit_testable_and_painted_on_desktop() {
        use std::time::{Duration, Instant};
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        struct Host {
            hwnd: HWND,
            previous: HWND,
        }
        impl Drop for Host {
            fn drop(&mut self) {
                unsafe {
                    DestroyWindow(self.hwnd);
                    SetForegroundWindow(self.previous);
                }
            }
        }
        unsafe {
            let previous = GetForegroundWindow();
            let host = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Aetheris · test présentation commune").as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                100,
                100,
                640,
                480,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            assert!(!host.is_null());
            let _host = Host {
                hwnd: host,
                previous,
            };
            SetForegroundWindow(host);
            assert_eq!(GetForegroundWindow(), host);
            let window = Window::create(
                "AetherisNativePresentationTest",
                "Test",
                Some(procedure),
                Input::Interactive,
            )
            .unwrap();
            assert_ne!(
                SetLayeredWindowAttributes(window.handle(), 0, 245, LWA_ALPHA),
                0
            );
            let bounds = WidgetBounds {
                x: 150,
                y: 170,
                width: 240,
                height: 60,
            };
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                window.show(bounds).unwrap();
                window.dispatch_messages();
                InvalidateRect(window.handle(), std::ptr::null(), 0);
                UpdateWindow(window.handle());
                assert_ne!(
                    GetWindowLongPtrW(window.handle(), GWL_EXSTYLE) & WS_EX_TOPMOST as isize,
                    0
                );
                let point = POINT {
                    x: bounds.x + 20,
                    y: bounds.y + 20,
                };
                let dc = GetDC(std::ptr::null_mut());
                let pixel = GetPixel(dc, point.x, point.y);
                ReleaseDC(std::ptr::null_mut(), dc);
                if WindowFromPoint(point) == window.handle()
                    && pixel != CLR_INVALID
                    && [0, 8, 16].iter().all(|shift| {
                        ((pixel >> shift) & 255).abs_diff((0x00241d18 >> shift) & 255) <= 12
                    })
                {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "Le widget doit être visible sur le bureau composé"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
            assert_eq!(
                GetForegroundWindow(),
                host,
                "Afficher un widget ne doit pas prendre le focus"
            );
            assert!(
                window
                    .show(WidgetBounds {
                        height: 0,
                        ..bounds
                    })
                    .is_err()
            );
            assert_eq!(IsWindowVisible(window.handle()), 0);
        }
    }
}
