//! A separate non-activating, layered Win32 window. No game memory is read.
use super::widget::{Privacy, TextFrame, Widget, WidgetConfig, WidgetContent};
use std::{
    cell::{Cell, RefCell},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

#[cfg(debug_assertions)]
mod debug_target;
#[cfg(debug_assertions)]
pub use debug_target::DebugTarget;

type TextSource = Arc<Mutex<Arc<dyn WidgetContent<Frame = TextFrame> + Send + Sync>>>;

#[derive(Clone)]
enum Content {
    Custom(TextSource),
    Compass(Arc<Mutex<super::Orientation>>),
}

// Owned pixels-to-paint input. The window procedure never takes the capture
// consumer's mutex or recalculates a target during synchronous Win32 messages.
enum Frame {
    Text { text: String, height: i32 },
    Compass(Vec<super::CompassTick>),
}
impl Frame {
    fn height(&self) -> i32 {
        match self {
            Self::Text { height, .. } => *height,
            Self::Compass(_) => 44,
        }
    }
    fn offset(&self) -> i32 {
        0
    }
}
struct WindowState {
    content: Content,
    config: Arc<Mutex<WidgetConfig>>,
    frame: RefCell<Option<Frame>>,
    painted: Cell<u64>,
    paint_error: RefCell<Option<String>>,
}
impl WidgetContent for Content {
    type Frame = Frame;
    fn snapshot(&self) -> Option<Frame> {
        Content::snapshot(self)
    }
}
impl Content {
    fn config(&self) -> WidgetConfig {
        WidgetConfig::default()
    }

    fn private(&self) -> bool {
        false
    }
    fn configuration_validated(&self) -> bool {
        super::guidance_visibility::configuration_validated()
    }
    fn snapshot(&self) -> Option<Frame> {
        match self {
            Self::Custom(source) => {
                let source = source.lock().unwrap().clone();
                source.snapshot().map(|frame| Frame::Text {
                    text: frame.text,
                    height: i32::from(frame.height),
                })
            }
            Self::Compass(state) => Some(
                state
                    .lock()
                    .unwrap()
                    .ticks(std::time::Instant::now())
                    .map(Frame::Compass)
                    .unwrap_or_else(|| Frame::Text {
                        text: super::ORIENTATION_UNAVAILABLE.into(),
                        height: 44,
                    }),
            ),
        }
    }
}

pub struct OverlayWindow {
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<String>>,
    config: Arc<Mutex<WidgetConfig>>,
    source: Option<TextSource>,
    subscription: Option<Mutex<super::widget::WidgetSubscription>>,
}
impl OverlayWindow {
    /// Bind activation to the shared opcode pipeline. Disabling the window
    /// unsubscribes and clears the consumer before any subsequent activation.
    pub fn with_consumer(
        config: WidgetConfig,
        content: impl WidgetContent<Frame = TextFrame> + Send + Sync + 'static,
        consumer: Arc<Mutex<dyn crate::capture::widgets::Consumer>>,
    ) -> Result<Self, &'static str> {
        let mut window = Self::new(config, content)?;
        window.subscription = Some(Mutex::new(super::widget::WidgetSubscription::new(
            consumer,
            config.enabled,
        )));
        Ok(window)
    }
    /// Start a native text widget using the common presentation lifecycle.
    /// The source may read shared state on each snapshot (every 50 ms).
    pub fn new(
        config: WidgetConfig,
        content: impl WidgetContent<Frame = TextFrame> + Send + Sync + 'static,
    ) -> Result<Self, &'static str> {
        config.validate()?;
        Ok(Self::start_configured(
            Content::Custom(Arc::new(Mutex::new(Arc::new(content)))),
            config,
        ))
    }
    pub fn configure(&self, config: WidgetConfig) -> Result<(), &'static str> {
        config.validate()?;
        if let Some(subscription) = &self.subscription {
            subscription.lock().unwrap().set_enabled(config.enabled);
        }
        *self.config.lock().unwrap() = config;
        Ok(())
    }
    pub fn update_content(
        &self,
        content: impl WidgetContent<Frame = TextFrame> + Send + Sync + 'static,
    ) -> Result<(), &'static str> {
        let source = self
            .source
            .as_ref()
            .ok_or("This window uses a dedicated content source")?;
        *source.lock().unwrap() = Arc::new(content);
        Ok(())
    }
    pub(super) fn start(orientation: Arc<Mutex<super::Orientation>>) -> Self {
        Self::start_content(Content::Compass(orientation))
    }
    fn start_content(content: Content) -> Self {
        let config = content.config();
        Self::start_configured(content, config)
    }
    fn start_configured(content: Content, config: WidgetConfig) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(format!(
            "En attente du {} au premier plan",
            Target::current().label()
        )));
        let cancel = stop.clone();
        let message = status.clone();
        let config = Arc::new(Mutex::new(config));
        let window_config = config.clone();
        let source = match &content {
            Content::Custom(source) => Some(source.clone()),
            _ => None,
        };
        std::thread::spawn(move || {
            if let Err(error) = run_with_config(cancel, message.clone(), content, window_config) {
                *message.lock().unwrap() = format!("Fenêtre d’overlay indisponible : {error}");
            }
        });
        Self {
            stop,
            status,
            config,
            source,
            subscription: None,
        }
    }
    pub fn status(&self) -> String {
        self.status.lock().unwrap().clone()
    }
}
impl Drop for OverlayWindow {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // All painting resources are created and released on this window's thread.
    unsafe {
        match message {
            WM_NCHITTEST => HTTRANSPARENT as LRESULT,
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_PAINT => {
                let mut paint: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut paint);
                let mut rect: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rect);
                let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState;
                let Some(state) = state.as_ref() else {
                    EndPaint(hwnd, &paint);
                    return 0;
                };
                // Hidden windows can still receive paint requests. Apply the
                // private-content gate here too, before generating any text.
                let config = *state.config.lock().unwrap();
                if !config.enabled {
                    EndPaint(hwnd, &paint);
                    return 0;
                }
                if state.content.private() || config.privacy == Privacy::ExcludeFromCapture {
                    let mut affinity = 0;
                    let mut composition = 0;
                    if !super::guidance_visibility::may_show(
                        state.content.configuration_validated(),
                        GetWindowDisplayAffinity(hwnd, &mut affinity) != 0
                            && affinity == WDA_EXCLUDEFROMCAPTURE,
                        windows_sys::Win32::Graphics::Dwm::DwmIsCompositionEnabled(
                            &mut composition,
                        ) == 0
                            && composition != 0,
                    ) {
                        EndPaint(hwnd, &paint);
                        return 0;
                    }
                }
                let frame = state.frame.borrow();
                if frame.is_some() {
                    match paint_layered(hwnd, dc, rect, &frame, config, false) {
                        Ok(()) => {
                            state.painted.set(state.painted.get().saturating_add(1));
                            state.paint_error.replace(None);
                        }
                        Err(error) => {
                            state.paint_error.replace(Some(error.to_string()));
                            ShowWindow(hwnd, SW_HIDE);
                        }
                    }
                }
                EndPaint(hwnd, &paint);
                0
            }
            _ => DefWindowProcW(hwnd, message, w, l),
        }
    }
}

// Render the same content over black and into a white coverage mask. GDI does
// not preserve alpha; the mask supplies antialias coverage for premultiplication.
unsafe fn draw_frame(dc: HDC, mut rect: RECT, frame: &Option<Frame>, mask: bool) {
    unsafe {
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, if mask { 0x00ffffff } else { 0x00f5f5f5 });
        if let Some(Frame::Compass(ticks)) = frame.as_ref() {
            let pen = CreatePen(PS_SOLID, 1, if mask { 0x00ffffff } else { 0x00f5f5f5 });
            let previous = SelectObject(dc, pen);
            for tick in ticks {
                let x = (rect.right / 2) + (tick.offset * 1.8).round() as i32;
                MoveToEx(dc, x, 30, std::ptr::null_mut());
                LineTo(dc, x, if tick.label.is_empty() { 35 } else { 40 });
                let text = wide(tick.label);
                let mut bounds = RECT {
                    left: x - 16,
                    right: x + 16,
                    top: 8,
                    bottom: 28,
                };
                DrawTextW(
                    dc,
                    text.as_ptr(),
                    (text.len() - 1) as i32,
                    &mut bounds,
                    DT_CENTER | DT_SINGLELINE,
                );
            }
            MoveToEx(dc, rect.right / 2, 0, std::ptr::null_mut());
            LineTo(dc, rect.right / 2, 7);
            SelectObject(dc, previous);
            DeleteObject(pen);
        } else if let Some(Frame::Text { text, .. }) = frame.as_ref() {
            let text = wide(text);
            DrawTextW(
                dc,
                text.as_ptr(),
                (text.len() - 1) as i32,
                &mut rect,
                DT_CENTER | DT_WORDBREAK,
            );
        }
    }
}

/// Thread-local DIB/DC ownership; every error path releases native resources.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u8,
    len: usize,
}
impl Surface {
    unsafe fn new(width: i32, height: i32) -> std::io::Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                },
                ..std::mem::zeroed()
            };
            let mut pixels = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &info,
                DIB_RGB_COLORS,
                &mut pixels,
                std::ptr::null_mut(),
                0,
            );
            if bitmap.is_null() {
                let error = std::io::Error::last_os_error();
                DeleteDC(dc);
                return Err(error);
            }
            let previous = SelectObject(dc, bitmap);
            let len = width as usize * height as usize * 4;
            std::ptr::write_bytes(pixels.cast::<u8>(), 0, len);
            Ok(Self {
                dc,
                bitmap,
                previous,
                pixels: pixels.cast(),
                len,
            })
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

unsafe fn paint_layered(
    hwnd: HWND,
    dc: HDC,
    rect: RECT,
    frame: &Option<Frame>,
    config: WidgetConfig,
    _preview: bool,
) -> std::io::Result<()> {
    unsafe {
        let logical = RECT {
            right: i32::from(config.width),
            bottom: frame
                .as_ref()
                .map(Frame::height)
                .unwrap_or(1)
                .clamp(1, i32::from(config.height)),
            ..RECT::default()
        };
        let render = |mask| -> std::io::Result<Surface> {
            let source = Surface::new(logical.right, logical.bottom)?;
            draw_frame(source.dc, logical, frame, mask);
            if logical.right == rect.right && logical.bottom == rect.bottom {
                return Ok(source);
            }
            let scaled = Surface::new(rect.right, rect.bottom)?;
            SetStretchBltMode(scaled.dc, HALFTONE);
            SetBrushOrgEx(scaled.dc, 0, 0, std::ptr::null_mut());
            if StretchBlt(
                scaled.dc,
                0,
                0,
                rect.right,
                rect.bottom,
                source.dc,
                0,
                0,
                logical.right,
                logical.bottom,
                SRCCOPY,
            ) == 0
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(scaled)
        };
        let color = render(false)?;
        let mask = render(true)?;
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(color.pixels, color.len);
        let coverage = std::slice::from_raw_parts(mask.pixels, mask.len);
        for (pixel, mask) in pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(coverage.as_chunks::<4>().0.iter())
        {
            *pixel = super::widget::composite_pixel(
                *pixel,
                mask[0].max(mask[1]).max(mask[2]),
                config.background_opacity,
            );
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (config.opacity * 255.).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let size = SIZE {
            cx: rect.right,
            cy: rect.bottom,
        };
        let origin = POINT { x: 0, y: 0 };
        if UpdateLayeredWindow(
            hwnd,
            dc,
            std::ptr::null(),
            &size,
            color.dc,
            &origin,
            0,
            &blend,
            ULW_ALPHA,
        ) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

enum Target {
    Game,
    #[cfg(debug_assertions)]
    Debug(Arc<DebugTarget>),
}

impl Target {
    fn current() -> Self {
        #[cfg(debug_assertions)]
        if let Some(target) = DebugTarget::selected() {
            return Self::Debug(target);
        }
        Self::Game
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Game => "jeu",
            #[cfg(debug_assertions)]
            Self::Debug(_) => "processus sélectionné",
        }
    }

    fn accepts(&self, pid: u32) -> Result<bool, String> {
        match self {
            Self::Game => match crate::game_process::identify(pid) {
                crate::game_process::GameStatus::Running => Ok(true),
                crate::game_process::GameStatus::Stopped => Ok(false),
                crate::game_process::GameStatus::Unknown => {
                    Err("Identification du processus du jeu indisponible".into())
                }
            },
            #[cfg(debug_assertions)]
            Self::Debug(target) => {
                if !target.is_running() {
                    return Err("Le processus sélectionné est terminé ou inaccessible".into());
                }
                Ok(target.pid == pid)
            }
        }
    }
}

/// Accept only a visible foreground root owned by the target.
/// Client bounds exclude window decorations and work on secondary monitors.
fn foreground_bounds(target: &Target) -> Result<Option<RECT>, String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null()
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || GetAncestor(hwnd, GA_ROOT) != hwnd
        {
            return Ok(None);
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if !target.accepts(pid)? {
            return Ok(None);
        }
        let mut rect: RECT = std::mem::zeroed();
        let mut origin = POINT { x: 0, y: 0 };
        if GetClientRect(hwnd, &mut rect) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
            return Err(format!(
                "Coordonnées de la fenêtre indisponibles : {}",
                std::io::Error::last_os_error()
            ));
        }
        if rect.right < 360 || rect.bottom < 100 {
            return Err("Fenêtre trop petite pour l’overlay".into());
        }
        // Recheck ownership of the foreground after querying the process.
        let mut current_pid = 0;
        GetWindowThreadProcessId(hwnd, &mut current_pid);
        if GetForegroundWindow() != hwnd || current_pid != pid {
            return Ok(None);
        }
        Ok(Some(RECT {
            left: origin.x,
            top: origin.y,
            right: origin.x + rect.right,
            bottom: origin.y + rect.bottom,
        }))
    }
}

fn run_with_config(
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<String>>,
    content: Content,
    config: Arc<Mutex<WidgetConfig>>,
) -> std::io::Result<()> {
    let mut widget =
        Widget::new(*config.lock().unwrap(), content.clone()).map_err(std::io::Error::other)?;
    // Start exactly when there is content and a foreground target, rather than
    // leaving an empty layered window around since GPUI's startup. The probe
    // and live content use the same native class and creation path.
    let initial_frame = loop {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        widget
            .configure(*config.lock().unwrap())
            .map_err(std::io::Error::other)?;
        if let Some(frame) = widget.show() {
            let target = Target::current();
            match foreground_bounds(&target) {
                Ok(Some(_)) => break frame,
                Ok(None) if !matches!(target, Target::Game) => {
                    *status.lock().unwrap() =
                        format!("En attente du {} au premier plan", target.label());
                }
                Ok(None) => {}
                Err(error) => {
                    *status.lock().unwrap() =
                        format!("Fenêtre du {} indisponible : {error}", target.label());
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // Stable storage for WM_PAINT, valid until DestroyWindow returns.
    let state = Box::new(WindowState {
        content,
        config,
        frame: RefCell::new(Some(initial_frame)),
        painted: Cell::new(0),
        paint_error: RefCell::new(None),
    });
    let content = &state.content;
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let name = wide(match content {
            Content::Custom(_) => "AetherisWidget",
            Content::Compass(_) => "AetherisCompassOverlay",
        });
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        // Class registration is shared across toggle cycles. ERROR_CLASS_ALREADY_EXISTS is harmless.
        if RegisterClassW(&class) == 0 && GetLastError() != 1410 {
            return Err(std::io::Error::last_os_error());
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            name.as_ptr(),
            wide("Aetheris · Overlay").as_ptr(),
            WS_POPUP,
            0,
            0,
            360,
            44,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (&*state as *const WindowState) as isize,
        );
        // Keep the last in-game observation when the user switches back to the
        // editor. Otherwise the only observable status is always "waiting".
        let mut last_display = None;
        while !stop.load(Ordering::Acquire) {
            let mut message: MSG = std::mem::zeroed();
            // An active paint queue must not starve visibility/data updates.
            for _ in 0..32 {
                if PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            // Recheck affinity/composition while running; never put an explanation
            // for private guidance into the capturable presence window.
            let config = *state.config.lock().unwrap();
            widget.configure(config).map_err(std::io::Error::other)?;
            let private = content.private() || config.privacy == Privacy::ExcludeFromCapture;
            let mut affinity = 0;
            let mut composition = 0;
            let affinity_set = SetWindowDisplayAffinity(
                hwnd,
                if private {
                    WDA_EXCLUDEFROMCAPTURE
                } else {
                    WDA_NONE
                },
            ) != 0;
            let protection_valid = affinity_set
                && (!private
                    || super::guidance_visibility::may_show(
                        content.configuration_validated(),
                        GetWindowDisplayAffinity(hwnd, &mut affinity) != 0
                            && affinity == WDA_EXCLUDEFROMCAPTURE,
                        windows_sys::Win32::Graphics::Dwm::DwmIsCompositionEnabled(
                            &mut composition,
                        ) == 0
                            && composition != 0,
                    ));
            let frame = protection_valid.then(|| widget.show()).flatten();
            let Some(frame) = frame else {
                ShowWindow(hwnd, SW_HIDE);
                state.frame.replace(None);
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            let layout = config.layout(frame.height(), frame.offset());
            state.frame.replace(Some(frame));
            let target = Target::current();
            let target_name = target.label();
            match foreground_bounds(&target) {
                Ok(Some(rect)) => {
                    if SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        rect.left
                            .saturating_add(layout.x.min(rect.right - rect.left - layout.width)),
                        rect.top.saturating_add(layout.y),
                        layout.width,
                        layout.height,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    ) == 0
                    {
                        ShowWindow(hwnd, SW_HIDE);
                        *status.lock().unwrap() = "Position de l’overlay indisponible".into();
                    } else {
                        // Publish the current snapshot to the layered surface
                        // immediately after showing/moving it, including the
                        // first real detection after a long hidden interval.
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        UpdateWindow(hwnd);
                        if let Some(error) = state.paint_error.borrow().as_ref() {
                            *status.lock().unwrap() =
                                format!("Rendu de l’overlay indisponible : {error}");
                            std::thread::sleep(Duration::from_millis(50));
                            continue;
                        }
                        let mut actual = RECT::default();
                        let positioned = GetWindowRect(hwnd, &mut actual) != 0;
                        let mut cloaked = 0u32;
                        let cloak_known = windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute(
                            hwnd,
                            windows_sys::Win32::Graphics::Dwm::DWMWA_CLOAKED as u32,
                            (&mut cloaked as *mut u32).cast(),
                            std::mem::size_of_val(&cloaked) as u32,
                        ) == 0;
                        let observation = format!(
                            "Fenêtre native ({}, {})–({}, {}) · coordonnées {} · visible {} · masquage DWM {} · {} peintures effectuées",
                            actual.left,
                            actual.top,
                            actual.right,
                            actual.bottom,
                            if positioned {
                                "confirmées"
                            } else {
                                "indisponibles"
                            },
                            if IsWindowVisible(hwnd) != 0 {
                                "oui"
                            } else {
                                "non"
                            },
                            if cloak_known {
                                cloaked.to_string()
                            } else {
                                "indisponible".into()
                            },
                            state.painted.get()
                        );
                        last_display = Some(observation.clone());
                        *status.lock().unwrap() = observation;
                    }
                }
                Ok(None) => {
                    ShowWindow(hwnd, SW_HIDE);
                    let mut message = status.lock().unwrap();
                    if matches!(target, Target::Game)
                        && !message.starts_with("Fenêtre du jeu indisponible")
                    {
                        *message = last_display
                            .as_ref()
                            .map(|last| format!("Jeu hors du premier plan · dernier résultat : {last}"))
                            .unwrap_or_else(|| "En attente du jeu au premier plan · aucun affichage en jeu confirmé".into());
                    } else if !matches!(target, Target::Game) {
                        *message = format!("En attente du {target_name} au premier plan");
                    }
                }
                Err(error) => {
                    ShowWindow(hwnd, SW_HIDE);
                    *status.lock().unwrap() =
                        format!("Fenêtre du {target_name} indisponible : {error}");
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        DestroyWindow(hwnd);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_widgets_replace_content_and_reject_invalid_configuration() {
        // Disabled initialization starts neither a native window nor capture.
        let config = WidgetConfig {
            enabled: false,
            ..WidgetConfig::default()
        };
        let window = OverlayWindow::new(
            config,
            TextFrame {
                text: "First".into(),
                height: 20,
            },
        )
        .unwrap();
        window
            .update_content(TextFrame {
                text: "Updated".into(),
                height: 40,
            })
            .unwrap();
        let source = window.source.as_ref().unwrap().lock().unwrap().clone();
        assert_eq!(
            source.snapshot().unwrap(),
            TextFrame {
                text: "Updated".into(),
                height: 40
            }
        );
        assert!(
            window
                .configure(WidgetConfig { zoom: 0., ..config })
                .is_err()
        );
        assert_eq!(*window.config.lock().unwrap(), config);
        let zoomed = WidgetConfig {
            zoom: 1.5,
            ..config
        };
        window.configure(zoomed).unwrap();
        assert_eq!(*window.config.lock().unwrap(), zoomed);
    }
}
