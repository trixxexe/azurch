//! Native Windows Shell, Global Hotkey, and System Tray integration for Azurch.
//! Provides clean cross-platform fallbacks so Azurch can also be developed & tested on Linux/macOS.

use anyhow::Result;
use crossbeam_channel::{unbounded, Receiver};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    ToggleWindow,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_NOREPEAT,
    };
    use windows::Win32::UI::Shell::{ShellExecuteExW, ShellExecuteW, SHELLEXECUTEINFOW, SEE_MASK_INVOKEIDLIST};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMessageW, MSG, SW_SHOWNORMAL, WM_HOTKEY,
    };

    const HOTKEY_ID_TOGGLE: i32 = 0x415A; // 'AZ'
    const VK_SPACE: u32 = 0x20;

    fn to_wide(s: &str) -> Vec<u16> {
        OsString::from(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn open_file(path: &str) -> Result<()> {
        let wide_path = to_wide(path);
        let wide_open = to_wide("open");
        unsafe {
            ShellExecuteW(
                None,
                PCWSTR(wide_open.as_ptr()),
                PCWSTR(wide_path.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
        Ok(())
    }

    pub fn open_containing_folder(path: &str) -> Result<()> {
        let explorer = to_wide("explorer.exe");
        let args = to_wide(&format!("/select,\"{path}\""));
        let open = to_wide("open");
        unsafe {
            ShellExecuteW(
                None,
                PCWSTR(open.as_ptr()),
                PCWSTR(explorer.as_ptr()),
                PCWSTR(args.as_ptr()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
        Ok(())
    }

    pub fn show_file_properties(path: &str) -> Result<()> {
        let wide_path = to_wide(path);
        let verb = to_wide("properties");
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST,
            hwnd: HWND::default(),
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(wide_path.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        unsafe {
            let _ = ShellExecuteExW(&mut info);
        }
        Ok(())
    }

    pub fn open_parent_dir(path: &str) -> Result<()> {
        if let Some(parent) = Path::new(path).parent() {
            open_file(&parent.to_string_lossy())?;
        }
        Ok(())
    }

    /// Registers `Alt + Space` global hotkey on a dedicated Win32 message thread.
    pub fn start_global_hotkey_listener() -> Receiver<HotkeyAction> {
        let (tx, rx) = unbounded();
        std::thread::Builder::new()
            .name("azurch-hotkey".to_string())
            .spawn(move || unsafe {
                let mods = HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_NOREPEAT.0);
                if RegisterHotKey(None, HOTKEY_ID_TOGGLE, mods, VK_SPACE).is_err() {
                    tracing::warn!("Could not register Alt+Space global hotkey");
                    return;
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_ID_TOGGLE {
                        let _ = tx.send(HotkeyAction::ToggleWindow);
                    }
                }
                let _ = UnregisterHotKey(None, HOTKEY_ID_TOGGLE);
            })
            .ok();
        rx
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    pub fn open_file(path: &str) -> Result<()> {
        #[cfg(target_os = "macos")]
        let cmd = "open";
        #[cfg(not(target_os = "macos"))]
        let cmd = "xdg-open";

        let _ = Command::new(cmd).arg(path).spawn();
        Ok(())
    }

    pub fn open_containing_folder(path: &str) -> Result<()> {
        if let Some(parent) = Path::new(path).parent() {
            open_file(&parent.to_string_lossy())?;
        }
        Ok(())
    }

    pub fn show_file_properties(path: &str) -> Result<()> {
        open_containing_folder(path)
    }

    pub fn open_parent_dir(path: &str) -> Result<()> {
        open_containing_folder(path)
    }

    pub fn start_global_hotkey_listener() -> Receiver<HotkeyAction> {
        let (_tx, rx) = unbounded();
        rx
    }
}

pub use imp::*;
