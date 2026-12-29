//! Native Windows Shell, Global Hotkey, Single-Instance, Restart Manager (File Locks),
//! and Terminal integration for Azurch.
//! Provides clean cross-platform fallbacks so Azurch can also be developed & tested on Linux/macOS.

use anyhow::Result;
use crossbeam_channel::{unbounded, Receiver};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    ToggleWindow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayAction {
    ShowHide,
    RebuildIndex,
    OpenFolder(String),
    Quit,
}

#[derive(Debug, Clone)]
pub struct LockingProcess {
    pub pid: u32,
    pub name: String,
    pub app_type: String,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::Path;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_MORE_DATA, HWND,
    };
    use windows::Win32::System::RestartManager::{
        RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY,
        RM_PROCESS_INFO,
    };
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_NOREPEAT,
    };
    use windows::Win32::UI::Shell::{
        SHFileOperationW, ShellExecuteExW, ShellExecuteW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION,
        FOF_NOERRORUI, FO_DELETE, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW, SHFILEOPSTRUCTW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetMessageW, IsIconic, SetForegroundWindow, ShowWindow, MSG, SW_RESTORE,
        SW_SHOW, SW_SHOWNORMAL, WM_HOTKEY,
    };

    const HOTKEY_ID_TOGGLE: i32 = 0x415A; // 'AZ'
    const VK_SPACE: u32 = 0x20;

    fn to_wide(s: &str) -> Vec<u16> {
        OsString::from(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn check_shell_execute(ret: windows::Win32::Foundation::HINSTANCE, target: &str) -> Result<()> {
        let code = ret.0 as isize;
        if code <= 32 {
            anyhow::bail!("ShellExecuteW failed for {target} (code {code})");
        }
        Ok(())
    }

    /// Runs a shell action on a detached worker thread so Win32 modal/COM message pumps
    /// inside `ShellExecuteW` / `ShellExecuteExW` never re-enter GPUI's UI thread and
    /// panic on `RefCell already borrowed`.
    fn spawn_shell_op(name: &'static str, f: impl FnOnce() -> Result<()> + Send + 'static) -> Result<()> {
        std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || {
                let _ = f();
            })?;
        Ok(())
    }

    pub fn open_file(path: &str) -> Result<()> {
        let path = path.to_string();
        spawn_shell_op("azurch-open", move || {
            let wide_path = to_wide(&path);
            let wide_open = to_wide("open");
            let ret = unsafe {
                ShellExecuteW(
                    None,
                    PCWSTR(wide_open.as_ptr()),
                    PCWSTR(wide_path.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            check_shell_execute(ret, &path)
        })
    }

    pub fn open_containing_folder(path: &str) -> Result<()> {
        let path = path.to_string();
        spawn_shell_op("azurch-reveal", move || {
            let explorer = to_wide("explorer.exe");
            let args = to_wide(&format!("/select,\"{path}\""));
            let open = to_wide("open");
            let ret = unsafe {
                ShellExecuteW(
                    None,
                    PCWSTR(open.as_ptr()),
                    PCWSTR(explorer.as_ptr()),
                    PCWSTR(args.as_ptr()),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            check_shell_execute(ret, &path)
        })
    }

    pub fn open_in_terminal(path: &str) -> Result<()> {
        let path = path.to_string();
        spawn_shell_op("azurch-term", move || {
            let p = Path::new(&path);
            let dir = if p.is_dir() {
                p
            } else {
                p.parent().unwrap_or(p)
            };
            let dir_str = dir.to_string_lossy();
            let wt = to_wide("wt.exe");
            let args = to_wide(&format!("-d \"{dir_str}\""));
            let open = to_wide("open");
            let ret = unsafe {
                ShellExecuteW(
                    None,
                    PCWSTR(open.as_ptr()),
                    PCWSTR(wt.as_ptr()),
                    PCWSTR(args.as_ptr()),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            check_shell_execute(ret, &dir_str)
        })
    }

    pub fn show_file_properties(path: &str) -> Result<()> {
        let path = path.to_string();
        spawn_shell_op("azurch-props", move || {
            let wide_path = to_wide(&path);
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
                ShellExecuteExW(&mut info)?;
            }
            Ok(())
        })
    }

    pub fn open_with_dialog(path: &str) -> Result<()> {
        let path = path.to_string();
        spawn_shell_op("azurch-openwith", move || {
            let rundll = to_wide("rundll32.exe");
            let args = to_wide(&format!("shell32.dll,OpenAs_RunDLL {path}"));
            let open = to_wide("open");
            let ret = unsafe {
                ShellExecuteW(
                    None,
                    PCWSTR(open.as_ptr()),
                    PCWSTR(rundll.as_ptr()),
                    PCWSTR(args.as_ptr()),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            check_shell_execute(ret, &path)
        })
    }

    pub fn copy_image_to_clipboard(path: &str) -> Result<()> {
        let escaped = path.replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
             $img = [System.Drawing.Image]::FromFile('{escaped}'); \
             [System.Windows.Forms.Clipboard]::SetImage($img); \
             $img.Dispose()"
        );
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-STA", "-WindowStyle", "Hidden", "-Command", &script])
            .status()?;
        if !status.success() {
            anyhow::bail!("Copy image failed (exit {status})");
        }
        Ok(())
    }

    pub fn move_to_recycle_bin(path: &str) -> Result<()> {
        // SHFileOperationW requires double-null-terminated pFrom
        let mut wide: Vec<u16> = OsString::from(path).encode_wide().collect();
        wide.push(0);
        wide.push(0);
        let mut op = SHFILEOPSTRUCTW {
            hwnd: HWND::default(),
            wFunc: FO_DELETE,
            pFrom: PCWSTR(wide.as_ptr()),
            pTo: PCWSTR::null(),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI).0 as u16,
            fAnyOperationsAborted: false.into(),
            hNameMappings: std::ptr::null_mut(),
            lpszProgressTitle: PCWSTR::null(),
        };
        let code = unsafe { SHFileOperationW(&mut op) };
        if code != 0 {
            anyhow::bail!("SHFileOperationW failed with code {code}");
        }
        Ok(())
    }

    /// Queries Windows Restart Manager to list processes currently locking `path` (Argus-style).
    pub fn find_locking_processes(path: &str) -> Vec<LockingProcess> {
        let mut session_handle: u32 = 0;
        let mut session_key = [0u16; (CCH_RM_SESSION_KEY as usize) + 1];

        let err = unsafe { RmStartSession(&mut session_handle, Some(0), PWSTR(session_key.as_mut_ptr())) };
        if err.0 != 0 {
            return Vec::new();
        }

        let wide_path = to_wide(path);
        let resources = [PCWSTR(wide_path.as_ptr())];
        let reg_err = unsafe {
            RmRegisterResources(session_handle, Some(&resources), None, None)
        };

        let mut results = Vec::new();
        if reg_err.0 == 0 {
            let mut needed = 0u32;
            let mut count = 0u32;
            let mut reboot_reasons = 0u32;
            let first = unsafe {
                RmGetList(
                    session_handle,
                    &mut needed,
                    &mut count,
                    None,
                    &mut reboot_reasons,
                )
            };
            if first == ERROR_MORE_DATA && needed > 0 {
                let mut infos = vec![RM_PROCESS_INFO::default(); needed as usize];
                count = needed;
                let second = unsafe {
                    RmGetList(
                        session_handle,
                        &mut needed,
                        &mut count,
                        Some(infos.as_mut_ptr()),
                        &mut reboot_reasons,
                    )
                };
                if second.0 == 0 {
                    for info in infos.into_iter().take(count as usize) {
                        let end = info
                            .strAppName
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(info.strAppName.len());
                        let name = OsString::from_wide(&info.strAppName[..end])
                            .to_string_lossy()
                            .into_owned();
                        results.push(LockingProcess {
                            pid: info.Process.dwProcessId,
                            name,
                            app_type: format!("{:?}", info.ApplicationType),
                        });
                    }
                }
            }
        }

        unsafe {
            let _ = RmEndSession(session_handle);
        }
        results
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: HWND,
            dw_attribute: u32,
            pv_attribute: *const std::ffi::c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    /// Returns `true` if the current process is running with Administrator privileges.
    pub fn is_elevated() -> bool {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Security::{
            GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
        };
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        let mut token = HANDLE::default();
        let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_ok();
        if !ok {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let info_ok = unsafe {
            GetTokenInformation(
                token,
                TokenElevation,
                Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret_len,
            )
        }
        .is_ok();
        unsafe {
            let _ = CloseHandle(token);
        }
        info_ok && elevation.TokenIsElevated != 0
    }

    /// Relaunches the current Azurch executable elevated via UAC (`ShellExecuteW("runas")`).
    pub fn relaunch_as_admin() -> Result<()> {
        let exe = std::env::current_exe()?;
        let exe_w = to_wide(&exe.to_string_lossy());
        let verb_w = to_wide("runas");
        let ret = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb_w.as_ptr()),
                PCWSTR(exe_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        check_shell_execute(ret, "runas")
    }

    /// Queries the GitHub Releases API for the latest tag and HTML URL (`(tag_name, html_url)`).
    pub fn check_latest_github_release(repo: &str) -> Result<Option<(String, String)>> {
        let url = format!("https://api.github.com/repos/{repo}/releases/latest");
        let script = format!(
            "$r = Invoke-RestMethod -Uri '{url}' -Headers @{{'User-Agent'='Azurch'}} -TimeoutSec 10; \
             Write-Output \"$($r.tag_name)|$($r.html_url)\""
        );
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .output()?;
        if !output.status.success() {
            return Ok(None);
        }
        let line = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if let Some((tag, html)) = line.split_once('|')
            && !tag.is_empty()
        {
            return Ok(Some((tag.to_string(), html.to_string())));
        }
        Ok(None)
    }

    pub fn open_url(url: &str) -> Result<()> {
        open_file(url)
    }

    /// Downloads `Azurch-Setup-x64.exe` and its `.sha256` checksum from the given GitHub
    /// release tag into `%TEMP%`, verifies the SHA-256 hash, and returns the installer path.
    pub fn download_and_verify_update(repo: &str, tag: &str) -> Result<std::path::PathBuf> {
        let base = format!("https://github.com/{repo}/releases/download/{tag}");
        let temp_dir = std::env::temp_dir().join("azurch-update");
        std::fs::create_dir_all(&temp_dir)?;
        let exe_path = temp_dir.join("Azurch-Setup-x64.exe");
        let sha_path = temp_dir.join("Azurch-Setup-x64.exe.sha256");

        let exe_url = format!("{base}/Azurch-Setup-x64.exe");
        let sha_url = format!("{base}/Azurch-Setup-x64.exe.sha256");
        let script = format!(
            "$ErrorActionPreference = 'Stop'; \
             Invoke-WebRequest -Uri '{exe_url}' -OutFile '{}' -UseBasicParsing; \
             Invoke-WebRequest -Uri '{sha_url}' -OutFile '{}' -UseBasicParsing; \
             $expected = ((Get-Content '{}' -Raw).Trim() -split '\\s+')[0].ToLower(); \
             $actual = (Get-FileHash '{}' -Algorithm SHA256).Hash.ToLower(); \
             if ($expected -ne $actual) {{ throw \"SHA-256 mismatch: expected $expected, got $actual\" }}",
            exe_path.to_string_lossy().replace('\'', "''"),
            sha_path.to_string_lossy().replace('\'', "''"),
            sha_path.to_string_lossy().replace('\'', "''"),
            exe_path.to_string_lossy().replace('\'', "''"),
        );

        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .output()?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!("Update verification failed: {stderr}");
        }
        Ok(exe_path)
    }

    pub fn launch_silent_installer(installer_path: &std::path::Path) -> Result<()> {
        std::process::Command::new(installer_path)
            .arg("/SILENT")
            .spawn()?;
        Ok(())
    }

    pub fn set_window_dark_mode(dark: bool) {
        set_window_backdrop(dark, 1);
    }

    /// Sets Windows 11 dark titlebar + DWM backdrop (`0` = Solid/None, `1` = Mica, `2` = Acrylic).
    pub fn set_window_backdrop(dark: bool, mode: u32) {
        std::thread::Builder::new()
            .name("azurch-dwm".to_string())
            .spawn(move || {
                const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
                const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
                let backdrop: i32 = match mode {
                    1 => 2, // DWMSBT_MAINWINDOW (Mica)
                    2 => 3, // DWMSBT_TRANSIENTWINDOW (Acrylic)
                    _ => 1, // DWMSBT_NONE (Solid)
                };
                let title = to_wide("Azurch");
                unsafe {
                    if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr()))
                        && !hwnd.0.is_null()
                    {
                        let value: i32 = if dark { 1 } else { 0 };
                        let _ = DwmSetWindowAttribute(
                            hwnd,
                            DWMWA_USE_IMMERSIVE_DARK_MODE,
                            (&value as *const i32).cast(),
                            std::mem::size_of::<i32>() as u32,
                        );
                        let _ = DwmSetWindowAttribute(
                            hwnd,
                            DWMWA_SYSTEMBACKDROP_TYPE,
                            (&backdrop as *const i32).cast(),
                            std::mem::size_of::<i32>() as u32,
                        );
                    }
                }
            })
            .ok();
    }

    /// Reads the Windows system accent color as `0xRRGGBB` from `HKCU\Software\Microsoft\Windows\DWM`.
    pub fn get_system_accent_color() -> Option<u32> {
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ,
        };
        let subkey = to_wide("Software\\Microsoft\\Windows\\DWM");
        let val_name = to_wide("AccentColor");
        let mut hkey = Default::default();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                KEY_READ,
                &mut hkey,
            )
        };
        if status.0 != 0 {
            return None;
        }
        let mut data = 0u32;
        let mut data_len = std::mem::size_of::<u32>() as u32;
        let ok = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                None,
                Some((&mut data as *mut u32).cast()),
                Some(&mut data_len),
            )
            .0 == 0
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if !ok {
            return None;
        }
        // Registry AccentColor is 0xAABBGGRR -> convert to 0xRRGGBB.
        let r = data & 0xFF;
        let g = (data >> 8) & 0xFF;
        let b = (data >> 16) & 0xFF;
        Some((r << 16) | (g << 8) | b)
    }

    /// Terminates a locking process by PID (called only after explicit user confirmation).
    pub fn terminate_process(pid: u32) -> Result<()> {
        use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, false, pid)?;
            let res = TerminateProcess(handle, 1);
            let _ = CloseHandle(handle);
            res?;
        }
        Ok(())
    }

    pub fn minimize_azurch_window() {
        use windows::Win32::UI::WindowsAndMessaging::SW_MINIMIZE;
        let title = to_wide("Azurch");
        unsafe {
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr()))
                && !hwnd.0.is_null()
            {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
        }
    }

    pub fn toggle_maximize_azurch_window() {
        use windows::Win32::UI::WindowsAndMessaging::{IsZoomed, SW_MAXIMIZE};
        let title = to_wide("Azurch");
        unsafe {
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr()))
                && !hwnd.0.is_null()
            {
                if IsZoomed(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                }
            }
        }
    }

    pub fn hide_azurch_window() {
        use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
        let title = to_wide("Azurch");
        unsafe {
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr()))
                && !hwnd.0.is_null()
            {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    pub fn toggle_azurch_visibility() {
        use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_HIDE};
        let title = to_wide("Azurch");
        unsafe {
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr()))
                && !hwnd.0.is_null()
            {
                if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                } else {
                    summon_azurch_window();
                }
            }
        }
    }

    /// Returns `(free_bytes, total_bytes)` for a drive root (e.g. `C:\` or `D:\`).
    pub fn get_drive_space(root: &str) -> Option<(u64, u64)> {
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let wide = to_wide(root);
        let mut free_avail = 0u64;
        let mut total = 0u64;
        let mut free_total = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(wide.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total),
                Some(&mut free_total),
            )
        }
        .is_ok();
        ok.then_some((free_total, total))
    }

    pub fn summon_azurch_window() {
        let title = to_wide("Azurch");
        unsafe {
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr()))
                && !hwnd.0.is_null()
            {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }

    const COPYDATA_OPEN_FOLDER: usize = 0x415A_0001;

    pub fn ensure_single_instance() -> bool {
        ensure_single_instance_with_arg(None)
    }

    /// Ensures only one Azurch instance runs. If another instance is already running
    /// and `open_folder` is provided, forwards the folder path via `WM_COPYDATA` to
    /// the running instance's tray message window so it opens immediately in File Manager.
    pub fn ensure_single_instance_with_arg(open_folder: Option<&str>) -> bool {
        let name = to_wide("Local\\AzurchSingleInstance_v1");
        unsafe {
            match CreateMutexW(None, false, PCWSTR(name.as_ptr())) {
                Ok(handle) => {
                    if GetLastError() == ERROR_ALREADY_EXISTS {
                        let _ = CloseHandle(handle);
                        if let Some(folder) = open_folder {
                            send_folder_to_running_instance(folder);
                        }
                        summon_azurch_window();
                        return false;
                    }
                    // Keep handle alive for process lifetime
                    let _ = handle;
                    true
                }
                Err(_) => true,
            }
        }
    }

    fn send_folder_to_running_instance(folder: &str) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::System::DataExchange::COPYDATASTRUCT;
        use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_COPYDATA};
        let cls = to_wide("AzurchTrayMsgWindow");
        unsafe {
            if let Ok(hwnd) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null())
                && !hwnd.0.is_null()
            {
                let bytes = folder.as_bytes();
                let cds = COPYDATASTRUCT {
                    dwData: COPYDATA_OPEN_FOLDER,
                    cbData: bytes.len() as u32,
                    lpData: bytes.as_ptr().cast_mut().cast(),
                };
                let _ = SendMessageW(
                    hwnd,
                    WM_COPYDATA,
                    Some(WPARAM(0)),
                    Some(LPARAM(&cds as *const COPYDATASTRUCT as isize)),
                );
            }
        }
    }

    /// Registers `Alt + Space` global hotkey on a dedicated Win32 message thread.
    pub fn start_global_hotkey_listener() -> Receiver<HotkeyAction> {
        let (tx, rx) = unbounded();
        std::thread::Builder::new()
            .name("azurch-hotkey".to_string())
            .spawn(move || unsafe {
                let mods = HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_NOREPEAT.0);
                if RegisterHotKey(None, HOTKEY_ID_TOGGLE, mods, VK_SPACE).is_err() {
                    return;
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_ID_TOGGLE {
                        summon_azurch_window();
                        let _ = tx.send(HotkeyAction::ToggleWindow);
                    }
                }
                let _ = UnregisterHotKey(None, HOTKEY_ID_TOGGLE);
            })
            .ok();
        rx
    }

    /// Spawns a native Windows system tray icon with left-click summon and right-click menu.
    pub fn start_system_tray() -> Receiver<TrayAction> {
        use std::sync::OnceLock;
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::Shell::{
            Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
            DispatchMessageW, GetCursorPos, LoadIconW, RegisterClassW, TrackPopupMenu,
            TranslateMessage, HWND_MESSAGE, IDI_APPLICATION, MF_SEPARATOR, MF_STRING,
            TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
            WM_RBUTTONUP, WM_USER, WNDCLASSW,
        };

        const TRAY_MSG: u32 = WM_USER + 0x41;
        const IDM_SHOW_HIDE: u32 = 1001;
        const IDM_REBUILD: u32 = 1002;
        const IDM_QUIT: u32 = 1003;

        static TRAY_TX: OnceLock<crossbeam_channel::Sender<TrayAction>> = OnceLock::new();
        let (tx, rx) = unbounded();
        let _ = TRAY_TX.set(tx);

        unsafe extern "system" fn tray_wnd_proc(
            hwnd: HWND,
            msg: u32,
            wparam: windows::Win32::Foundation::WPARAM,
            lparam: windows::Win32::Foundation::LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            use windows::Win32::System::DataExchange::COPYDATASTRUCT;
            use windows::Win32::UI::WindowsAndMessaging::WM_COPYDATA;

            if msg == WM_COPYDATA && lparam.0 != 0 {
                unsafe {
                    let cds = &*(lparam.0 as *const COPYDATASTRUCT);
                    if cds.dwData == COPYDATA_OPEN_FOLDER
                        && !cds.lpData.is_null()
                        && cds.cbData > 0
                        && cds.cbData <= 32_768
                    {
                        let slice = std::slice::from_raw_parts(
                            cds.lpData.cast::<u8>(),
                            cds.cbData as usize,
                        );
                        if let Ok(path) = std::str::from_utf8(slice) {
                            summon_azurch_window();
                            if let Some(tx) = TRAY_TX.get() {
                                let _ = tx.send(TrayAction::OpenFolder(path.to_string()));
                            }
                        }
                        return windows::Win32::Foundation::LRESULT(1);
                    }
                }
            }

            if msg == TRAY_MSG {
                let ev = lparam.0 as u32;
                if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                    summon_azurch_window();
                } else if ev == WM_RBUTTONUP {
                    unsafe {
                        if let Ok(menu) = CreatePopupMenu() {
                            let show_txt = to_wide("Show / Hide Azurch");
                            let rebuild_txt = to_wide("Rebuild Index");
                            let quit_txt = to_wide("Quit Azurch");
                            let _ = AppendMenuW(
                                menu,
                                MF_STRING,
                                IDM_SHOW_HIDE as usize,
                                PCWSTR(show_txt.as_ptr()),
                            );
                            let _ = AppendMenuW(
                                menu,
                                MF_STRING,
                                IDM_REBUILD as usize,
                                PCWSTR(rebuild_txt.as_ptr()),
                            );
                            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                            let _ = AppendMenuW(
                                menu,
                                MF_STRING,
                                IDM_QUIT as usize,
                                PCWSTR(quit_txt.as_ptr()),
                            );
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            let _ = SetForegroundWindow(hwnd);
                            let cmd = TrackPopupMenu(
                                menu,
                                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                                pt.x,
                                pt.y,
                                None,
                                hwnd,
                                None,
                            );
                            let _ = DestroyMenu(menu);
                            match cmd.0 as u32 {
                                IDM_SHOW_HIDE => {
                                    toggle_azurch_visibility();
                                    if let Some(tx) = TRAY_TX.get() {
                                        let _ = tx.send(TrayAction::ShowHide);
                                    }
                                }
                                IDM_REBUILD => {
                                    if let Some(tx) = TRAY_TX.get() {
                                        let _ = tx.send(TrayAction::RebuildIndex);
                                    }
                                }
                                IDM_QUIT => {
                                    if let Some(tx) = TRAY_TX.get() {
                                        let _ = tx.send(TrayAction::Quit);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                return windows::Win32::Foundation::LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        std::thread::Builder::new()
            .name("azurch-tray".to_string())
            .spawn(move || unsafe {
                let class_name = to_wide("AzurchTrayMsgWindow");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(tray_wnd_proc),
                    lpszClassName: PCWSTR(class_name.as_ptr()),
                    ..Default::default()
                };
                RegisterClassW(&wc);

                let Ok(hwnd) = CreateWindowExW(
                    Default::default(),
                    PCWSTR(class_name.as_ptr()),
                    PCWSTR(class_name.as_ptr()),
                    Default::default(),
                    0,
                    0,
                    0,
                    0,
                    Some(HWND_MESSAGE),
                    None,
                    None,
                    None,
                ) else {
                    return;
                };

                let icon = {
                    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
                    use windows::Win32::UI::WindowsAndMessaging::{
                        LoadImageW, HICON, IMAGE_ICON, LR_DEFAULTSIZE,
                    };
                    let hmod = GetModuleHandleW(None).ok().map(Into::into);
                    let custom = LoadImageW(
                        hmod,
                        PCWSTR(1usize as *const u16), // resource ID 1 embedded by winresource
                        IMAGE_ICON,
                        0,
                        0,
                        LR_DEFAULTSIZE,
                    )
                    .ok()
                    .map(|h| HICON(h.0));
                    custom.unwrap_or_else(|| LoadIconW(None, IDI_APPLICATION).unwrap_or_default())
                };
                let mut nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                    uCallbackMessage: TRAY_MSG,
                    hIcon: icon,
                    ..Default::default()
                };

                let tip = to_wide("Azurch — Press Alt+Space to search");
                let max_tip = nid.szTip.len().saturating_sub(1);
                let copy_len = tip.len().min(max_tip);
                nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
                nid.szTip[copy_len] = 0;

                let _ = Shell_NotifyIconW(NIM_ADD, &nid);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, Some(hwnd), 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            })
            .ok();
        rx
    }

    pub fn is_startup_enabled() -> bool {
        use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ};
        let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let val_name = to_wide("Azurch");
        let mut hkey = Default::default();
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), Some(0), KEY_READ, &mut hkey) };
        if status.0 != 0 {
            return false;
        }
        let exists = unsafe {
            RegQueryValueExW(hkey, PCWSTR(val_name.as_ptr()), None, None, None, None).0 == 0
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        exists
    }

    pub fn set_startup_enabled(enable: bool) -> Result<()> {
        use windows::Win32::System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY_CURRENT_USER,
            KEY_WRITE, REG_SZ,
        };
        const ERROR_FILE_NOT_FOUND_CODE: u32 = 2;

        let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let val_name = to_wide("Azurch");
        let mut hkey = Default::default();
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), Some(0), KEY_WRITE, &mut hkey) };
        if status.0 != 0 {
            anyhow::bail!("Failed to open Run registry key (code {})", status.0);
        }
        let op_res = if enable {
            match std::env::current_exe() {
                Ok(exe) => {
                    let cmd = format!("\"{}\"", exe.display());
                    let wide_cmd = to_wide(&cmd);
                    let bytes = unsafe {
                        std::slice::from_raw_parts(wide_cmd.as_ptr() as *const u8, wide_cmd.len() * 2)
                    };
                    let err = unsafe {
                        RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), Some(0), REG_SZ, Some(bytes))
                    };
                    if err.0 != 0 {
                        Err(anyhow::anyhow!("RegSetValueExW failed (code {})", err.0))
                    } else {
                        Ok(())
                    }
                }
                Err(e) => Err(e.into()),
            }
        } else {
            let err = unsafe { RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr())) };
            if err.0 != 0 && err.0 != ERROR_FILE_NOT_FOUND_CODE {
                Err(anyhow::anyhow!("RegDeleteValueW failed (code {})", err.0))
            } else {
                Ok(())
            }
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        op_res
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

        Command::new(cmd).arg(path).spawn()?;
        Ok(())
    }

    pub fn open_containing_folder(path: &str) -> Result<()> {
        if let Some(parent) = Path::new(path).parent() {
            open_file(&parent.to_string_lossy())?;
        }
        Ok(())
    }

    pub fn open_in_terminal(path: &str) -> Result<()> {
        let p = Path::new(path);
        let dir = if p.is_dir() {
            p
        } else {
            p.parent().unwrap_or(p)
        };
        Command::new("x-terminal-emulator")
            .current_dir(dir)
            .spawn()
            .or_else(|_| Command::new("gnome-terminal").current_dir(dir).spawn())?;
        Ok(())
    }

    pub fn show_file_properties(path: &str) -> Result<()> {
        open_containing_folder(path)
    }

    pub fn open_with_dialog(path: &str) -> Result<()> {
        open_file(path)
    }

    pub fn copy_image_to_clipboard(_path: &str) -> Result<()> {
        Ok(())
    }

    pub fn move_to_recycle_bin(path: &str) -> Result<()> {
        if let Ok(status) = Command::new("gio").args(["trash", path]).status()
            && status.success()
        {
            return Ok(());
        }
        let status = Command::new("trash-put").arg(path).status()?;
        if !status.success() {
            anyhow::bail!("Failed to move {path} to trash (exit status: {status})");
        }
        Ok(())
    }

    pub fn find_locking_processes(_path: &str) -> Vec<LockingProcess> {
        Vec::new()
    }

    pub fn is_elevated() -> bool {
        false
    }

    pub fn relaunch_as_admin() -> Result<()> {
        Ok(())
    }

    pub fn check_latest_github_release(_repo: &str) -> Result<Option<(String, String)>> {
        Ok(None)
    }

    pub fn open_url(url: &str) -> Result<()> {
        open_file(url)
    }

    pub fn download_and_verify_update(_repo: &str, _tag: &str) -> Result<std::path::PathBuf> {
        anyhow::bail!("Auto-update installer is only supported on Windows")
    }

    pub fn launch_silent_installer(_installer_path: &std::path::Path) -> Result<()> {
        anyhow::bail!("Auto-update installer is only supported on Windows")
    }

    pub fn set_window_dark_mode(_dark: bool) {}

    pub fn set_window_backdrop(_dark: bool, _mode: u32) {}

    pub fn get_system_accent_color() -> Option<u32> {
        None
    }

    pub fn terminate_process(_pid: u32) -> Result<()> {
        Ok(())
    }

    pub fn minimize_azurch_window() {}

    pub fn toggle_maximize_azurch_window() {}

    pub fn hide_azurch_window() {}

    pub fn toggle_azurch_visibility() {}

    pub fn get_drive_space(_root: &str) -> Option<(u64, u64)> {
        None
    }

    pub fn summon_azurch_window() {}

    pub fn ensure_single_instance() -> bool {
        true
    }

    pub fn ensure_single_instance_with_arg(_open_folder: Option<&str>) -> bool {
        true
    }

    pub fn start_global_hotkey_listener() -> Receiver<HotkeyAction> {
        let (_tx, rx) = unbounded();
        rx
    }

    pub fn start_system_tray() -> Receiver<TrayAction> {
        let (_tx, rx) = unbounded();
        rx
    }

    pub fn is_startup_enabled() -> bool {
        false
    }

    pub fn set_startup_enabled(_enable: bool) -> Result<()> {
        Ok(())
    }
}

pub use imp::*;
