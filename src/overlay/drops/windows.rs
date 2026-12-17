//! Provisional native presenter. Window ownership, input and domain state stay
//! independent of the final widget design.
use super::{Config, Widget};
use crate::{
    overlay::{
        native::{Input, Window as NativeWindow},
        widget::WidgetBounds,
    },
    twitch_drops::{self, service},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Input::KeyboardAndMouse::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
};

pub(super) struct Window {
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<String>>,
    #[cfg(debug_assertions)]
    debug_preview: Arc<AtomicBool>,
}
impl Window {
    pub fn start(config: Arc<Mutex<Config>>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new("En attente du jeu au premier plan".into()));
        let cancel = stop.clone();
        let message = status.clone();
        let debug_preview = Arc::new(AtomicBool::new(false));
        let preview = debug_preview.clone();
        std::thread::spawn(move || {
            if let Err(e) = run(config, cancel, message.clone(), preview) {
                *message.lock().unwrap() = format!("Overlay Drops indisponible : {e}");
            }
        });
        Self {
            stop,
            status,
            #[cfg(debug_assertions)]
            debug_preview,
        }
    }
    #[cfg(debug_assertions)]
    pub fn set_debug_preview(&self, enabled: bool) {
        self.debug_preview.store(enabled, Ordering::Release);
    }
    pub fn status(&self) -> String {
        self.status.lock().unwrap().clone()
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

enum Action {
    Toggle,
    Select(String),
    Hide,
    Link(String),
}
struct Target {
    rect: RECT,
    label: String,
    action: Action,
}
struct State {
    widget: Widget,
    targets: Vec<Target>,
    scroll: usize,
    pending: Option<mpsc::Receiver<Result<(), String>>>,
    error: Option<String>,
    scale: f32,
    preview: bool,
    preview_hidden: bool,
}
impl State {
    fn click(&mut self, x: i32, y: i32) {
        let Some(target) = self.targets.iter().find(|t| inside(&t.rect, x, y)) else {
            return;
        };
        match &target.action {
            Action::Toggle => {
                self.widget.toggle();
                self.scroll = 0;
            }
            Action::Select(id) => {
                self.widget.select(id);
                self.scroll = 0;
            }
            Action::Hide => {
                if self.preview {
                    self.preview_hidden = true;
                    return;
                }
                if self.pending.is_some() {
                    return;
                }
                if let Some(campaign) = self.widget.selected() {
                    match service::shared().and_then(|s| s.set_hidden(campaign.id.clone(), true)) {
                        Ok(receiver) => {
                            self.pending = Some(receiver);
                            self.error = None;
                        }
                        Err(e) => {
                            self.error = Some(e.to_string());
                        }
                    }
                }
            }
            Action::Link(url) => {
                // Only an explicit click opens the known source link.
                if reqwest::Url::parse(url)
                    .is_ok_and(|url| url.scheme() == "https" && url.host_str().is_some())
                {
                    unsafe {
                        let result = ShellExecuteW(
                            std::ptr::null_mut(),
                            wide("open").as_ptr(),
                            wide(url).as_ptr(),
                            std::ptr::null(),
                            std::ptr::null(),
                            SW_SHOWNORMAL,
                        );
                        if result as isize <= 32 {
                            self.error = Some("Ouverture du lien impossible".into());
                        }
                    }
                }
            }
        }
    }
    fn update(&mut self, enabled: bool, preview: bool) {
        let preview = cfg!(debug_assertions) && preview;
        if self.preview != preview {
            self.preview_hidden = false;
            self.widget.close();
            self.scroll = 0;
            self.error = None;
        }
        self.preview = preview;
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(result) => {
                    self.error = result.err();
                    self.pending = None;
                    self.scroll = 0;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("Masquage non sauvegardé".into());
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if !enabled {
            self.widget
                .update(&Default::default(), twitch_drops::now(), false);
            return;
        }
        if preview {
            let mut snapshot = super::preview();
            snapshot.campaigns[0].user.hidden = self.preview_hidden;
            self.widget.update(&snapshot, 0, true);
            return;
        }
        match service::shared() {
            Ok(service) => self
                .widget
                .update(&service.snapshot(), twitch_drops::now(), enabled),
            Err(e) => {
                self.widget
                    .update(&Default::default(), twitch_drops::now(), enabled);
                self.error = Some(e.to_string());
            }
        }
    }
}
fn inside(rect: &RECT, x: i32, y: i32) -> bool {
    rect.left <= x && x < rect.right && rect.top <= y && y < rect.bottom
}
unsafe fn text(dc: HDC, rect: RECT, label: &str) {
    unsafe {
        let mut rect = rect;
        let label = wide(label);
        DrawTextW(
            dc,
            label.as_ptr(),
            (label.len() - 1) as i32,
            &mut rect,
            DT_SINGLELINE | DT_END_ELLIPSIS | DT_VCENTER | DT_NOPREFIX,
        );
    }
}
unsafe fn paint(hwnd: HWND, state: &mut State) {
    unsafe {
        let mut paint: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut paint);
        let mut bounds: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut bounds);
        let brush = CreateSolidBrush(0x00241d18);
        FillRect(dc, &bounds, brush);
        DeleteObject(brush);
        let font = GetStockObject(DEFAULT_GUI_FONT);
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00f5f5f5);
        let s = state.scale;
        let unit = |v: i32| (v as f32 * s).round() as i32;
        let row = unit(30);
        let pad = unit(8);
        state.targets.clear();
        state.targets.push(Target {
            rect: RECT {
                left: pad,
                top: 0,
                right: bounds.right - pad,
                bottom: row,
            },
            label: format!(
                "Drops · {} {}  {}",
                state.widget.campaigns().len(),
                if state.preview { "· Fictif" } else { "" },
                if state.widget.popup_open() {
                    "Fermer"
                } else {
                    "Ouvrir"
                }
            ),
            action: Action::Toggle,
        });
        if state.widget.popup_open() {
            let mut y = row + pad;
            for campaign in state.widget.campaigns() {
                state.targets.push(Target {
                    rect: RECT {
                        left: pad,
                        top: y,
                        right: bounds.right - pad,
                        bottom: y + row,
                    },
                    label: format!(
                        "{} {}",
                        if state.widget.selected().is_some_and(|c| c.id == campaign.id) {
                            "●"
                        } else {
                            "○"
                        },
                        campaign.title.as_deref().unwrap_or("Campagne sans titre")
                    ),
                    action: Action::Select(campaign.id.clone()),
                });
                y += row;
            }
            state.targets.push(Target {
                rect: RECT {
                    left: pad,
                    top: y,
                    right: bounds.right - pad,
                    bottom: y + row,
                },
                label: if state.pending.is_some() {
                    "Masquage en cours…".into()
                } else {
                    "Masquer cette campagne".into()
                },
                action: Action::Hide,
            });
            y += row;
            if let Some(c) = state.widget.selected() {
                if let Some(url) = c.raw["detailsURL"].as_str().filter(|url| !url.is_empty()) {
                    state.targets.push(Target {
                        rect: RECT {
                            left: pad,
                            top: y,
                            right: bounds.right - pad,
                            bottom: y + row,
                        },
                        label: "Ouvrir le lien officiel".into(),
                        action: Action::Link(url.into()),
                    });
                    y += row;
                }
                let mut lines = vec![c.user.region.label().into()];
                if let Some(description) = c.raw["description"].as_str() {
                    lines.push(description.into());
                }
                if let Some(allow) = c.raw.get("allow") {
                    let channels = allow["channels"].as_array().map(|channels| {
                        channels
                            .iter()
                            .filter_map(|c| {
                                c["displayName"].as_str().or_else(|| c["name"].as_str())
                            })
                            .collect::<Vec<_>>()
                            .join(", ")
                    });
                    lines.push(match allow["isEnabled"].as_bool() {
                        Some(false) => "Chaînes : streams AION 2 éligibles aux Drops".into(),
                        Some(true) if channels.as_ref().is_some_and(|c| !c.is_empty()) => {
                            format!("Chaînes : {}", channels.unwrap())
                        }
                        _ => "Chaînes éligibles : non renseignées".into(),
                    });
                }
                match &c.rewards {
                    Some(rewards) if !rewards.is_empty() => {
                        for r in rewards {
                            lines.push(
                                r.name
                                    .clone()
                                    .unwrap_or_else(|| "Récompense inconnue".into()),
                            );
                            if r.tier_name != r.name {
                                lines.push(format!(
                                    "Palier : {}",
                                    r.tier_name.as_deref().unwrap_or("inconnu")
                                ));
                            }
                            lines.push(format!(
                                "Visionnage : {} · Abonnements : {}",
                                r.required_minutes
                                    .map(|v| format!("{v} min"))
                                    .unwrap_or_else(|| "inconnu".into()),
                                r.required_subs
                                    .map(|v| v.to_string())
                                    .unwrap_or_else(|| "inconnu".into())
                            ));
                            lines.push("Image indisponible".into());
                            if r.raw_tier
                                .get("preconditionDrops")
                                .is_some_and(|v| !v.is_null())
                            {
                                lines.push(
                                    "Conditions supplémentaires : vérifier le lien officiel".into(),
                                );
                            }
                            if let Some(repeat) = r.raw_tier.get("repeat").filter(|v| !v.is_null())
                            {
                                match (repeat["times"].as_u64(), repeat["everyHours"].as_u64()) {
                                    (Some(times), Some(hours)) => lines.push(format!(
                                        "À répéter {times} fois, à {hours} h d’intervalle"
                                    )),
                                    _ => {
                                        lines.push("Répétition : vérifier le lien officiel".into())
                                    }
                                }
                            }
                        }
                    }
                    _ => lines.push("Récompenses non renseignées".into()),
                }
                if let Some(error) = &state.error {
                    lines.insert(0, format!("Erreur : {error}"));
                }
                let visible_rows = ((bounds.bottom - y) / row).max(1) as usize;
                state.scroll = state.scroll.min(lines.len().saturating_sub(visible_rows));
                for line in lines.iter().skip(state.scroll) {
                    if y + row > bounds.bottom {
                        break;
                    }
                    text(
                        dc,
                        RECT {
                            left: pad,
                            top: y,
                            right: bounds.right - pad,
                            bottom: y + row,
                        },
                        line,
                    );
                    y += row;
                }
            }
        }
        for target in &state.targets {
            text(dc, target.rect, &target.label);
        }
        SelectObject(dc, old);
        EndPaint(hwnd, &paint);
    }
}
unsafe extern "system" fn procedure(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
        match message {
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_NCHITTEST => HTCLIENT as LRESULT,
            WM_ERASEBKGND => 1,
            WM_LBUTTONUP if !state.is_null() => {
                (*state).click(l as i16 as i32, (l >> 16) as i16 as i32);
                0
            }
            WM_MOUSEWHEEL if !state.is_null() => {
                if (w >> 16) as i16 > 0 {
                    (*state).scroll = (*state).scroll.saturating_sub(3);
                } else {
                    (*state).scroll = (*state).scroll.saturating_add(3);
                }
                0
            }
            WM_PAINT if !state.is_null() => {
                paint(hwnd, &mut *state);
                0
            }
            _ => DefWindowProcW(hwnd, message, w, l),
        }
    }
}
fn run(
    config: Arc<Mutex<Config>>,
    stop: Arc<AtomicBool>,
    status: Arc<Mutex<String>>,
    debug_preview: Arc<AtomicBool>,
) -> std::io::Result<()> {
    let mut state = Box::new(State {
        widget: Widget::default(),
        targets: vec![],
        scroll: 0,
        pending: None,
        error: None,
        scale: 1.0,
        preview: false,
        preview_hidden: false,
    });
    unsafe {
        let native_window = NativeWindow::create(
            "AetherisDropsOverlay",
            "Aetheris · Drops",
            Some(procedure),
            Input::Interactive,
        )?;
        let hwnd = native_window.handle();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *state as *mut State) as isize);
        if SetLayeredWindowAttributes(hwnd, 0, 245, LWA_ALPHA) == 0 {
            let error = std::io::Error::last_os_error();
            return Err(error);
        }
        let mut left_down = false;
        while !stop.load(Ordering::Acquire) {
            native_window.dispatch_messages();
            let config = config.lock().unwrap().clone();
            state.scale = config.scale;
            state.update(config.enabled, debug_preview.load(Ordering::Acquire));
            let pressed = GetAsyncKeyState(VK_LBUTTON as i32) < 0;
            if state.widget.popup_open() {
                let mut cursor: POINT = std::mem::zeroed();
                let mut rect: RECT = std::mem::zeroed();
                GetCursorPos(&mut cursor);
                GetWindowRect(hwnd, &mut rect);
                // Observe outside clicks without capture or reinjection: the game
                // still receives the original input on its own surface.
                if GetAsyncKeyState(VK_ESCAPE as i32) < 0
                    || (pressed && !left_down && !inside(&rect, cursor.x, cursor.y))
                {
                    state.widget.close();
                }
            }
            left_down = pressed;
            let (bounds, target_error) = match crate::overlay::current_target_bounds() {
                Ok(bounds) => (bounds, None),
                Err(error) => (None, Some(error)),
            };
            if let Some(rect) = bounds.filter(|_| !state.widget.campaigns().is_empty()) {
                let width = ((if state.widget.popup_open() {
                    420.0
                } else {
                    160.0
                }) * config.scale)
                    .round() as i32;
                let height = ((if state.widget.popup_open() {
                    540.0
                } else {
                    36.0
                }) * config.scale)
                    .round() as i32;
                let width = width.min(rect.right - rect.left);
                let height = height.min(rect.bottom - rect.top);
                let x =
                    rect.left + ((rect.right - rect.left - width) as f32 * config.x).round() as i32;
                let y =
                    rect.top + ((rect.bottom - rect.top - height) as f32 * config.y).round() as i32;
                if let Err(error) = native_window.show(WidgetBounds {
                    x,
                    y,
                    width,
                    height,
                }) {
                    *status.lock().unwrap() =
                        format!("Position de l’overlay indisponible : {error}");
                } else {
                    *status.lock().unwrap() =
                        "Widget Drops disponible sur la cible au premier plan".into();
                }
            } else {
                native_window.hide();
                state.widget.close();
                *status.lock().unwrap() = target_error.unwrap_or_else(|| {
                    "En attente de la cible au premier plan ou d’une campagne admissible".into()
                });
            }
            InvalidateRect(hwnd, std::ptr::null(), 0);
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

    /// Opt-in integration check: creates a real foreground host and verifies
    /// pixels painted by the actual overlay thread, without Twitch or the game.
    #[test]
    #[ignore = "temporarily uses the interactive Windows desktop"]
    fn debug_overlay_is_visible_and_painted_on_a_selected_process() {
        use crate::overlay::DebugTarget;
        use std::time::Instant;
        struct Host {
            hwnd: HWND,
            previous: HWND,
        }
        impl Drop for Host {
            fn drop(&mut self) {
                DebugTarget::select(None);
                unsafe {
                    DestroyWindow(self.hwnd);
                    SetForegroundWindow(self.previous);
                }
            }
        }
        unsafe extern "system" fn find_overlay(
            hwnd: HWND,
            result: LPARAM,
        ) -> windows_sys::core::BOOL {
            unsafe {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid != std::process::id() {
                    return 1;
                }
                let mut name = [0u16; 128];
                let length = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
                if String::from_utf16_lossy(&name[..length as usize]) == "AetherisDropsOverlay" {
                    *(result as *mut HWND) = hwnd;
                    return 0;
                }
                1
            }
        }
        unsafe {
            let previous = GetForegroundWindow();
            let hwnd = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Aetheris · test cible Drops").as_ptr(),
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
            assert!(!hwnd.is_null(), "{}", std::io::Error::last_os_error());
            let _host = Host { hwnd, previous };
            SetForegroundWindow(hwnd);
            assert_eq!(
                GetForegroundWindow(),
                hwnd,
                "La fenêtre de test doit obtenir le premier plan"
            );
            let target = DebugTarget::list()
                .unwrap()
                .into_iter()
                .find(|t| t.pid == std::process::id())
                .unwrap();
            DebugTarget::select(Some(target));
            let window = Window::start(Arc::new(Mutex::new(Config {
                enabled: true,
                ..Default::default()
            })));
            window.set_debug_preview(true);
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut last_pixel = CLR_INVALID;
            loop {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                let mut overlay: HWND = std::ptr::null_mut();
                EnumWindows(Some(find_overlay), (&mut overlay as *mut HWND) as LPARAM);
                if !overlay.is_null() && IsWindowVisible(overlay) != 0 {
                    assert_ne!(
                        GetWindowLongPtrW(overlay, GWL_EXSTYLE) & WS_EX_TOPMOST as isize,
                        0,
                        "Un widget déclaré visible doit appartenir à la bande TOPMOST"
                    );
                    UpdateWindow(overlay);
                    let mut bounds: RECT = std::mem::zeroed();
                    GetWindowRect(overlay, &mut bounds);
                    let point = POINT {
                        x: (bounds.left + bounds.right) / 2,
                        y: bounds.top + 2,
                    };
                    let hit = WindowFromPoint(point);
                    assert_eq!(
                        hit, overlay,
                        "La fenêtre cible ne doit pas recouvrir le widget"
                    );
                    // Read the composed desktop, not the backing DC: painting a
                    // hidden surface must not make this integration check pass.
                    let dc = GetDC(std::ptr::null_mut());
                    last_pixel = GetPixel(dc, point.x, point.y);
                    ReleaseDC(std::ptr::null_mut(), dc);
                    if last_pixel != CLR_INVALID
                        && [0, 8, 16].iter().all(|shift| {
                            ((last_pixel >> shift) & 255).abs_diff((0x00241d18 >> shift) & 255)
                                <= 12
                        })
                    {
                        println!("Overlay visible, pixel de fond peint : {last_pixel:#x}");
                        break;
                    }
                }
                assert!(
                    Instant::now() < deadline,
                    "Overlay non peint : pixel={last_pixel:#x}, état={}",
                    window.status()
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    #[test]
    fn native_debug_preview_hides_locally_without_initializing_the_catalog() {
        let mut state = State {
            widget: Widget::default(),
            targets: vec![],
            scroll: 0,
            pending: None,
            error: None,
            scale: 1.0,
            preview: false,
            preview_hidden: false,
        };
        state.update(true, true);
        assert!(state.preview);
        assert_eq!(state.widget.campaigns().len(), 1);
        assert!(
            state
                .widget
                .selected()
                .unwrap()
                .title
                .as_ref()
                .unwrap()
                .contains("fictif")
        );
        state.targets.push(Target {
            rect: RECT {
                left: 0,
                top: 0,
                right: 10,
                bottom: 10,
            },
            label: String::new(),
            action: Action::Hide,
        });
        state.click(1, 1);
        state.update(true, true);
        assert!(state.widget.campaigns().is_empty());
        assert!(state.pending.is_none());
        state.update(false, false);
        assert!(!state.preview_hidden);
        state.update(true, true);
        assert_eq!(state.widget.campaigns().len(), 1);
        state.update(false, true);
        assert!(state.widget.campaigns().is_empty());
    }
}
