use std::{
    collections::BTreeMap,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{Arc, Mutex},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WAIT_TIMEOUT},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    UI::WindowsAndMessaging::*,
};
use windows_sys::core::BOOL;

static SELECTED: Mutex<Option<Arc<DebugTarget>>> = Mutex::new(None);

/// Keep the process instance alive as a kernel object so a recycled PID cannot
/// redirect the overlay to a different application.
#[derive(Clone)]
pub struct DebugTarget {
    pub pid: u32,
    pub title: String,
    process: Arc<OwnedHandle>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::windows::Target;

    #[test]
    fn selected_process_replaces_automatic_detection_until_reset() {
        let pid = std::process::id();
        let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!raw.is_null());
        let target = DebugTarget {
            pid,
            title: "Test overlay".into(),
            process: Arc::new(unsafe { OwnedHandle::from_raw_handle(raw) }),
        };
        DebugTarget::select(Some(target));
        let selected = Target::current();
        DebugTarget::select(None);

        assert!(selected.accepts(pid).unwrap());
        assert!(!selected.accepts(0).unwrap());
        assert!(matches!(Target::current(), Target::Game));
        assert!(!Target::current().accepts(pid).unwrap());
    }
}

impl DebugTarget {
    pub fn selected() -> Option<Arc<Self>> {
        SELECTED.lock().unwrap().clone()
    }

    pub fn select(target: Option<Self>) {
        *SELECTED.lock().unwrap() = target.map(Arc::new);
    }

    pub fn list() -> std::io::Result<Vec<Self>> {
        let mut targets = BTreeMap::<u32, Self>::new();
        if unsafe {
            EnumWindows(
                Some(collect_target),
                (&mut targets as *mut BTreeMap<u32, Self>) as LPARAM,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        let mut targets: Vec<_> = targets.into_values().collect();
        targets.sort_by(|a, b| a.title.cmp(&b.title).then(a.pid.cmp(&b.pid)));
        Ok(targets)
    }

    pub fn is_running(&self) -> bool {
        unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
}

unsafe extern "system" fn collect_target(hwnd: HWND, context: LPARAM) -> BOOL {
    // EnumWindows calls back synchronously with a pointer to the local map.
    unsafe {
        if IsWindowVisible(hwnd) == 0
            || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOOLWINDOW as isize != 0
        {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let targets = &mut *(context as *mut BTreeMap<u32, DebugTarget>);
        if pid == 0 || targets.contains_key(&pid) {
            return 1;
        }
        let raw = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if raw.is_null() {
            return 1;
        }
        let process = OwnedHandle::from_raw_handle(raw);
        let mut title = [0; 512];
        let length = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        let mut current_pid = 0;
        GetWindowThreadProcessId(hwnd, &mut current_pid);
        if length > 0 && current_pid == pid {
            let title = String::from_utf16_lossy(&title[..length as usize]);
            if !title.trim().is_empty() {
                targets.insert(
                    pid,
                    DebugTarget {
                        pid,
                        title,
                        process: Arc::new(process),
                    },
                );
            }
        }
        1
    }
}
