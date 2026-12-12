//! 应用身份（AppUserModelID）注册（A7-1）。
//!
//! ## 问题
//! 程序的所有弹窗原来借 PowerShell 弹（[System.Windows.MessageBox]::Show），
//! 所以任务栏和通知里显示的是 PowerShell 的图标与名字，而不是程序自己。
//!
//! ## 原理
//! Windows 靠 AppUserModelID（AUMID）区分应用身份。规则：
//!   1. 先用 SetCurrentProcessExplicitAppUserModelID 声明本进程的 AUMID
//!   2. 在 HKCU\Software\Classes\AppUserModelId\<AUMID> 下注册显示名与图标
//! 两者都有，系统才知道「这个进程属于哪个应用」。
//!
//! ## 为什么不用 PowerShell 弹窗
//! PowerShell 起的子进程继承 PowerShell 的身份，改不了。要用程序的身份，
//! 必须自己创建窗口（MessageBoxW 是进程内调用，继承当前进程身份）。

use std::ffi::c_void;

/// 窗口句柄。与 main.rs / debugger.rs 保持同一写法（*mut c_void），
/// 避免同一个 Win32 函数在不同模块里声明成不同类型，编译器会报重复声明冲突。
type Hwnd = *mut c_void;

#[link(name = "shell32")]
extern "system" {
    fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, ty: u32) -> i32;
}

/// 程序的 AUMID。格式约定：公司.产品.组件。
pub const AUMID: &str = "DshLocalShell.Portable.Shell";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 声明本进程的应用身份。必须在创建任何窗口之前调用。
///
/// 失败不致命（只是弹窗还显示旧身份），所以只记日志不中断。
pub fn register() {
    unsafe {
        let id = wide(AUMID);
        let hr = SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
        if hr < 0 {
            crate::debugger::log_line(&format!(
                "[aumid] SetCurrentProcessExplicitAppUserModelID 失败 hr=0x{:08X}", hr
            ));
            return;
        }
        crate::debugger::log_line(&format!("[aumid] 已声明进程身份 {}", AUMID));
    }
    register_registry_entries();
}

/// 写 HKCU 下的显示名与图标。只写当前用户，不需要管理员权限。
/// 失败只记日志：图标不显示不影响功能。
fn register_registry_entries() {
    use std::process::Command;
    let _ = &Command::new("reg");

    let key = format!(r"HKCU\Software\Classes\AppUserModelId\{}", AUMID);

    reg_add(&key, "DisplayName", "DSH 便携版");

    if let Ok(exe) = std::env::current_exe() {
        let icon = format!("{},0", exe.display());
        reg_add(&key, "IconUri", &icon);
    }
}

fn reg_add(key: &str, name: &str, value: &str) {
    use std::process::Command;
    let mut cmd = Command::new("reg");
    cmd.args(["add", key, "/v", name, "/t", "REG_SZ", "/d", value, "/f"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let _ = cmd.output();
}

/// 原生信息框（进程内调用，继承程序的身份）。
///
/// 与 PowerShell 版相比：无子进程、无启动延迟、图标是程序自己的。
/// 带自动消失的提示框：到点自动关闭，用户也可手动点「确定」提前关。
///
/// 做法：起一个后台线程 Sleep 到点后，用 FindWindowW 找到这个标题的弹窗
/// 并投递 WM_CLOSE。MessageBoxW 的窗口类名是 "#32770"。
///
/// 为什么不直接用 MessageBoxTimeoutW：那是未文档化导出，跨 Windows 版本
/// 稳定性没保证。这个做法只用公开 API。
pub fn message_box_timeout(title: &str, message: &str, seconds: u32) {
    const MB_OK: u32 = 0x0000_0000;
    const MB_ICONWARNING: u32 = 0x0000_0030;
    const MB_TOPMOST: u32 = 0x0004_0000;

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(cls: *const u16, title: *const u16) -> Hwnd;
        fn PostMessageW(h: Hwnd, msg: u32, w: usize, l: isize) -> i32;
        fn GetCurrentProcessId() -> u32;
        fn GetWindowThreadProcessId(h: Hwnd, pid: *mut u32) -> u32;
    }

    let t = title.to_string();
    let my_pid = unsafe { GetCurrentProcessId() };
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(seconds as u64));
        let cls = wide("#32770");
        let cap = wide(&t);
        unsafe {
            let h = FindWindowW(cls.as_ptr(), cap.as_ptr());
            // 【防误关】核对窗口属于本进程，避免关掉别的程序恰好同名的对话框。
            // 用户已手动关掉时 h==0，直接放弃。
            if !h.is_null() {
                let mut pid: u32 = 0;
                GetWindowThreadProcessId(h, &mut pid);
                if pid == my_pid {
                    PostMessageW(h, 0x0010, 0, 0); // WM_CLOSE
                }
            }
        }
    });

    unsafe {
        let t = wide(message);
        let c = wide(title);
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(),
            MB_OK | MB_ICONWARNING | MB_TOPMOST);
    }
}

pub fn message_box(title: &str, message: &str) {
    const MB_OK: u32 = 0x0000_0000;
    const MB_ICONINFORMATION: u32 = 0x0000_0040;
    const MB_TOPMOST: u32 = 0x0004_0000;
    unsafe {
        let t = wide(message);
        let c = wide(title);
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(),
            MB_OK | MB_ICONINFORMATION | MB_TOPMOST);
    }
}

/// 原生「是/否」确认框，返回 true = 点了「是」。
pub fn ask_yes_no(title: &str, message: &str) -> bool {
    const MB_YESNO: u32 = 0x0000_0004;
    const MB_ICONQUESTION: u32 = 0x0000_0020;
    const MB_TOPMOST: u32 = 0x0004_0000;
    const IDYES: i32 = 6;
    unsafe {
        let t = wide(message);
        let c = wide(title);
        let r = MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_TOPMOST);
        r == IDYES
    }
}