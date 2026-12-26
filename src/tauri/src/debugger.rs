//! 调试后台 · 程序自己的仪表盘（Win32 原生窗口）
//!
//! 定位：不是第二个 DSH 客户端。不开会话、不碰内核、不抢会话控制权，
//! 只做程序侧运维（环境变量 / 工作区 / 日志 / 内核状态 / 手动操作）。
//!
//! 为什么用 Win32 而不是 Tauri 窗口：Tauri 子窗口要起 WebView2（实测 +308MB 进程组），
//! Win32 原生窗口只占 Private 2-3MB，符合"忘杀了也几乎不吃内存"。
//!
//! 生命周期：由程序 spawn 并放进 Job Object（程序亡则子亡）；单实例命名 Mutex；
//! 点 × 隐藏而非退出；托盘「关闭调试后台」直接杀进程。

#![allow(non_snake_case)]

use std::ffi::c_void;
#[cfg(windows)]
use std::os::windows::process::CommandExt;

type Hwnd = *mut c_void;
type Hinstance = *mut c_void;
type Bool = i32;
type Hmenu = *mut c_void;

const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CHILD: u32 = 0x4000_0000;
const SS_LEFT: u32 = 0x0000_0000;
const BS_PUSHBUTTON: u32 = 0x0000_0001;
const SW_SHOW: i32 = 5;
const SW_SHOWNORMAL: i32 = 1;
const SW_RESTORE: i32 = 9;
const SW_HIDE: i32 = 0;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_COMMAND: u32 = 0x0111;
const WM_CREATE: u32 = 0x0001;
const WM_NOTIFY: u32 = 0x004E;
const WM_SIZE: u32 = 0x0005;
const WM_TIMER: u32 = 0x0113;
const TIMER_LOG_REFRESH: usize = 1;
const LOG_REFRESH_MS: u32 = 2000;
const SWP_NOZORDER_NOACTIVATE: u32 = 0x0014;
const WM_SETFONT: u32 = 0x0030;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const DEFAULT_GUI_FONT: i32 = 17;
const BN_CLICKED: u16 = 0;
const IDC_REFRESH: i32 = 1001;
const CHILD_STATE: i32 = 2001;
// 【A6-6】操作页控件
// 【D3】6001 原为「重连内核」，已并入「打开/切回界面」，该 ID 作废不复用。
const IDC_ACT_RESTART: i32 = 6002;
const IDC_ACT_OUTPUT: i32 = 6003;
// 【A6-6b】操作页扩容：4 个新操作
const IDC_ACT_UPDATE: i32 = 6004;      // 检查内核更新
const IDC_ACT_DSHCMD: i32 = 6005;      // 管理 dsh 命令
const IDC_ACT_OPENUI: i32 = 6006;      // 打开/切回界面
const IDC_ACT_ENV: i32 = 6007;         // 环境变量编辑
// 【A13】清理运行时垃圾
const IDC_ACT_CLEAN: i32 = 6008;
// 【A12】清理空会话（手动挡，不自动跑）
const IDC_ACT_PRUNE: i32 = 6009;
// 【A14-2】立即体检（单次探活，一级操作）
const IDC_ACT_HEALTH: i32 = 6010;
const IDC_ACT_CLOSE_SELF: i32 = 6011;   // 关闭调试后台（本进程）
// 【P1】检查程序自身更新（与 6004 的"检查内核更新"不同）
const IDC_ACT_SELF_UPDATE: i32 = 6012;
const IDC_ACT_MIGRATE: i32 = 6013;   // 【C3】一键便携化（迁移会话/工作区到 data/）
const IDC_ACT_REPAIR: i32 = 6014;    // 【C4】会话日志修复（扫描+修复 seq 撞车）
const IDC_ACT_KERNEL_CLEAN: i32 = 6015; // 【A15】内核清理（列出内核版本，勾选后删除）
const CHILD_LOG: i32 = 2002;
const ERROR_ALREADY_EXISTS: u32 = 183;
// EDIT 多行只读 + 垂直滚动（阶段 1 的日志区）
const ES_MULTILINE: u32 = 0x0004;
const ES_READONLY: u32 = 0x0800;
const ES_AUTOVSCROLL: u32 = 0x0040;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
// 自定义消息：算完状态后让 UI 线程去刷（避免在 WM_CREATE 里同步跑 PowerShell）
// 自定义消息编号。**必须彼此不冲突**：
// 曾经的 bug —— WM_APP_WS_START+1 = 0x8004 与 WM_APP_TAB_INIT = 0x8004 撞值，
// Rust match 先匹配到 TAB_INIT 分支，于是"扫描完成"被当成"初始化切页"处理：
//   按「重新扫描」→ 跳回状态页，且工作区列表永远填不上。
// 现在每个消息都有独立编号，且"完成"类消息不再用 +1 派生。
const WM_APP_READY: u32 = 0x8000 + 1;
const WM_APP_READY_DONE: u32 = 0x8000 + 2;
const WM_APP_WS_START: u32 = 0x8000 + 3;
const WM_APP_WS_RESULT: u32 = 0x8000 + 4;
const WM_APP_TAB_INIT: u32 = 0x8000 + 5;
const WM_APP_TAB_SYNC: u32 = 0x8000 + 6;
// 【编号纪律】每条消息独立取值，绝不用 +1 派生。
// 血泪教训：WM_APP_WS_DONE+1 曾与 WM_APP_TAB_INIT 撞成 0x8004，扫描结果被吞。
const WM_APP_WS_SELCHANGED: u32 = 0x8000 + 7;
const WM_APP_ACT_DONE: u32 = 0x8000 + 8;
// 检查完有新版本 → 回 UI 线程弹安装确认（后台线程不能直接弹模态框）
const WM_APP_UPDATE_ASK: u32 = 0x8000 + 9;
// 【C4-ocr 修复】扫描完会话日志 → 回 UI 线程弹关键词确认（后台线程不能弹模态框）
const WM_APP_REPAIR_ASK: u32 = 0x8000 + 11;

// ===== 阶段 2：工作区检查列表（Win32 LISTVIEW）=====
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_BORDER: u32 = 0x0080_0000;
const LVS_REPORT: u32 = 0x0001;
const LVS_SINGLESEL: u32 = 0x0004;
const LVS_SHOWSELALWAYS: u32 = 0x0008;
const LVS_EX_FULLROWSELECT: u32 = 0x0000_0020;
const LVS_EX_GRIDLINES: u32 = 0x0000_0001;
const LVM_INSERTCOLUMNW: u32 = 0x1000 + 97;
const LVM_INSERTITEMW: u32 = 0x1000 + 77;
const LVM_SETITEMTEXTW: u32 = 0x1000 + 116;
const LVM_SETEXTENDEDLISTVIEWSTYLE: u32 = 0x1000 + 54;
const LVM_DELETEALLITEMS: u32 = 0x1000 + 9;
const LVM_GETSELECTEDCOUNT: u32 = 0x1000 + 50;
const LVM_GETITEMSTATE: u32 = 0x1000 + 44;
const LVM_GETNEXTITEM: u32 = 0x1000 + 12;
const LVM_SETITEMSTATE: u32 = 0x1000 + 43;
const LVNI_SELECTED: u32 = 0x0002;
const LVIS_SELECTED: u32 = 0x0002;
const LVIF_TEXT: u32 = 0x0001;
const LVCF_WIDTH: u32 = 0x0002;
const LVCF_TEXT: u32 = 0x0004;
const LVCF_SUBITEM: u32 = 0x0008;
const COMMCTRL_CLASS: &str = "SysListView32";
const IDC_WS_LIST: i32 = 3001;
const IDC_WS_REBUILD_ORIG: i32 = 3002;
const IDC_WS_REBUILD_PORT: i32 = 3003;
const IDC_WS_RESCAN: i32 = 3004;
const CHILD_WS_INFO: i32 = 3005;
const IDC_WS_SELECT_ALL: i32 = 3006;
// 【多目录扫描】扫描来源选择
const IDC_WS_SCAN_DEFAULT: i32 = 3007;   // 预设1：~/.dsh
const IDC_WS_SCAN_PROJECT: i32 = 3008;   // 预设2：项目 data/
const IDC_WS_SCAN_EDIT: i32 = 3009;      // 自定义路径输入框
const IDC_WS_SCAN_CUSTOM: i32 = 3010;    // 自定义扫描按钮
const IDC_WS_SCAN_NOTE: i32 = 3011;      // 扫描来源/只读提示文字
const IDC_WS_SCAN_BROWSE: i32 = 3012;    // 浏览…（选目录）

/// LISTVIEW 列宽与标题
/// 【扩展】会话数 + 可迁移 —— 用户要的是"会话和工作区"一起看，不只是工作区路径
const WS_COLUMNS: [(&str, i32); 5] = [
    ("工作区", 150),
    ("路径", 290),
    ("会话", 60),
    ("路径状态", 90),
    ("可迁移", 90),
];

// LVCOLUMN / LVITEM 结构体（x64 下按 Windows SDK 布局）
#[repr(C)]
struct LvColumnW {
    mask: u32,
    fmt: i32,
    cx: i32,
    psz_text: *const u16,
    cch_text: i32,
    i_sub_item: i32,
    i_image: i32,
    i_order: i32,
    cx_min: i32,
    cx_default: i32,
    cx_ideal: i32,
}

#[repr(C)]
struct LvItemW {
    mask: u32,
    i_item: i32,
    i_sub_item: i32,
    state: u32,
    state_mask: u32,
    psz_text: *const u16,
    cch_text: i32,
    i_image: i32,
    l_param: isize,
    i_indent: i32,
    i_group_id: i32,
    c_columns: u32,
    pu_columns: *mut u32,
    p_columns: *mut c_void,
    pi_col_fmt: *mut i32,
}

// comctl32：LISTVIEW 控件本身与扩展样式
#[link(name = "comctl32")]
extern "system" {
    fn InitCommonControlsEx(icce: *const InitCommonControlsEx) -> Bool;
}

#[repr(C)]
struct InitCommonControlsEx {
    dw_size: u32,
    dw_icc: u32,
}

const ICC_LISTVIEW_CLASSES: u32 = 0x0000_0001;
const ICC_TAB_CLASSES: u32 = 0x0000_0008;
const TCM_INSERTITEMW: u32 = 0x1300 + 62;
const TCIF_TEXT: u32 = 0x0001;

/// TCITEMW（x64 布局，40 字节）：
/// mask(4) dwState(4) dwStateMask(4) pad(4) pszText(8) cchText(4) iImage(4) lParam(8)
#[repr(C)]
struct TcItemW {
    mask: u32,
    dw_state: u32,
    dw_state_mask: u32,
    _pad: u32,
    psz_text: *const u16,
    cch_text: i32,
    i_image: i32,
    l_param: isize,
}
const WC_TABCONTROL: &str = "SysTabControl32";
const CHILD_TAB: i32 = 4001;
const TCM_GETCURSEL: u32 = 0x1300 + 11;
const TCM_SETCURSEL: u32 = 0x1300 + 12;
const TAB_TITLES: [&str; 4] = ["状态", "日志", "工作区", "操作"];
const IDC_STATUS_EDIT: i32 = 4101;
const IDC_LOG_EDIT: i32 = 4201;

const TAB_STATUS: i32 = 0;
const TAB_LOGS: i32 = 1;
const TAB_WORKSPACE: i32 = 2;
const TAB_ACTIONS: i32 = 3;

/// 【测试钩子】启动时直接打开的页签。
/// 用法：dsh-local-shell.exe --debugger --tab=workspace
/// 为什么需要：跨进程 SendMessage 驱动页签实测无效（见 HANDOFF 第十二节第 7 条），
/// 要做自动化验收只能让程序自己启动时就定好页。
static INITIAL_TAB: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(TAB_STATUS);

/// 解析 --tab=<name> 参数
fn parse_tab_arg() -> Option<i32> {
    for a in std::env::args() {
        if let Some(v) = a.strip_prefix("--tab=") {
            return match v.trim().to_ascii_lowercase().as_str() {
                "status" | "0" => Some(TAB_STATUS),
                "logs" | "log" | "1" => Some(TAB_LOGS),
                "workspace" | "ws" | "2" => Some(TAB_WORKSPACE),
                "actions" | "act" | "3" => Some(TAB_ACTIONS),
                _ => None,
            };
        }
    }
    None
}

/// NMHDR（x64：8 + 8 + 4 + pad4 = 24 字节）。
/// 用结构体而不是裸指针运算：手写偏移极易算错，算错就是读野指针直接崩。
#[repr(C)]
struct NmHdr {
    hwnd_from: Hwnd,
    id_from: usize,
    code: u32,
    _pad: u32,
}
// TCN_SELCHANGE 的正确值（Win32 commctrl.h）：
//   TCN_FIRST = -550；TCN_SELCHANGE = TCN_FIRST - 101 = -651 = 0xFFFFFD75
// 曾误写成 0xFFFFFF9B（= -101），导致标签页点击永远匹配不上 → 切页失效。
const TCN_SELCHANGE: u32 = 0xFFFF_FD75;

/// 窗口是否已完成初始化。
/// 用 AtomicBool 而不是普通 static mut：wnd_proc 可能在多处被重入调用。
///
/// 为什么需要它：WM_CREATE 期间插入标签页会立即触发 WM_NOTIFY，
/// 此时其它页的控件还没建好，apply_tab_visibility 里的 GetDlgItem 会拿到空句柄，
/// 后续对空句柄的操作可能导致整个窗口创建失败（实测踩过：进程启动即退出）。
static UI_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(cls: *const WndClassW) -> u16;
    fn CreateWindowExW(
        ex: u32, class: *const u16, name: *const u16, style: u32,
        x: i32, y: i32, w: i32, h: i32,
        parent: Hwnd, menu: Hmenu, inst: Hinstance, param: *mut c_void,
    ) -> Hwnd;
    fn DefWindowProcW(h: Hwnd, msg: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(msg: *mut Msg, h: Hwnd, min: u32, max: u32) -> Bool;
    fn TranslateMessage(msg: *const Msg) -> Bool;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn ShowWindow(h: Hwnd, cmd: i32) -> Bool;
    fn UpdateWindow(h: Hwnd) -> Bool;
    fn SetWindowTextW(h: Hwnd, s: *const u16) -> Bool;
    fn EnumChildWindows(h: Hwnd, cb: Option<extern "system" fn(Hwnd, isize) -> Bool>, p: isize) -> Bool;
    fn GetDlgCtrlID(h: Hwnd) -> i32;
    fn SetTimer(h: Hwnd, id: usize, elapse: u32, cb: Option<extern "system" fn(Hwnd, u32, usize, u32)>) -> usize;
    fn IsWindowVisible(h: Hwnd) -> Bool;
    fn EnableWindow(h: Hwnd, enable: Bool) -> Bool;
    fn FindWindowW(class: *const u16, name: *const u16) -> Hwnd;
    fn GetSystemMetrics(idx: i32) -> i32;
    fn GetDlgItem(h: Hwnd, id: i32) -> Hwnd;
    fn SendMessageW(h: Hwnd, msg: u32, w: usize, l: isize) -> isize;
    fn GetForegroundWindow() -> Hwnd;
    fn GetCurrentThreadId() -> u32;
    fn AttachThreadInput(a: u32, b: u32, attach: Bool) -> Bool;
    fn BringWindowToTop(h: Hwnd) -> Bool;
    fn SetForegroundWindow(h: Hwnd) -> Bool;
    fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> Bool;
    fn IsIconic(h: Hwnd) -> Bool;
    fn GetWindowThreadProcessId(h: Hwnd, pid: *mut u32) -> u32;
    fn PostMessageW(h: Hwnd, msg: u32, w: usize, l: isize) -> Bool;
}

#[link(name = "gdi32")]
extern "system" {
    fn GetStockObject(idx: i32) -> *mut c_void;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Hinstance;
    fn CreateMutexW(attr: *mut c_void, owner: Bool, name: *const u16) -> *mut c_void;
    fn GetLastError() -> u32;
    fn GetCurrentProcessId() -> u32;
}

#[repr(C)]
struct WndClassW {
    style: u32,
    lpfnWndProc: Option<extern "system" fn(Hwnd, u32, usize, isize) -> isize>,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: Hinstance,
    hIcon: *mut c_void,
    hCursor: *mut c_void,
    hbrBackground: *mut c_void,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
}

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    wParam: usize,
    lParam: isize,
    time: u32,
    pt_x: i32,
    pt_y: i32,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 后台采集结果的中转槽：(窗口句柄, 状态文本, 日志文本)。
/// 作用：把 PowerShell 采集挪出 UI 线程，同时保证 SetWindowTextW 仍在 UI 线程调用。
static RESULT: std::sync::Mutex<Option<(usize, String, String)>> = std::sync::Mutex::new(None);

/// 是/否确认框（MsgBox）。返回 true = 用户点了「是」。
///
/// 为什么用 MessageBoxW 而不是 PowerShell：调试后台是零依赖 Win32 进程，
/// 拉 PowerShell 要几百毫秒还会弹控制台，得不偿失。
fn ask_yes_no(title: &str, text: &str) -> bool {
    const MB_YESNO: u32 = 0x0000_0004;
    const MB_ICONQUESTION: u32 = 0x0000_0020;
    const IDYES: i32 = 6;

    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(h: Hwnd, text: *const u16, caption: *const u16, ty: u32) -> i32;
    }

    let t = wide(text);
    let c = wide(title);
    let r = unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_YESNO | MB_ICONQUESTION) };
    r == IDYES
}

/// 纯提示框（只有一个「确定」）。用于「目录不匹配」这类告知。
fn show_info_box(title: &str, text: &str) {
    const MB_OK: u32 = 0x0000_0000;
    const MB_ICONINFORMATION: u32 = 0x0000_0040;

    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(h: Hwnd, text: *const u16, caption: *const u16, ty: u32) -> i32;
    }

    let t = wide(text);
    let c = wide(title);
    unsafe {
        MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONINFORMATION);
    }
}

/// 工作区扫描结果的中转槽：(窗口句柄, 检查结果)。
/// 与 RESULT 同模式：后台线程算、UI 线程取，避免跨线程直接碰控件。
static WS_RESULT: std::sync::Mutex<Option<(usize, crate::workspace::WorkspaceCheckResult)>> =
    std::sync::Mutex::new(None);

/// 【只读锁】列表数据来自只读目录时置位。所有写操作按钮必须检查它。
static WS_READ_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 【最近一次扫描】记住扫的是哪个目录，界面默认显示它
static WS_LAST_SCAN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// 预设1：官方桌面端默认数据根 ~/.dsh
fn scan_home_default() -> String {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    std::path::Path::new(&home).join(".dsh").to_string_lossy().to_string()
}

/// 预设2：项目自己的 data/
fn scan_home_project() -> String {
    project_root().join("data").to_string_lossy().to_string()
}

/// 判断某目录看起来是不是一个 DSH 数据根。
///
/// 用户可能在输入框里填 D:/ 或 C:/Windows，不加判断就会遍历整个盘。
/// 判据：有 storages/workspace.json 或 sessions/ 目录才算数据根。
fn looks_like_dsh_home(p: &std::path::Path) -> bool {
    if !p.is_dir() {
        return false;
    }
    p.join("storages/workspace.json").is_file() || p.join("sessions").is_dir()
}

/// 同步执行工作区扫描（供后台线程调用）。
///
/// 数据根来源：优先读 sidecar 写的 runtime/shell-state.json 里的 dshHome，
/// 读不到就退回「项目目录/data」——便携布局的默认值。
/// 解析项目自己的数据根（默认扫描目标）。
/// 优先读 sidecar 写的 runtime/shell-state.json 里的 dshHome，读不到退回 <项目>/data。
fn project_data_home() -> std::path::PathBuf {
    let root = project_root();
    let mut home = root.join("data");
    if let Ok(s) = std::fs::read_to_string(root.join("runtime/shell-state.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
            if let Some(h) = v["dshHome"].as_str() {
                if !h.trim().is_empty() {
                    home = std::path::PathBuf::from(h);
                }
            }
        }
    }
    home
}

/// 扫描项目自己的数据目录（原有行为，托盘命令与启动检查都用它）。
fn scan_workspaces_blocking() -> crate::workspace::WorkspaceCheckResult {
    let home = project_data_home();
    crate::workspace::check_workspaces(&home.to_string_lossy())
}

/// 【多目录扫描】扫描指定目录，并显式控制写权限。
///
/// writable 由调用方决定：
///   - 项目自己的 data/ → true（可重建）
///   - ~/.dsh、用户自选目录 → false（只读，绝不写别人的数据）
fn scan_workspaces_at(target: &std::path::Path, writable: Option<bool>) -> crate::workspace::WorkspaceCheckResult {
    crate::workspace::check_workspaces_ex(&target.to_string_lossy(), writable)
}

/// 读取 EDIT 控件文本
unsafe fn get_window_text(h: Hwnd) -> String {
    #[link(name = "user32")]
    extern "system" {
        fn GetWindowTextLengthW(h: Hwnd) -> i32;
        fn GetWindowTextW(h: Hwnd, s: *mut u16, n: i32) -> i32;
    }
    let len = GetWindowTextLengthW(h);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let got = GetWindowTextW(h, buf.as_mut_ptr(), len + 1);
    if got <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..got as usize])
}

/// 弹出系统「选择文件夹」对话框，返回选中路径（取消返回 None）。
///
/// 用 SHBrowseForFolderW —— 它自带的树形选择器就是用户熟悉的那个，
/// 比让用户手打路径友好得多。选中后用 GetPathFromIDListW 取路径。
unsafe fn browse_for_folder(owner: Hwnd) -> Option<String> {
    #[repr(C)]
    struct BrowseInfoW {
        hwnd_owner: Hwnd,
        pidl_root: *mut std::ffi::c_void,
        psz_display_name: *mut u16,
        psz_title: *const u16,
        ul_flags: u32,
        lpfn: *mut std::ffi::c_void,
        l_param: isize,
        i_image: i32,
    }
    const BIF_RETURNONLYFSDIRS: u32 = 0x0001;
    const BIF_NEWDIALOGSTYLE: u32 = 0x0040;

    #[link(name = "shell32")]
    extern "system" {
        fn SHBrowseForFolderW(bi: *mut BrowseInfoW) -> *mut std::ffi::c_void;
        fn SHGetPathFromIDListW(pidl: *const std::ffi::c_void, path: *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(p: *mut std::ffi::c_void);
    }

    let title = wide("选择数据目录（含 storages/workspace.json 或 sessions/）");
    let mut bi = BrowseInfoW {
        hwnd_owner: owner,
        pidl_root: std::ptr::null_mut(),
        psz_display_name: std::ptr::null_mut(),
        psz_title: title.as_ptr(),
        ul_flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        lpfn: std::ptr::null_mut(),
        l_param: 0,
        i_image: 0,
    };

    let pidl = SHBrowseForFolderW(&mut bi);
    if pidl.is_null() {
        return None; // 用户取消
    }
    let mut buf = [0u16; 260];
    let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr());
    CoTaskMemFree(pidl);
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// 启动一次指定目录的扫描（后台线程 + 结果回 UI 线程）
unsafe fn start_scan_at(h: Hwnd, target: String, writable: Option<bool>) {
    let hwnd_val = h as usize;
    std::thread::spawn(move || {
        let res = crate::workspace::check_workspaces_ex(&target, writable);
        if let Ok(mut slot) = WS_RESULT.lock() {
            *slot = Some((hwnd_val, res));
        }
        PostMessageW(hwnd_val as Hwnd, WM_APP_WS_RESULT, 0, 0);
    });
}

const WND_CLASS: &str = "DshShellDebuggerWnd";
const WND_TITLE: &str = "DSH 调试后台";
const MUTEX_NAME: &str = "Global\\DshShellDebuggerSingleInstance";

fn force_foreground(h: Hwnd) {
    unsafe {
        if h.is_null() { return; }
        if IsIconic(h) != 0 { ShowWindow(h, SW_RESTORE); }
        let fg = GetForegroundWindow();
        let mut pid: u32 = 0;
        let fg_thread = if !fg.is_null() { GetWindowThreadProcessId(fg, &mut pid) } else { 0 };
        let our = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != our && AttachThreadInput(our, fg_thread, 1) != 0;
        SetForegroundWindow(h);
        BringWindowToTop(h);
        const HWND_TOPMOST: i32 = -1;
        const HWND_NOTOPMOST: i32 = -2;
        const SWP_NOMOVE: u32 = 0x0002;
        const SWP_NOSIZE: u32 = 0x0001;
        const SWP_SHOWWINDOW: u32 = 0x0040;
        SetWindowPos(h, HWND_TOPMOST as Hwnd, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        SetWindowPos(h, HWND_NOTOPMOST as Hwnd, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        if attached { AttachThreadInput(our, fg_thread, 0); }
    }
}

/// 定位项目/安装根目录（运行期计算，不可用 env!("CARGO_MANIFEST_DIR")）。
///
/// 为什么必须运行期：CARGO_MANIFEST_DIR 是编译时宏，值固定为编译那台机器上的路径。
/// 打包分发后它会指向不存在的目录，导致状态文件读不到、日志写错位置。
///
/// 判定标记：同时存在 docs/ 与 src/ 的目录才认作项目根。
/// 只用 src/ 一个标记会误判——<项目>/src/tauri 自己也有 src/ 子目录（实测踩过）。
/// 兜底：向上找不到就用 exe 所在目录（便携版把 data/ runtime/ 放在 exe 同级）。
pub fn project_root() -> std::path::PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        for _ in 0..6 {
            if cur.join("docs").is_dir() && cur.join("src").is_dir() {
                return cur;
            }
            match cur.parent() {
                Some(p) if p != cur => cur = p.to_path_buf(),
                _ => break,
            }
        }
        if let Some(p) = exe.parent() {
            return p.to_path_buf();
        }
    }
    std::path::PathBuf::from(".")
}

/// 把状态渲染成纯文本。零内核耦合：只读 runtime/ 下程序自己的文件，读不到就如实说。
fn render_status() -> String {
    let mut out = String::new();
    let root = project_root();

    out.push_str(&format!("程序目录: {}\r\n\r\n", root.display()));

    let state = root.join("runtime/shell-state.json");
    match std::fs::read_to_string(&state)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
    {
        Some(v) => {
            out.push_str("[运行状态]\r\n");
            let addr = v["url"].as_str()
                .and_then(|u| u.split("//").nth(1))
                .and_then(|x| x.split('/').next())
                .unwrap_or("?");
            out.push_str(&format!("  内核地址: {}\r\n", addr));
            let kver = v["kernelDir"].as_str()
                .and_then(|p| p.rsplit(['\\', '/']).next())
                .unwrap_or("?");
            out.push_str(&format!("  内核版本: {}\r\n", kver));
            out.push_str(&format!("  数据根:   {}\r\n", v["dshHome"].as_str().unwrap_or("?")));
            // 【补】就绪耗时：sidecar 实测值；复用已有内核时如实标注
            let ready_txt = match v["readyMs"].as_i64() {
                Some(ms) => format!("{:.1} 秒", ms as f64 / 1000.0),
                None => "未知（本次为复用已就绪的内核，或旧版状态文件未记录）".to_string(),
            };
            let reused = v["reused"].as_bool().unwrap_or(false);
            out.push_str(&format!("  就绪耗时: {}{}\r\n", ready_txt, if reused { "（复用）" } else { "" }));
        }
        None => out.push_str("[运行状态] 状态文件不存在或格式不识别（已跳过，不影响其他功能）\r\n"),
    }

    if let Some(v) = std::fs::read_to_string(root.join("runtime/window-handle.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
    {
        out.push_str(&format!("\r\n[DSH 窗口] 句柄 = {}\r\n",
            v["hwnd"].as_i64().map(|n| n.to_string()).unwrap_or_else(|| "?".into())));
    }

    out.push_str("\r\n[环境变量]\r\n");
    // 只列本项目自己的变量
    for k in ["DSH_LOCAL_SHELL_DATA_ROOT", "DSH_LOCAL_SHELL_KERNEL", "DSH_SHELL_BROWSER"] {
        let v = std::env::var(k).unwrap_or_else(|_| "(未设置)".into());
        let shown = if v.chars().count() > 54 {
            format!("...{}", v.chars().skip(v.chars().count() - 51).collect::<String>())
        } else { v };
        out.push_str(&format!("  {} = {}\r\n", k, shown));
    }

    // === 内核进程状态（只读，通过 Win32 查进程，不碰内核数据）===
    out.push_str("\r\n[内核进程]\r\n");
    match find_kernel_pids() {
        Some(pids) if !pids.is_empty() => {
            for pid in pids {
                out.push_str(&format!("  pid = {}（node bin.js --profile web）\r\n", pid));
            }
        }
        _ => out.push_str("  未发现运行中的内核进程\r\n"),
    }

    // === 程序进程状态 ===
    out.push_str("\r\n[主程序进程]\r\n");
    match find_shell_pid() {
        Some(pid) => {
            out.push_str(&format!("  pid = {}\r\n", pid));
            if let Some((ws, thr)) = process_stats(pid) {
                out.push_str(&format!("  内存 = {:.1} MB   线程 = {}\r\n", ws, thr));
            }
        }
        None => out.push_str("  未发现运行中的主程序\r\n"),
    }

    out.push_str(&format!("\r\n[调试后台] PID = {}\r\n", unsafe { GetCurrentProcessId() }));
    // 【已删除】原句是「（完整日志见下方日志区，可滚动、可选中复制）」——
    // 但状态页下方并没有日志区，那是指另外一页。这种指错路的提示比不说更糟。
    out
}

/// 【补阶段1】日志全文渲染：给可滚动 EDIT 用，不再截成末 8 行。
/// 只读 runtime/ 下程序自己写的日志，不读内核数据（零耦合）。
fn render_log_text() -> String {
    let root = project_root();
    let mut out = String::new();
    // 只列本程序自己真实会写的日志。
    // sidecar 的日志走 stderr 管道，已被程序读走并入 debugger.log，不单独落文件；
    // 内核日志属于内核自己的数据（data/logs/），程序不读（零耦合原则）。
    // 早先这里列了 sidecar.log / kernel.log，永远显示"文件不存在"，纯噪音。
    // 【A14-1】health.log 也在这里列：它是 A14 健康监视的记录，
    // 时间戳同样是 "[<unix秒>]"，与本函数下面按启动时刻过滤的逻辑天然兼容。
    for name in ["debugger.log", "health.log", "workspace-check.log"] {
        let p = root.join("runtime").join(name);
        out.push_str(&format!("===== runtime/{} =====\r\n", name));
        match std::fs::read_to_string(&p) {
            Ok(s) if s.is_empty() => out.push_str("（空文件）\r\n\r\n"),
            Ok(s) => {
                // 日志可能很大：只保留末尾 400 行，避免 EDIT 控件吃爆内存
                let lines: Vec<&str> = s.lines().collect();
                // 【A6-7c】只看「本次后台启动之后」的记录，而不是末 400 行。
                // 日志格式固定为 "[<unix秒>] 内容"，解析时间戳按启动时刻过滤。
                // 解析不出时间戳的行（例如截断时插入的提示行）保留，避免误吞。
                let since = started_at();
                let mut kept: Vec<&str> = Vec::new();
                let mut filtered = 0usize;
                for l in &lines {
                    match parse_log_ts(l) {
                        Some(ts) if ts < since => { filtered += 1; }
                        _ => kept.push(l),
                    }
                }
                if filtered > 0 {
                    out.push_str(&format!(
                        "……已隐藏 {} 行（本次启动之前的记录，启动于 {}）……\r\n\r\n",
                        filtered,
                        fmt_time(since)
                    ));
                }
                // 仍限制上限，防止单次启动内日志爆炸把 EDIT 撑爆
                const MAX_SHOW: usize = 2000;
                let start = kept.len().saturating_sub(MAX_SHOW);
                if start > 0 {
                    out.push_str(&format!("……本次启动内的记录还有 {} 行未显示……\r\n", start));
                }
                for l in &kept[start..] {
                    out.push_str(l);
                    out.push_str("\r\n");
                }
                out.push_str("\r\n");
            }
            // 【A6-7b】原先是「（文件不存在）」，用户打开日志页看到这句会困惑：
            // 我打开了日志功能，它却说没日志。改成描述当前状态而不是报错。
            Err(_) => out.push_str("尚无日志：本后台启动以来还没有发生需要记录的事件。\r\n\r\n"),
        }
    }
    out
}

/// 从 "[<unix秒>] 内容" 这样的日志行里取出时间戳。
/// 取不到返回 None（例如截断提示行、格式异常行）——调用方会保留这类行。
fn parse_log_ts(line: &str) -> Option<u64> {
    let s = line.strip_prefix('[')?;
    let end = s.find(']')?;
    s[..end].trim().parse::<u64>().ok()
}

/// 把 Unix 秒格式化成 "HH:MM:SS"（只用于提示，不做时区换算细节）。
/// 用本地时间：把秒数直接对 86400 取模再加时区偏移太复杂，
/// 这里简单用系统本地时间计算。
fn fmt_time(secs: u64) -> String {
    use std::time::{Duration, UNIX_EPOCH};
    // days since epoch → 用一个已知的本地偏移近似不可靠，改为只显示时:分:秒
    let total = secs % 86400;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    let _ = (Duration::from_secs(0), UNIX_EPOCH);
    format!("{:02}:{:02}:{:02} UTC", h, m, s)
}

/// 查运行中的内核进程（node.exe 跑 bin.js --profile）
/// 零内核耦合：只读进程命令行，不碰内核数据
fn find_kernel_pids() -> Option<Vec<u32>> {
    use std::process::Command;
    let script = "Get-CimInstance Win32_Process -Filter \"Name='node.exe'\" | \
        Where-Object { $_.CommandLine -like '*bin.js*--profile*' } | \
        ForEach-Object { $_.ProcessId }";
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let pids: Vec<u32> = s.lines().filter_map(|l| l.trim().parse().ok()).collect();
    Some(pids)
}

/// 查程序进程 pid（按 exe 名找，排除自己）
fn find_shell_pid() -> Option<u32> {
    use std::process::Command;
    let me = unsafe { GetCurrentProcessId() };
    let script = "Get-Process -Name 'dsh-local-shell' -ErrorAction SilentlyContinue | \
        ForEach-Object { $_.Id }";
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    for l in s.lines() {
        if let Ok(p) = l.trim().parse::<u32>() {
            if p != me { return Some(p); }
        }
    }
    None
}

/// 取进程内存与线程数
fn process_stats(pid: u32) -> Option<(f64, u32)> {
    use std::process::Command;
    let script = format!("$p = Get-Process -Id {} -ErrorAction SilentlyContinue; \
        if ($p) {{ \"{{0}}|{{1}}\" -f [math]::Round($p.WorkingSet64/1MB,1), $p.Threads.Count }}", pid);
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let line = s.trim();
    let mut it = line.split('|');
    let ws: f64 = it.next()?.trim().parse().ok()?;
    let thr: u32 = it.next()?.trim().parse().ok()?;
    Some((ws, thr))
}

/// 调 SendMessageW 插入一个列表项并设置子列文本。
/// 返回新项索引；失败返回 -1。
unsafe fn lvInsertRow(list: Hwnd, row: i32, cols: &[&str]) -> i32 {
    if list.is_null() || cols.is_empty() { return -1; }

    let first = wide(cols[0]);
    let mut item = LvItemW {
        mask: LVIF_TEXT,
        i_item: row,
        i_sub_item: 0,
        state: 0, state_mask: 0,
        psz_text: first.as_ptr(),
        cch_text: -1,
        i_image: 0, l_param: 0, i_indent: 0, i_group_id: 0,
        c_columns: 0, pu_columns: std::ptr::null_mut(),
        p_columns: std::ptr::null_mut(), pi_col_fmt: std::ptr::null_mut(),
    };
    let idx = SendMessageW(list, LVM_INSERTITEMW, 0, &mut item as *mut _ as isize) as i32;
    if idx < 0 { return -1; }

    for (i, text) in cols.iter().enumerate().skip(1) {
        let w = wide(text);
        let mut sub = LvItemW {
            mask: LVIF_TEXT,
            i_item: idx,
            i_sub_item: i as i32,
            state: 0, state_mask: 0,
            psz_text: w.as_ptr(),
            cch_text: -1,
            i_image: 0, l_param: 0, i_indent: 0, i_group_id: 0,
            c_columns: 0, pu_columns: std::ptr::null_mut(),
            p_columns: std::ptr::null_mut(), pi_col_fmt: std::ptr::null_mut(),
        };
        SendMessageW(list, LVM_SETITEMTEXTW, idx as usize, &mut sub as *mut _ as isize);
    }
    idx
}

/// 选中列表里的全部行。批量操作前先全选是常见用法。
unsafe fn lvSelectAll(list: Hwnd) {
    if list.is_null() { return; }
    let count = SendMessageW(list, LVM_GETSELECTEDCOUNT, 0, 0);
    let _ = count;
    // 遍历所有行，把 LVIS_SELECTED 置上。行数从 LVM_GETITEMCOUNT 拿。
    const LVM_GETITEMCOUNT: u32 = 0x1000 + 4;
    let n = SendMessageW(list, LVM_GETITEMCOUNT, 0, 0) as i32;
    for i in 0..n.max(0) {
        let mut item = LvItemW {
            mask: 0, state: LVIS_SELECTED, state_mask: LVIS_SELECTED,
            i_item: i, i_sub_item: 0,
            psz_text: std::ptr::null(), cch_text: 0,
            i_image: 0, l_param: 0, i_indent: 0, i_group_id: 0,
            c_columns: 0, pu_columns: std::ptr::null_mut(),
            p_columns: std::ptr::null_mut(), pi_col_fmt: std::ptr::null_mut(),
        };
        SendMessageW(list, LVM_SETITEMSTATE, i as usize, &mut item as *mut _ as isize);
    }
}

/// 取消全部选中（「全选」按钮的切换方向之一）
unsafe fn lvDeselectAll(list: Hwnd) {
    if list.is_null() { return; }
    let n = lvItemCount(list);
    for i in 0..n.max(0) {
        let mut item = LvItemW {
            mask: LVIS_SELECTED, state: 0, state_mask: LVIS_SELECTED,
            i_item: i, i_sub_item: 0,
            psz_text: std::ptr::null(), cch_text: 0,
            i_image: 0, l_param: 0, i_indent: 0, i_group_id: 0,
            c_columns: 0, pu_columns: std::ptr::null_mut(),
            p_columns: std::ptr::null_mut(), pi_col_fmt: std::ptr::null_mut(),
        };
        SendMessageW(list, LVM_SETITEMSTATE, i as usize, &mut item as *mut _ as isize);
    }
}

/// 取当前选中的行数（用于批量操作前的判断）
/// 统计「选中的行里有多少是失效工作区（可重建）」。
/// 靠 WS_ROW_REBUILDABLE 与列表同序的布尔数组判断。
unsafe fn count_selected_rebuildable(list: Hwnd) -> i32 {
    if list.is_null() { return 0; }
    let flags = match WS_ROW_REBUILDABLE.lock() {
        Ok(m) => m.clone(),
        Err(p) => p.into_inner().clone(),
    };
    let total = lvItemCount(list);
    let mut n = 0;
    let mut i = -1i32;
    loop {
        // LVM_GETNEXTITEM + LVNI_SELECTED
        i = SendMessageW(list, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize) as i32;
        if i < 0 { break; }
        if i < total {
            if let Some(&ok) = flags.get(i as usize) {
                if ok { n += 1; }
            }
        }
    }
    n
}

unsafe fn lvSelectedCount(list: Hwnd) -> i32 {
    if list.is_null() { return 0; }
    SendMessageW(list, LVM_GETSELECTEDCOUNT, 0, 0) as i32
}

/// 取列表总行数
unsafe fn lvItemCount(list: Hwnd) -> i32 {
    if list.is_null() { return 0; }
    const LVM_GETITEMCOUNT: u32 = 0x1000 + 4;
    SendMessageW(list, LVM_GETITEMCOUNT, 0, 0) as i32
}

/// 取所有被选中行的索引。
///
/// 为什么需要：A6-2b 的核心——重建只作用于用户选中的行，
/// 而不是像以前那样无视选中、直接处理全部异常项。
unsafe fn lvSelectedIndices(list: Hwnd) -> Vec<i32> {
    let mut out = Vec::new();
    if list.is_null() { return out; }
    const LVIS_SELECTED_STATE: u32 = 0x0002;
    let n = lvItemCount(list);
    for i in 0..n.max(0) {
        let mut item = LvItemW {
            mask: LVIS_SELECTED_STATE, state: 0, state_mask: LVIS_SELECTED_STATE,
            i_item: i, i_sub_item: 0,
            psz_text: std::ptr::null(), cch_text: 0,
            i_image: 0, l_param: 0, i_indent: 0, i_group_id: 0,
            c_columns: 0, pu_columns: std::ptr::null_mut(),
            p_columns: std::ptr::null_mut(), pi_col_fmt: std::ptr::null_mut(),
        };
        SendMessageW(list, LVM_GETITEMSTATE, i as usize, &mut item as *mut _ as isize);
        if item.state & LVIS_SELECTED != 0 { out.push(i); }
    }
    out
}

/// 给 LISTVIEW 建列
unsafe fn lvInitColumns(list: Hwnd) {
    if list.is_null() { return; }
    for (i, (title, width)) in WS_COLUMNS.iter().enumerate() {
        let w = wide(title);
        let mut col = LvColumnW {
            mask: LVCF_TEXT | LVCF_WIDTH | LVCF_SUBITEM,
            fmt: 0,
            cx: *width,
            psz_text: w.as_ptr(),
            cch_text: -1,
            i_sub_item: i as i32,
            i_image: 0, i_order: 0,
            cx_min: 0, cx_default: 0, cx_ideal: 0,
        };
        SendMessageW(list, LVM_INSERTCOLUMNW, i, &mut col as *mut _ as isize);
    }
    // 整行选中 + 网格线，可读性更好
    SendMessageW(list, LVM_SETEXTENDEDLISTVIEWSTYLE, 0,
        (LVS_EX_FULLROWSELECT | LVS_EX_GRIDLINES) as isize);
}

/// 把一次检查结果填进列表。所有行都可选中（批量操作的基础）。
///
/// 【A6-2b】同时维护 WS_REAL_ROWS：只有真实工作区行才允许「重建」，
/// 「（全部正常）」这类占位行必须被排除，否则会拿不存在的路径去操作。
/// 【逐行可重建标记】与列表同序：true 表示这一行对应的工作区路径失效、可以重建。
/// 注意：第 5 列"可迁移"描述的是会话状态，不等于"这一行能点重建"。
static WS_ROW_REBUILDABLE: std::sync::Mutex<Vec<bool>> = std::sync::Mutex::new(Vec::new());

unsafe fn lvFillFromCheck(list: Hwnd, res: &crate::workspace::WorkspaceCheckResult) {
    if list.is_null() { return; }
    SendMessageW(list, LVM_DELETEALLITEMS, 0, 0);

    // 【会话为主】有会话统计时，按「工作区 + 会话数」展示
    if !res.session_groups.is_empty() {
        WS_REAL_ROWS.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut rebuildable: Vec<bool> = Vec::with_capacity(res.session_groups.len());
        let mut row = 0i32;
        for g in &res.session_groups {
            // 只有"已登记但路径失效"的行才允许重建；正常/未分组都不允许
            rebuildable.push(g.registered && !g.path_ok);
            let path_txt = if g.registered { g.path.as_str() } else { "（未登记工作区）" };
            let path_status = if !g.registered { "—" } else if g.path_ok { "正常" } else { "失效" };
            let migratable = if g.sessions == 0 {
                "—"
            } else if !g.registered {
                "需归类"
            } else if !g.path_ok {
                "需先建目录"
            } else if g.corrupt > 0 {
                "部分损坏"
            } else {
                "可迁移"
            };
            let sess = if g.corrupt > 0 {
                format!("{}（坏{}）", g.sessions, g.corrupt)
            } else {
                format!("{}", g.sessions)
            };
            lvInsertRow(list, row, &[g.title.as_str(), path_txt, &sess, path_status, migratable]);
            row += 1;
        }
        if let Ok(mut m) = WS_ROW_REBUILDABLE.lock() { *m = rebuildable; }
        return;
    }

    // 路径全部正常时给一行提示，而不是空白（空白会让用户以为坏了）
    if res.broken.is_empty() {
        WS_REAL_ROWS.store(false, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut m) = WS_ROW_REBUILDABLE.lock() { m.clear(); }
        lvInsertRow(list, 0, &["（全部正常）", format!("共 {} 个工作区", res.total).as_str(), "0", "正常", "—"]);
        return;
    }

    WS_REAL_ROWS.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut rebuildable: Vec<bool> = Vec::with_capacity(res.broken.len());
    for (i, b) in res.broken.iter().enumerate() {
        rebuildable.push(true); // 本分支就是失效列表，全部可重建
        let status = if b.parent_exists { "路径不存在" } else { "路径+父目录都不存在" };
        lvInsertRow(list, i as i32, &[b.title.as_str(), b.path.as_str(), "0", status, "需先建目录"]);
    }
    if let Ok(mut m) = WS_ROW_REBUILDABLE.lock() { *m = rebuildable; }
}

/// 扫描锁标志：true = 正在扫描
static WS_SCANNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 列表里是否有「真实工作区行」（而非「（全部正常）」这类占位行）。
/// lvFillFromCheck 填表时设置，refresh_ws_button_states 读取。
static WS_REAL_ROWS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 【扫描锁】扫描期间禁用工作区的文件操作按钮。
/// 「重新扫描」不锁（它是发起扫描的那个）；其余会改文件系统的按钮在扫描完成前锁定，
/// 避免用户在「列表还是上一次结果」时点重建 —— 那会用旧数据建错目录。
unsafe fn set_ws_buttons_enabled(h: Hwnd, enabled: bool) {
    WS_SCANNING.store(!enabled, std::sync::atomic::Ordering::Relaxed);
    refresh_ws_button_states(h);
}

/// 【A6-2b】按「扫描状态 + 选中状态」统一刷新工作区按钮。
///
/// 三条规则：
///  1. 扫描进行中 → 除「重新扫描」外全部禁用
///  2. 扫描完成且**有选中行** → 两个重建按钮可用，否则禁用
///  3. 「全选」在「全选 ⇄ 取消全选」之间切换；无真实行时禁用
///
/// 为什么文案要动态改：用户指出「全选」与「重建全部」语义重叠，
/// 改成「全选/取消」切换 + 「重建选中」后两者职责不再交叉。
unsafe fn refresh_ws_button_states(h: Hwnd) {
    #[link(name = "user32")]
    extern "system" {
        fn EnableWindow(h: Hwnd, enable: Bool) -> Bool;
    }

    let list = GetDlgItem(h, IDC_WS_LIST);
    let scanning = WS_SCANNING.load(std::sync::atomic::Ordering::Relaxed);
    let total = lvItemCount(list);
    let sel = lvSelectedCount(list);
    let has_real_rows = total > 0 && WS_REAL_ROWS.load(std::sync::atomic::Ordering::Relaxed);

    // 【只读锁】扫描外部目录时，写操作全部锁死 —— 不看选中状态，一律禁用。
    // 原因：扫描 ~/.dsh 时若允许点"重建"，会往官方桌面端的数据里写东西。
    let read_only = WS_READ_ONLY.load(std::sync::atomic::Ordering::Relaxed);
    let can_select_all = !scanning && has_real_rows;
    let all_selected = has_real_rows && sel == total;

    // 【逐行判断】选中的行里必须至少有一行是「路径失效」的工作区，才允许重建。
    // 不能只看 sel > 0：现在列表同时展示正常与失效工作区，
    // 只看"有选中"就能重建 → 用户会把健康工作区当失效的去"重建"，项目内的还会真写盘。
    let selected_rebuildable = count_selected_rebuildable(list) > 0;
    let can_rebuild = !scanning && has_real_rows && selected_rebuildable && !read_only;

    for id in [IDC_WS_REBUILD_ORIG, IDC_WS_REBUILD_PORT] {
        let c = GetDlgItem(h, id);
        if !c.is_null() { EnableWindow(c, if can_rebuild { 1 } else { 0 }); }
    }

    let sel_btn = GetDlgItem(h, IDC_WS_SELECT_ALL);
    if !sel_btn.is_null() {
        EnableWindow(sel_btn, if can_select_all { 1 } else { 0 });
        let label = if all_selected { "取消全选" } else { "全选" };
        let w = wide(label);
        SetWindowTextW(sel_btn, w.as_ptr());
    }

    // 「重新扫描」永远可用（扫描中也可点，用于重跑）
    let rescan = GetDlgItem(h, IDC_WS_RESCAN);
    if !rescan.is_null() { EnableWindow(rescan, 1); }
}


// ============ 【A6-6】内核操作支持 ============

/// 操作结果中转槽：(窗口句柄, 结果文本)
static ACT_RESULT: std::sync::Mutex<Option<(usize, String)>> = std::sync::Mutex::new(None);

/// 待确认的更新：(窗口句柄, 目标版本, 询问文案)
static WS_PENDING_UPDATE: std::sync::Mutex<Option<(usize, String, String)>> =
    std::sync::Mutex::new(None);

/// 待确认的会话修复：(窗口句柄, 扫描报告文本, 可修复数)
static WS_PENDING_REPAIR: std::sync::Mutex<Option<(usize, String, u64)>> =
    std::sync::Mutex::new(None);

/// 【D1 触发点 1】打开「管理 dsh 命令」前先查死链。
///
/// 只在**确实装过**（注册表有所有权记录）且**目录已经不在了**时才提示。
/// 从没装过的人完全无感 —— 用户明确强调「不要误报」。
///
/// 查到了也不自动移除：改 PATH 是敏感操作，必须用户自己确认。
fn handle_deadlink_before_dshcmd(h: Hwnd) {
    let Some(dead) = crate::ops_maint::check_dsh_command_deadlink() else { return };
    log_line(&format!(
        "[dsh-cmd] 检测到死链：{}（目录已不存在）",
        dead.recorded_dir
    ));
    let ok = ask_yes_no(
        "检测到失效的 dsh 命令登记",
        &format!(
            "PATH 里还留着一条 dsh 命令登记，但它指向的目录已经不存在了。\n\n             失效路径：\n{}\n\n             通常是因为程序目录被移动或整个文件夹拷到了别的机器。\n\n             要现在把它从 PATH 里移除吗？\n             （移除只删这一条登记，不影响其他 dsh 安装）",
            dead.recorded_dir
        ),
    );
    if !ok {
        set_act_output(h, "已保留失效登记，未做改动。");
        return;
    }
    match crate::ops_maint::run_manager_op("remove") {
        Ok(s) => {
            log_line("[dsh-cmd] 已移除死链登记");
            set_act_output(h, &format!("✅ 已移除失效登记\n\n{}", s));
        }
        Err(e) => {
            log_line(&format!("[dsh-cmd] 移除死链失败：{}", e));
            set_act_output(h, &format!("❌ 移除失败\n\n{}", e));
        }
    }
}

/// 把文本写进操作页的输出区。
///
/// 【必须统一转 CRLF】Windows 的 EDIT 控件只认 \r\n，只写 \n 会被当成普通字符，
/// 整段文字挤成一排 —— 这就是用户反馈「一句连着一句、根本不分段」的根因。
/// 在这里集中转换，比改 30 多处文案可靠（新加文案忘了转也不会再有这个问题）。
fn set_act_output(h: Hwnd, text: &str) {
    unsafe {
        let c = GetDlgItem(h, IDC_ACT_OUTPUT);
        if !c.is_null() {
            let t = wide(&to_crlf(text));
            SetWindowTextW(c, t.as_ptr());
        }
    }
}

/// 把裸 \n 转成 \r\n；已经是 \r\n 的不动（避免变成 \r\r\n）。
fn to_crlf(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + s.len() / 8);
    let mut prev = '\0';
    for ch in s.chars() {
        if ch == '\n' && prev != '\r' {
            out.push('\r');
        }
        out.push(ch);
        prev = ch;
    }
    out
}

/// 跑 sidecar 拿内核地址。
///
/// force_restart = true 时传 --force-restart，让 sidecar 停掉旧内核再起新的；
/// false 只是复连（拿当前地址）。
///
/// 为什么不开窗口：调试后台的职责是诊断和运维，开窗口是程序的事。
/// 这里只把地址和日志显示给用户，需要窗口时用户自己从托盘开。
/// 【A15】跑 sidecar 并等到 ready 帧就返回，不等进程结束。
///
/// 为什么必须这样：sidecar 是**常驻进程**（报完 ready 就等着内核退出）。
/// 用 `Command::output()` 会一直等它退出 —— 内核活着时永远等不到，
/// 表现就是按钮/托盘卡住，窗口也不开。
///
/// 四处共用：后台「重连」「重启」+ 托盘「重连」「重启」。
///
/// 返回 (stdout 全文, stderr 全文, 提前结束原因)。
pub fn spawn_sidecar_until_ready(force_restart: bool) -> Result<(String, String, Option<String>), String> {
    use std::process::{Command, Stdio};

    let sidecar = project_root().join("src/shell/sidecar.js");
    if !sidecar.exists() {
        return Err(format!("找不到 sidecar：{}", sidecar.display()));
    }

    let mut cmd = Command::new("node");
    cmd.arg(&sidecar);
    if force_restart {
        cmd.arg("--force-restart");
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    // 【CREATE_BREAKAWAY_FROM_JOB 的真实约束 —— 审核指出，2026-12-13 修】
    //
    // 想让它脱离主程序的 Job，好让它在主程序退出时不被 KILL_ON_JOB_CLOSE 连带杀掉。
    // 但这个标志有个硬前提：**父进程所在的 Job 必须允许 breakaway**
    // （JOB_OBJECT_LIMIT_BREAKAWAY_OK）。
    //
    // 现实是：ensure_kill_on_close_job() 只设了 KILL_ON_JOB_CLOSE，**没设** BREAKAWAY_OK；
    // 而且程序还可能被外部 Job 管着（Windows Terminal、启动器、CI）。
    // 这些情况下 CreateProcess 会直接失败，返回 ERROR_ACCESS_DENIED(5)。
    //
    // 所以不能无条件加这个标志——加了会让重连/重启内核整条路径直接坏掉。
    // 正确做法：先试带 BREAKAWAY，被拒绝就退回普通方式（放弃脱离 Job 的收益，
    // 但保证功能可用）。宁可少一个防护，不能启动不了。
    let child_result = {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

            // 第一次：尝试脱离 Job
            let first = cmd.creation_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB).spawn();
            match first {
                Ok(c) => {
                    log_line("[sidecar] 已用 BREAKAWAY_FROM_JOB 拉起（脱离 Job）");
                    Ok(c)
                }
                Err(e) if e.raw_os_error() == Some(5) => {
                    // ERROR_ACCESS_DENIED：父 Job 不允许 breakaway，退回普通方式
                    log_line(&format!(
                        "[sidecar] BREAKAWAY 被拒绝（{}），退回普通启动（继承 Job）",
                        e
                    ));
                    cmd.creation_flags(CREATE_NO_WINDOW).spawn()
                }
                Err(e) => Err(e),
            }
        }
        #[cfg(not(windows))]
        {
            cmd.spawn()
        }
    };

    let mut child = child_result.map_err(|e| {
        crate::node_check::node_error_hint(&e)
    })?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    // stderr 单独线程收，避免管道写满把 sidecar 卡住
    let stderr_handle = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = String::new();
        if let Some(mut s) = stderr_pipe {
            let _ = s.read_to_string(&mut buf);
        }
        buf
    });

    // 逐行读 stdout，最多等 90 秒（内核冷启动实测 8-11s，留足余量）
    let mut stdout_all = String::new();
    let mut reason: Option<String> = None;
    if let Some(out) = stdout_pipe {
        use std::io::{BufRead, BufReader};
        use std::sync::mpsc;
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                reason = Some("90 秒超时".to_string());
                break;
            }
            match rx.recv_timeout(left) {
                Ok(line) => {
                    stdout_all.push_str(&line);
                    stdout_all.push('\n');
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                        let ev = v["event"].as_str();
                        if ev == Some("error") {
                            reason = Some(format!(
                                "sidecar 报错：{}",
                                v["message"].as_str().unwrap_or("（无详情）")
                            ));
                            break;
                        }
                        if v["url"].as_str().is_some() || ev == Some("reused") {
                            break;   // 拿到地址（或确认复用）就返回
                        }
                    }
                }
                Err(_) => {
                    reason = Some("stdout 管道关闭（sidecar 已退出）".to_string());
                    break;
                }
            }
        }
    } else {
        reason = Some("拿不到 stdout 管道".to_string());
    }

    let stderr = stderr_handle.join().unwrap_or_default();
    Ok((stdout_all, stderr, reason))
}

fn run_sidecar_and_get_url(force_restart: bool) -> String {
    // 【A15】统一走公共函数：spawn 到 ready 帧就返回，不等常驻进程结束。
    let (stdout, stderr, early) = match spawn_sidecar_until_ready(force_restart) {
        Ok(v) => v,
        Err(e) => return e,
    };

    // 从 stdout 里找 url（公共函数已保证读到 url 或 reused 才返回）
    let mut url: Option<String> = None;
    for line in stdout.lines() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            if let Some(u) = v["url"].as_str() {
                url = Some(u.to_string());
                break;
            }
        }
    }
    // reused 时 stdout 不带 url，回退读状态文件（下面原有的逻辑会处理）
    let _ = &early;

    // 【修复】sidecar 在「已有实例」时只输出 {"event":"reused"}，**不带 url**：
    //   stderr: [sidecar] 已有 sidecar 实例在运行，本次退出（由程序复用已有内核）
    //   stdout: {"event":"reused","message":"已有 sidecar 实例"}
    // 这是 sidecar 的设计——复用时不重复报地址。但地址其实写在 runtime/shell-state.json 里，
    // 由持有锁的那个实例维护。所以拿不到 stdout 的 url 时，回退读状态文件。
    let mut from_state = false;
    if url.is_none() {
        if let Some(u) = read_url_from_shell_state() {
            url = Some(u);
            from_state = true;
        }
    }

    let mut msg = String::new();
    match url {
        Some(u) => {
            if from_state {
                msg.push_str(&format!("✅ 内核已在运行（复用了现有实例）\n\n内核地址：{}\n\n", u));
                msg.push_str("说明：已有 sidecar 在跑，本次没有再起新实例，\n地址取自 runtime/shell-state.json。\n");
            } else {
                msg.push_str(&format!("✅ 成功\n\n内核地址：{}\n\n", u));
                msg.push_str("sidecar 已在后台常驻（健康监视同步启动，日志见 runtime/health.log）。\n");
                msg.push_str("需要窗口的话，请从托盘菜单点「打开/切回界面」。\n");
            }
        }
        None => {
            msg.push_str("❌ 没有拿到内核地址\n\n");
            msg.push_str("（90 秒内没等到 ready 帧，且 runtime/shell-state.json 里也没有可用地址）\n\n");
            msg.push_str("常见原因：内核冷启动超过 90 秒、Node.js 不在 PATH、或内核目录缺失。\n");
            msg.push_str("可先点「打开 / 切回界面」重试（它会自动拉起内核），或查看日志页的 sidecar 输出。\n\n");
        }
    }
    if !stderr.trim().is_empty() {
        msg.push_str("\n--- stderr ---\n");
        msg.push_str(&stderr.chars().take(1500).collect::<String>());
    }
    msg.push_str("\n--- stdout ---\n");
    msg.push_str(&stdout.chars().take(2000).collect::<String>());
    msg
}

/// 【A6-6c】三级确认：要求输入指定关键词才放行。供程序（main.rs）与调试后台共用。
///
/// parent 传 0（空句柄）表示没有父窗口，此时不做模态禁用。
/// 返回 true = 用户输对了关键词并点了确定。
pub fn ask_keyword_confirm(body: &str, keyword: &str) -> bool {
    let parent = unsafe {
        // 没有现成 HWND 时给空指针，confirm() 会跳过 EnableWindow
        std::ptr::null_mut()
    };
    // 标题按关键词推断，不能写死「确认全部重启」——
    // 同一个函数还被「重启内核」(RESTART) 用，写死会让标题张冠李戴。
    let title = match keyword {
        "ALL" => "确认全部重启",
        "RESTART" => "确认重启内核",
        "SHELL" => "确认重启程序",
        "ENV" => "确认修改环境变量",
        "DELETE" => "确认删除",
        "MIGRATE" => "确认便携化迁移",
        "REPAIR" => "确认修复会话日志",
        _ => "请确认操作",
    };
    let spec = crate::confirm::ConfirmSpec {
        title: title.to_string(),
        body: body.to_string(),
        keyword: Some(keyword.to_string()),
    };
    matches!(
        unsafe { crate::confirm::confirm(parent, spec) },
        crate::confirm::ConfirmResult::Ok
    )
}


// ============ 【A6-6b】新增操作的辅助函数 ============

/// 检查内核更新 —— 直接复用托盘那套完整实现。
///
/// 【为什么改成复用】原来这里我另写了一套：只列本地 kernels/ 目录，
/// 不联网、不比较通道、不标当前版本 —— 和托盘的「检查内核更新」明显不一致
/// （托盘会联网查 alpha/rc/正式版各是什么，还标出「当前内核在此」）。
/// 两处不一致会让用户困惑：同一件事，两个入口给不同答案。
///
/// 注意：与官方 Desktop 的「检查更新」语义不同，**不要对齐**：
///   官方 = Electron 单体应用，更新换整个 app
///   我们 = 程序 + 内核分离，只换 kernels/<ver>/
/// 架构不同，更新对象就不同，硬对齐反而是错的。
fn check_kernel_update() -> String {
    let (title, body) = crate::check_kernel_update();
    // 换行符不在这里转：set_act_output 已统一转成回车换行（更可靠，新文案不会漏）。
    format!("=== {} ===\n\n{}", title, body)
}

/// 管理 dsh 命令：与托盘同名菜单行为一致。
///
/// 【先前实现是错的】我原以为这是"在项目里找 bin/dsh.cmd"，
/// 实际托盘的实现是：用**内核自带的** bin.js 生成临时 bat，
/// 在新终端里跑 `node bin.js --help`，让用户看可用命令。
/// 已在 main.rs 的 "dsh-command" 分支验证过真实逻辑。
fn dsh_command_status() -> String {
    let root = project_root();

    // 与托盘一致：从 shell-state.json 拿 kernelDir / dshHome（不看环境变量，它们可能是空的）
    let state = std::fs::read_to_string(root.join("runtime/shell-state.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());

    let (kernel_dir, dsh_home) = match state {
        Some(v) => {
            let k = v["kernelDir"].as_str().unwrap_or("").to_string();
            let h = v["dshHome"].as_str().unwrap_or("").to_string();
            (k, h)
        }
        None => (String::new(), String::new()),
    };

    let mut msg = String::new();
    msg.push_str("=== 管理 dsh 命令 ===\n\n");

    if kernel_dir.is_empty() {
        msg.push_str("读不到内核路径（runtime/shell-state.json 缺失或不完整）。\n\n");
        msg.push_str("请先正常启动一次程序，让 sidecar 写入状态。\n");
        return msg;
    }

    let bin = format!("{}/node_modules/@deepseek-ai/dsh/lib/bin.js", kernel_dir);
    msg.push_str(&format!("内核目录：{}\n", kernel_dir));
    msg.push_str(&format!("数据根：  {}\n", if dsh_home.is_empty() { "（未知）" } else { &dsh_home }));
    msg.push_str(&format!("命令入口：{}\n\n", bin));

    if !std::path::Path::new(&bin).exists() {
        msg.push_str("找不到内核入口 bin.js。\n\n");
        msg.push_str("可能原因：\n");
        msg.push_str("  · 内核目录不完整（更新中断？）\n");
        msg.push_str("  · 内核版本结构与预期不符\n\n");
        msg.push_str("建议：回归托盘菜单「检查内核更新」重装。\n");
        return msg;
    }
    msg.push_str("入口存在。\n\n");
    msg.push_str("要查看可用命令，请点下方「打开 dsh 终端」——\n");
    msg.push_str("它会在新窗口里运行 node bin.js --help（与托盘行为一致）。\n");
    msg
}

/// 打开 dsh 命令终端（与托盘 "dsh-command" 同逻辑）。
pub fn open_dsh_command_terminal() -> Result<(), String> {
    let root = project_root();
    let state = std::fs::read_to_string(root.join("runtime/shell-state.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    let (kernel_dir, dsh_home) = match state {
        Some(v) => (
            v["kernelDir"].as_str().unwrap_or("").to_string(),
            v["dshHome"].as_str().unwrap_or("").to_string(),
        ),
        None => return Err("读不到程序状态文件，请先正常启动一次程序。".to_string()),
    };
    if kernel_dir.is_empty() {
        return Err("状态文件缺少 kernelDir。".to_string());
    }
    let bin = format!("{}/node_modules/@deepseek-ai/dsh/lib/bin.js", kernel_dir);
    if !std::path::Path::new(&bin).exists() {
        return Err(format!("找不到内核入口：\n{}", bin));
    }

    // 写临时 bat（CRLF！LF 在 cmd 下会解析异常）
    let dir = std::env::temp_dir().join("dsh-local-shell");
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建临时目录：{}", e))?;
    let bat = dir.join("dsh-command.bat");
    let body = format!(
        "@echo off\r\nchcp 65001 >nul\r\ntitle 管理 dsh 命令\r\nset \"DSH_HOME={}\"\r\necho DSH_HOME=%DSH_HOME%\r\necho.\r\nnode \"{}\" --help\r\necho.\r\necho [命令已结束，窗口保持打开]\r\ncmd /k\r\n",
        dsh_home, bin
    );
    std::fs::write(&bat, body).map_err(|e| format!("无法写入 bat：{}", e))?;

    use std::process::Command;
    Command::new("cmd")
        .args(["/c", "start", "", &bat.display().to_string()])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法启动终端：{}", e))
}

/// 环境变量报告：列出本项目相关的变量及来源。
fn format_environment_report() -> String {
    // 【只列本项目自己的变量】不显示任何外部启动器的变量。
    // 用户明确要求：只扫和本项目相关的环境变量，其余扫不着也不该扫。
    let vars = crate::envedit::OWN_VARS;

    // 【排版】原先是「变量名 / 值：xxx / 说明：xxx」竖排，六组连在一起看不出结构。
    // 改成三列对齐表：变量名定宽 28、状态列定宽 6（已设置/未设置），后面才是值或说明。
    // 中文字符在等宽字体下占两格，所以用字符数而非字节数算宽度。
    let mut msg = String::new();
    // 不再是「只读查看」了 —— 编辑功能已实现，这个标题会误导
    msg.push_str("=== 本项目相关的环境变量 ===\n\n");

    // 表头
    msg.push_str(&format!("{:<28} {:<8} {}\n", "变量名", "状态", "值 / 说明"));
    msg.push_str(&"-".repeat(76));
    msg.push('\n');

    for (k, desc) in &vars {
        let v = std::env::var(k).unwrap_or_default();
        if v.is_empty() {
            msg.push_str(&format!("{:<28} {:<8} {}\n", k, "未设置", format!("默认 — {}", desc)));
        } else {
            // 有值时把值放第三列，说明另起一行缩进（值可能很长，挤一行会截断）
            msg.push_str(&format!("{:<28} {:<8} {}\n", k, "已设置", v));
            msg.push_str(&format!("{:<38}{}\n", "", format!("↳ {}", desc)));
        }
    }

    msg.push_str("\n注意事项\n");
    msg.push_str(&"-".repeat(76));
    msg.push('\n');
    // 这四条原是编辑功能还没实现时写的，现已全部过时：
    // 「不替用户设置」原指安装时不偷偷写环境变量 —— 这条仍成立，但与下文矛盾，
    //   现在编辑功能已实现，改成说明「只在你明确操作时才写」。
    // 「本页不修改任何东西」「编辑功能尚未实现」—— 已实现，删掉。
    // 对应变量已从列表移除，说明也一并删掉。
    msg.push_str("  · 本项目安装时不会自动写入任何环境变量；只有你在这里点「确定」才会写。\n");
    msg.push_str("  · 改动只影响【当前用户】（HKCU\\Environment），系统级变量与其他用户不受影响。\n");
    msg.push_str("  · 修改后新开的程序会看到新值；已运行的程序（含本程序）不受影响，需重启才生效。\n");
    msg.push_str("  · 每次修改都会先列出全部改动并二次确认，可以随时取消。\n");
    msg
}



// ============ 【A6-4】环境变量编辑 ============

/// 允许编辑的变量（白名单，绝不提供任意变量编辑入口）
const EDITABLE_VARS: [(&str, &str); 5] = [
    ("DSH_LOCAL_SHELL_KERNEL", "内核目录（最高优先，留空=用默认）"),
    ("DSH_LOCAL_SHELL_DATA_ROOT", "数据根（留空=用 <程序目录>/data）"),
    ("DSH_SHELL_BROWSER", "渲染浏览器路径（留空=用系统默认）"),
    ("DSH_LOCAL_SHELL_PROFILE", "内核 profile（留空=web）"),
    ("DSH_LOCAL_SHELL_PORT", "内核端口（留空=3080）"),
];

/// 弹一个输入框让用户填新值。返回 None = 取消，Some("") = 清空该变量。
///
/// 为什么不复用 confirm.rs：那个是「输入关键词确认」，这里是「输入实际值」，
/// 语义不同。但底层窗口逻辑相同，所以复用同一套 Win32 调用方式。
/// 【A15】内核清理对话框：列出 kernels/ 下的内核版本，勾选后返回被选中的版本号。
///
/// 返回 Some(versions) = 用户确认（至少勾了一个且未被禁用的）；
/// None = 取消。
///
/// 运行中 / 环境变量指定的内核（in_use）**禁止勾选**（复选按钮置灰 + 文案标注）。
fn kernel_clean_dialog(items: &[crate::kernel_update::KernelVersionInfo]) -> Option<Vec<String>> {
  unsafe {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;

    #[link(name = "user32")]
    extern "system" {
        fn CreateWindowExW(ex: u32, cls: *const u16, t: *const u16, st: u32,
            x: i32, y: i32, w: i32, h: i32, parent: Hwnd, menu: *mut c_void,
            inst: *mut c_void, param: *mut c_void) -> Hwnd;
        fn RegisterClassW(wc: *const WndClassEx) -> u16;
        fn GetModuleHandleW(n: *const u16) -> *mut c_void;
        fn ShowWindow(h: Hwnd, c: i32) -> i32;
        fn UpdateWindow(h: Hwnd) -> i32;
        fn IsWindow(h: Hwnd) -> i32;
        fn DestroyWindow(h: Hwnd) -> i32;
        fn GetMessageW(m: *mut MsgEx, h: Hwnd, a: u32, b: u32) -> i32;
        fn TranslateMessage(m: *const MsgEx) -> i32;
        fn DispatchMessageW(m: *const MsgEx) -> isize;
        fn PostQuitMessage(c: i32);
        fn GetDlgItem(h: Hwnd, id: i32) -> Hwnd;
        fn SendMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
        fn EnableWindow(h: Hwnd, e: i32) -> i32;
        fn GetSystemMetrics(i: i32) -> i32;
        fn IsDialogMessageW(h: Hwnd, m: *const MsgEx) -> i32;
        fn PeekMessageW(m: *mut MsgEx, h: Hwnd, a: u32, b: u32, r: u32) -> i32;
        fn GetWindowLongPtrW(h: Hwnd, i: i32) -> isize;
        fn SetWindowLongPtrW(h: Hwnd, i: i32, v: isize) -> isize;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateFontW(a: i32,b: i32,c_: i32,d: i32,e: i32,f: u32,g: u32,hh: u32,i: u32,j: u32,k: u32,l: u32,m: u32,n: *const u16) -> *mut c_void;
    }

    #[repr(C)]
    struct WndClassEx {
        style: u32,
        lpfn: Option<unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize>,
        cls_extra: i32, wnd_extra: i32,
        inst: *mut c_void, icon: *mut c_void, cursor: *mut c_void,
        bg: *mut c_void, menu: *const u16, cls_name: *const u16,
    }
    #[repr(C)]
    #[derive(Default)]
    struct MsgEx { hwnd: Hwnd, msg: u32, wp: usize, lp: isize, time: u32, x: i32, y: i32 }
    #[repr(C)]
    struct CreateStructEx { params: *mut c_void, inst: *mut c_void, menu: *mut c_void,
        parent: Hwnd, cy: i32, cx: i32, y: i32, x: i32, style: i32,
        name: *const u16, class: *const u16, ex: u32 }

    fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

    const IDC_OK: i32 = 8210;
    const IDC_CANCEL: i32 = 8211;
    const CHECK_BASE: i32 = 8220; // 复选框 id = 8220 + i
    const GWLP: i32 = -21;

    // 结果放全局，由 WM_COMMAND 写；None = 取消 / 未选
    static RESULT: std::sync::Mutex<Option<Vec<String>>> = std::sync::Mutex::new(None);
    static ITEMS: std::sync::Mutex<Vec<(String, bool)>> = std::sync::Mutex::new(Vec::new());
    {
        let mut it = ITEMS.lock().unwrap();
        it.clear();
        for it0 in items { it.push((it0.version.clone(), it0.in_use)); }
    }

    struct St { ok: bool }
    let st = Box::into_raw(Box::new(St { ok: false }));

    unsafe extern "system" fn proc(h: Hwnd, m: u32, wp: usize, lp: isize) -> isize {
        #[link(name = "user32")]
        extern "system" {
            fn DefWindowProcW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
            fn GetDlgItem(h: Hwnd, id: i32) -> Hwnd;
            fn DestroyWindow(h: Hwnd) -> i32;
            fn PostQuitMessage(c: i32);
            fn SendMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
            fn GetWindowLongPtrW(h: Hwnd, i: i32) -> isize;
            fn SetWindowLongPtrW(h: Hwnd, i: i32, v: isize) -> isize;
            fn SetFocus(h: Hwnd) -> Hwnd;
        }
        match m {
            0x0001 => {
                let cs = &*(lp as *const CreateStructEx);
                SetWindowLongPtrW(h, GWLP, cs.params as isize);
                0
            }
            0x0111 => {
                let id = (wp & 0xFFFF) as i32;
                let code = ((wp >> 16) & 0xFFFF) as u16;
                if code == 0 {
                    if id == IDC_OK {
                        let mut picked: Vec<String> = Vec::new();
                        for (i, it) in ITEMS.lock().unwrap().iter().enumerate() {
                            if it.1 { continue; } // in_use 禁止
                            let chk = GetDlgItem(h, CHECK_BASE + i as i32);
                            if !chk.is_null() {
                                let v = SendMessageW(chk, 0x00F0, 0, 0); // BM_GETCHECK
                                if v == 1 { // BST_CHECKED
                                    picked.push(it.0.clone());
                                }
                            }
                        }
                        RESULT.lock().unwrap().replace(picked);
                        DestroyWindow(h);
                    } else if id == IDC_CANCEL {
                        RESULT.lock().unwrap().replace(Vec::new());
                        DestroyWindow(h);
                    }
                }
                0
            }
            0x0007 => { // WM_SETFOCUS：设焦点到第一个可勾选控件，不销毁窗口
                let f = GetDlgItem(h, CHECK_BASE);
                if !f.is_null() { let _ = SetFocus(f); }
                0
            }
            0x0010 => { // WM_CLOSE：用户关窗口 → 视为取消
                RESULT.lock().unwrap().replace(Vec::new());
                DestroyWindow(h); 0
            }
            0x0002 => { PostQuitMessage(0); 0 }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }

    let inst = GetModuleHandleW(std::ptr::null());
    let cls = w("DshKernelCleanDlg");
    let wc = WndClassEx {
        style: 0, lpfn: Some(proc), cls_extra: 0, wnd_extra: 0,
        inst, icon: std::ptr::null_mut(), cursor: std::ptr::null_mut(),
        bg: (15 + 1) as *mut c_void, menu: std::ptr::null(),
        cls_name: cls.as_ptr(),
    };
    let _ = RegisterClassW(&wc as *const WndClassEx);

    RESULT.lock().unwrap().replace(Vec::new());
    let sw = GetSystemMetrics(0); let sh = GetSystemMetrics(1);
    let ww = 620;
    let rows = items.len().max(1) as i32;
    let hh = 140 + rows * 34 + 60;
    let h = CreateWindowExW(0, cls.as_ptr(), w("内核清理").as_ptr(), 0x80C80000,
        ((sw - ww) / 2).max(0), ((sh - hh) / 2).max(0), ww, hh,
        std::ptr::null_mut(), std::ptr::null_mut(), inst, st as *mut c_void);
    if h.is_null() {
        let err = {
            #[link(name = "kernel32")]
            extern "system" { fn GetLastError() -> u32; }
            GetLastError()
        };
        log_line(&format!("[kernel-clean] 对话框 CreateWindowExW 失败，GetLastError={}", err));
        drop(Box::from_raw(st)); return None;
    }

    let font = {
        let face = w("Microsoft YaHei UI");
        CreateFontW(-15, 0, 0, 0, 400, 0, 0, 0, 134, 0, 0, 5, 0, face.as_ptr())
    };
    let mk = |cls: &str, txt: &str, style: u32, x: i32, y: i32, ww2: i32, hh2: i32, id: i32| -> Hwnd {
        let c = CreateWindowExW(0, w(cls).as_ptr(), w(txt).as_ptr(), style,
            x, y, ww2, hh2, h, id as *mut c_void, inst, std::ptr::null_mut());
        if !c.is_null() && !font.is_null() { SendMessageW(c, 0x0030, font as usize, 1); }
        c
    };

    mk("STATIC", "勾选要卸载的内核版本（使用中的禁止勾选）。删除后不可恢复。", 0x50000000, 20, 12, 580, 22, 0);

    for (i, it) in items.iter().enumerate() {
        let size_txt = if it.size == 0 {
            "大小待统计".to_string()
        } else {
            format!("{} MB", it.size / 1024 / 1024)
        };
        let label = if it.in_use {
            format!("{}  （{}，使用中，不可删）", it.version, size_txt)
        } else {
            let def = if it.is_default { "默认，" } else { "" };
            format!("{}  （{}，{}）", it.version, size_txt, def)
        };
        // BS_AUTOCHECKBOX = 0x3；如果 in_use 则创建后禁用（EnableWindow=0）
        let chk = mk("BUTTON", &label, 0x50000003, 20, 44 + i as i32 * 34, 570, 24, CHECK_BASE + i as i32);
        if it.in_use && !chk.is_null() {
            EnableWindow(chk, 0);
        }
    }

    let btn_y = 44 + rows * 34 + 12;
    mk("BUTTON", "确定", 0x50000000, 400, btn_y, 90, 32, IDC_OK);
    mk("BUTTON", "取消", 0x50000000, 500, btn_y, 90, 32, IDC_CANCEL);

    EnableWindow(h, 1);
    ShowWindow(h, 5);
    UpdateWindow(h);

    let mut msg = MsgEx::default();
    loop {
        if IsWindow(h) == 0 { break; }
        let r = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
        if r <= 0 { break; }
        if IsDialogMessageW(h, &msg) == 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
    }
    let mut d = MsgEx::default();
    while PeekMessageW(&mut d, std::ptr::null_mut(), 0x0012, 0x0012, 1) != 0 {}
    let _ = st;
    let result = RESULT.lock().unwrap().take().unwrap_or_default();
    if result.is_empty() { None } else { Some(result) }
  }
}

fn ask_value(title: &str, prompt: &str, current: &str) -> Option<String> {
    unsafe {
        // 极简实现：用一个临时对话框 + EDIT + 确定/取消
        // 为了赶时间，这里复用 confirm 模块的能力不合适（它校验关键词），
        // 直接用 Win32 组合一个最小输入框。
        edit_value_dialog(title, prompt, current)
    }
}

/// 最小输入框对话框。返回 Some(新值) 或 None(取消)。
unsafe fn edit_value_dialog(title: &str, prompt: &str, current: &str) -> Option<String> {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;

    #[link(name = "user32")]
    extern "system" {
        fn CreateWindowExW(ex: u32, cls: *const u16, t: *const u16, st: u32,
            x: i32, y: i32, w: i32, h: i32, parent: Hwnd, menu: *mut c_void,
            inst: *mut c_void, param: *mut c_void) -> Hwnd;
        fn DefWindowProcW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
        fn RegisterClassW(wc: *const WndClassEx) -> u16;
        fn GetModuleHandleW(n: *const u16) -> *mut c_void;
        fn ShowWindow(h: Hwnd, c: i32) -> i32;
        fn UpdateWindow(h: Hwnd) -> i32;
        fn IsWindow(h: Hwnd) -> i32;
        fn DestroyWindow(h: Hwnd) -> i32;
        fn GetMessageW(m: *mut MsgEx, h: Hwnd, a: u32, b: u32) -> i32;
        fn TranslateMessage(m: *const MsgEx) -> i32;
        fn DispatchMessageW(m: *const MsgEx) -> isize;
        fn PostQuitMessage(c: i32);
        fn GetDlgItem(h: Hwnd, id: i32) -> Hwnd;
        fn GetWindowTextW(h: Hwnd, s: *mut u16, n: i32) -> i32;
        fn SetWindowTextW(h: Hwnd, s: *const u16) -> i32;
        fn SendMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
        fn EnableWindow(h: Hwnd, e: i32) -> i32;
        fn SetFocus(h: Hwnd) -> Hwnd;
        fn GetSystemMetrics(i: i32) -> i32;
        fn PostMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> i32;
        fn IsDialogMessageW(h: Hwnd, m: *const MsgEx) -> i32;
        fn PeekMessageW(m: *mut MsgEx, h: Hwnd, a: u32, b: u32, r: u32) -> i32;
        fn GetWindowLongPtrW(h: Hwnd, i: i32) -> isize;
        fn SetWindowLongPtrW(h: Hwnd, i: i32, v: isize) -> isize;
    }

    #[repr(C)]
    struct WndClassEx {
        style: u32,
        lpfn: Option<unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize>,
        cls_extra: i32, wnd_extra: i32,
        inst: *mut c_void, icon: *mut c_void, cursor: *mut c_void,
        bg: *mut c_void, menu: *const u16, cls_name: *const u16,
    }
    #[repr(C)]
    #[derive(Default)]
    struct MsgEx { hwnd: Hwnd, msg: u32, wp: usize, lp: isize, time: u32, x: i32, y: i32 }
    #[repr(C)]
    struct CreateStructEx { params: *mut c_void, inst: *mut c_void, menu: *mut c_void,
        parent: Hwnd, cy: i32, cx: i32, y: i32, x: i32, style: i32,
        name: *const u16, class: *const u16, ex: u32 }

    fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

    const IDC_EDIT: i32 = 8101;
    const IDC_OK: i32 = 8110;
    const IDC_CANCEL: i32 = 8111;
    const GWLP: i32 = -21;

    static RESULT: std::sync::Mutex<Option<Option<String>>> = std::sync::Mutex::new(None);

    struct St { ok: bool }
    let st = Box::into_raw(Box::new(St { ok: false }));

    unsafe extern "system" fn proc(h: Hwnd, m: u32, wp: usize, lp: isize) -> isize {
        #[link(name = "user32")]
        extern "system" {
            fn DefWindowProcW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
            fn GetDlgItem(h: Hwnd, id: i32) -> Hwnd;
            fn GetWindowTextW(h: Hwnd, s: *mut u16, n: i32) -> i32;
            fn DestroyWindow(h: Hwnd) -> i32;
            fn PostQuitMessage(c: i32);
            fn GetWindowLongPtrW(h: Hwnd, i: i32) -> isize;
            fn SetWindowLongPtrW(h: Hwnd, i: i32, v: isize) -> isize;
            fn SetFocus(h: Hwnd) -> Hwnd;
            fn SendMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
        }
        match m {
            0x0001 => { // WM_CREATE
                let cs = &*(lp as *const CreateStructEx);
                SetWindowLongPtrW(h, GWLP, cs.params as isize);
                0
            }
            0x0111 => { // WM_COMMAND
                let id = (wp & 0xFFFF) as i32;
                let code = ((wp >> 16) & 0xFFFF) as u16;
                if code == 0 {
                    if id == 8110 {
                        let e = GetDlgItem(h, 8101);
                        let mut buf = [0u16; 512];
                        let n = if e.is_null() { 0 } else { GetWindowTextW(e, buf.as_mut_ptr(), 512) };
                        let v = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
                        let p = GetWindowLongPtrW(h, GWLP) as *mut St;
                        if !p.is_null() { (*p).ok = true; }
                        RESULT.lock().unwrap().replace(Some(v));
                        DestroyWindow(h);
                    } else if id == 8111 {
                        // 取消：不设置 RESULT（保持 None，外面用 unwrap_or(None) 取）
                        RESULT.lock().unwrap().replace(None);
                        DestroyWindow(h);
                    }
                }
                0
            }
            0x0007 => { // WM_SETFOCUS
                let e = GetDlgItem(h, 8101);
                if !e.is_null() { SetFocus(e); }
                0
            }
            0x0010 => { // WM_CLOSE
                RESULT.lock().unwrap().replace(None);
                DestroyWindow(h); 0
            }
            0x0002 => { // WM_DESTROY
                PostQuitMessage(0); 0
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }

    let inst = GetModuleHandleW(std::ptr::null());
    let cls = w("DshEnvEditDlg");
    let wc = WndClassEx {
        style: 0, lpfn: Some(proc), cls_extra: 0, wnd_extra: 0,
        inst, icon: std::ptr::null_mut(), cursor: std::ptr::null_mut(),
        bg: (15 + 1) as *mut c_void, menu: std::ptr::null(),
        cls_name: cls.as_ptr(),
    };
    let _ = RegisterClassW(&wc as *const WndClassEx);

    RESULT.lock().unwrap().replace(None);
    let sw = GetSystemMetrics(0); let sh = GetSystemMetrics(1);
    let ww = 560; let hh = 230;
    let t = w(title);
    let h = CreateWindowExW(0, cls.as_ptr(), t.as_ptr(), 0x80C80000,
        (sw - ww) / 2, (sh - hh) / 2, ww, hh,
        std::ptr::null_mut(), std::ptr::null_mut(), inst, st as *mut c_void);
    if h.is_null() { drop(Box::from_raw(st)); return None; }

    // 建控件
    let font = {
        #[link(name = "gdi32")]
        extern "system" { fn CreateFontW(a: i32,b: i32,c_: i32,d: i32,e: i32,f: u32,g: u32,hh: u32,i: u32,j: u32,k: u32,l: u32,m: u32,n: *const u16) -> *mut c_void; }
        let face = w("Microsoft YaHei UI");
        CreateFontW(-15, 0, 0, 0, 400, 0, 0, 0, 134, 0, 0, 5, 0, face.as_ptr())
    };
    let mk = |cls: &str, txt: &str, style: u32, x: i32, y: i32, ww2: i32, hh2: i32, id: i32| -> Hwnd {
        let c = CreateWindowExW(0, w(cls).as_ptr(), w(txt).as_ptr(), style,
            x, y, ww2, hh2, h, id as *mut c_void, inst, std::ptr::null_mut());
        if !c.is_null() && !font.is_null() { SendMessageW(c, 0x0030, font as usize, 1); }
        c
    };
    mk("STATIC", prompt, 0x50000000, 20, 20, 520, 24, 0);
    mk("STATIC", &format!("当前值：{}", if current.is_empty() { "（未设置）" } else { current }), 0x50000000, 20, 48, 520, 24, 0);
    let ed = mk("EDIT", current, 0x50800080, 20, 80, 520, 30, IDC_EDIT);
    if !ed.is_null() {
        #[link(name = "user32")]
        extern "system" { fn SendMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> isize; }
        SendMessageW(ed, 0x00B1, 0, -1); // EM_SETSEL 全选
    }
    mk("BUTTON", "确定", 0x50010000, 340, 140, 100, 34, 8110);
    mk("BUTTON", "取消", 0x50000000, 450, 140, 100, 34, 8111);
    mk("STATIC", "留空 = 清除该变量", 0x50000000, 20, 145, 300, 24, 0);

    if !h.is_null() {
        EnableWindow(h, 1);
        ShowWindow(h, 5);
        UpdateWindow(h);
        let mut msg = MsgEx::default();
        loop {
            if IsWindow(h) == 0 { break; }
            let r = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if r <= 0 { break; }
            if IsDialogMessageW(h, &msg) == 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
        }
        // 清 WM_QUIT，防污染主循环
        let mut d = MsgEx::default();
        while PeekMessageW(&mut d, std::ptr::null_mut(), 0x0012, 0x0012, 1) != 0 {}
    }
    let _ = st;
    RESULT.lock().unwrap().take().unwrap_or(None)
}

/// 写用户级环境变量（HKCU\Environment）。
///
/// 用 setx 而不是直接改注册表：setx 是 Windows 官方工具，会自动处理
/// 类型（REG_SZ）和广播 WM_SETTINGCHANGE，让新开的程序立刻看到。
/// 注意 setx 有 1024 字符限制，且值里的引号要转义。
fn set_user_env(name: &str, value: &str) -> Result<String, String> {
    use std::process::Command;

    // 清空变量：setx 不支持删除，用空值（这会让变脸存在但为空，等效于未设置）
    // 【B13 修 bug】原来是 value.replace('"', "\"") —— 把双引号替换成双引号，等于什么都没做。
    // 本意是转义成 PowerShell 的双双引号（PowerShell 里双引号内转义用两个双引号）。
    // 不转义的话，值里含双引号会截断 setx 命令，导致设置失败或设错值。
    let escaped = value.replace('"', "\"\"");
    let script = format!("setx {} \"{}\" | Out-Null; if ($LASTEXITCODE -eq 0) {{ 'OK' }} else {{ 'FAIL:' + $LASTEXITCODE }}", name, escaped);
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("无法运行 setx：{}", e))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stdout.contains("OK") {
        Ok(format!("已设置 {} = {}", name, if value.is_empty() { "（空）" } else { value }))
    } else {
        Err(format!("setx 失败\nstdout: {}\nstderr: {}", stdout.trim(), stderr.trim()))
    }
}

/// 从 runtime/shell-state.json 读内核 URL。
///
/// 为什么需要：sidecar 在「已有实例」分支只输出 {"event":"reused"}，不带 url。
/// 那个地址由持有锁的实例写进状态文件，所以从这里能拿到。
pub fn read_url_from_shell_state() -> Option<String> {
    let p = project_root().join("runtime/shell-state.json");
    let s = std::fs::read_to_string(p).ok()?;
    let v: serde_json::Value = serde_json::from_str(&s).ok()?;
    v["url"].as_str()
        .filter(|u| !u.trim().is_empty())
        .map(|u| u.to_string())
}

/// 数「未完成任务」。读运行状态文件里的字段，读不到就返 0（不阻断操作）。
fn count_unfinished_turns() -> usize {
    let root = project_root();
    let p = root.join("runtime/shell-state.json");
    let Ok(s) = std::fs::read_to_string(&p) else { return 0; };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) else { return 0; };
    v["unfinishedTurns"].as_u64().unwrap_or(0) as usize
}

/// 日志超过 max_bytes 时，只保留末尾 keep_bytes，其余丢弃。
///
/// 为什么需要：调试后台常驻时日志会持续增长，没有上限就是资源泄漏。
/// 为什么保留尾部：排查问题时最新的记录才有价值，早期记录已被后来的覆盖。
pub fn trim_log_if_needed(p: &std::path::Path, max_bytes: u64, keep_bytes: u64) {
    use std::io::{Read, Seek, SeekFrom, Write};
    let Ok(meta) = std::fs::metadata(p) else { return };
    if meta.len() <= max_bytes { return; }

    let len = meta.len();
    let start = len.saturating_sub(keep_bytes);
    let Ok(mut f) = std::fs::File::open(p) else { return };
    if f.seek(SeekFrom::Start(start)).is_err() { return; }
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() { return; }
    drop(f);

    // 从中间截断可能切坏多字节字符：丢掉第一行残片
    let text = String::from_utf8_lossy(&buf).into_owned();
    let kept = match text.find('\n') {
        Some(i) => &text[i + 1..],
        None => text.as_str(),
    };

    let tmp = p.with_extension("log.tmp");
    if let Ok(mut w) = std::fs::File::create(&tmp) {
        let _ = w.write_all(b"[... \xe6\x97\xa5\xe5\xbf\x97\xe5\xb7\xb2\xe8\xa3\x81\xe5\x89\xaa\xef\xbc\x8c\xe4\xbb\x85\xe4\xbf\x9d\xe7\x95\x99\xe6\x9c\x80\xe8\xbf\x91\xe9\x83\xa8\xe5\x88\x86 ...]\n");
        let _ = w.write_all(kept.as_bytes());
        drop(w);
        let _ = std::fs::rename(&tmp, p);
    }
}

/// 走 OutputDebugStringW 的轻量调试输出（不碰文件系统，失败也不影响调用方）。
unsafe fn output_debug(msg: &str) {
    #[link(name = "kernel32")]
    extern "system" {
        fn OutputDebugStringW(s: *const u16);
    }
    let m = wide(msg);
    OutputDebugStringW(m.as_ptr());
}

/// 按当前选中页显示/隐藏各页控件。
///
/// TabControl 本身不含页面容器，切页 = 手动 ShowWindow 该页所有控件。
unsafe fn apply_tab_visibility(h: Hwnd, active: i32) {
    // 【修复】不用 GetDlgItem：它按"直接子窗口+控件ID"查找，
    // 一旦控件层级或 ID 记录有偏差就返回空，导致 `if !c.is_null()` 整段跳过，
    // 控件保持创建时的 WS_VISIBLE → 表现为"所有页的内容同时显示"。
    // 改用 EnumChildWindows 遍历所有后代，按 GetDlgCtrlID 匹配，范围更可靠。
    extern "system" fn enum_cb(child: Hwnd, lparam: isize) -> Bool {
        unsafe {
            let ctx = &mut *(lparam as *mut TabVisCtx);
            let id = GetDlgCtrlID(child);
            if let Some(page) = page_of_control(id) {
                let want = page == ctx.active;
                ShowWindow(child, if want { 5 } else { 0 });
                ctx.hit += 1;
            }
            1
        }
    }

    let mut ctx = TabVisCtx { active, hit: 0 };
    EnumChildWindows(h, Some(enum_cb), &mut ctx as *mut _ as isize);
    // 不再把每次切页都写日志：日志页每 2 秒刷新一次，这些记录会自己刷屏。
    let _ = ctx.hit;

    // 状态页的刷新按钮单独处理（它属于页 0）
    let btn = GetDlgItem(h, IDC_REFRESH);
    if !btn.is_null() { ShowWindow(btn, if active == TAB_STATUS { 5 } else { 0 }); }
}

/// 按窗口客户区尺寸重排所有控件（响应 WM_SIZE）。
///
/// 布局规则：TabControl 铺满（留 10px 边距），页内控件填满 Tab 的客户区，
/// 底部按钮行固定在窗口底部。这样最大化时内容跟着变大，不会挤在角落。
unsafe fn relayout(h: Hwnd, w: i32, ht: i32) {
    let margin = 10;
    let tab_w = w - margin * 2;
    let tab_h = ht - margin * 2;
    let tab = GetDlgItem(h, CHILD_TAB);
    if !tab.is_null() {
        SetWindowPos(tab, std::ptr::null_mut(), margin, margin, tab_w, tab_h, 0x14); // NOSIZE 去掉
    }

    // 页内控件区域：Tab 客户区减去标签头（约 26px）与其他边距
    let cx = margin + 12;
    let cy = margin + 34;
    let cw = tab_w - 24;
    // 底部留出按钮行高度
    let bottom_bar = 44;
    let ch = tab_h - 34 - bottom_bar;

    let place = |id: i32, x: i32, y: i32, width: i32, height: i32| {
        let c = GetDlgItem(h, id);
        if !c.is_null() { SetWindowPos(c, std::ptr::null_mut(), x, y, width, height, 0x14); }
    };

    // 页 0/1：EDIT 填满
    place(IDC_STATUS_EDIT, cx, cy, cw, ch);
    place(IDC_LOG_EDIT, cx, cy, cw, ch);

    // 页 2：扫描来源行 + 信息栏 + 列表 + 按钮行
    // 扫描来源行占 30px（两个预设 + 输入框 + 自定义按钮）
    // 扫描来源行：[扫描 ~/.dsh] [扫描项目数据] [输入框............] [浏览…] [自定义扫描]
    let scan_y = cy;
    const W_DEF: i32 = 104;   // "扫描 ~/.dsh"
    const W_PRJ: i32 = 112;   // "扫描项目数据"
    const W_BRW: i32 = 72;    // "浏览…"
    const W_CUS: i32 = 100;   // "自定义扫描"
    const GAP: i32 = 6;
    let fixed = W_DEF + W_PRJ + W_BRW + W_CUS + GAP * 4;
    let edit_w = (cw - fixed).max(120);
    place(IDC_WS_SCAN_DEFAULT, cx, scan_y, W_DEF, 26);
    place(IDC_WS_SCAN_PROJECT, cx + W_DEF + GAP, scan_y, W_PRJ, 26);
    let ex = cx + W_DEF + GAP + W_PRJ + GAP;
    place(IDC_WS_SCAN_EDIT, ex, scan_y, edit_w, 26);
    place(IDC_WS_SCAN_BROWSE, ex + edit_w + GAP, scan_y, W_BRW, 26);
    place(IDC_WS_SCAN_CUSTOM, ex + edit_w + GAP + W_BRW + GAP, scan_y, W_CUS, 26);

    // 信息栏下移，列表相应缩短
    place(CHILD_WS_INFO, cx, cy + 32, cw, 22);
    place(IDC_WS_LIST, cx, cy + 58, cw, ch - 58 - 40);
    let by = cy + ch - 34;
    // 【A6-2b】按钮宽度按内容分配，不再等宽。
    // 原因：等宽时「在 workspaces/ 下建选中工作区」需要约 215px，
    // 而 780 宽窗口下等分只有 174px → 文字被截断成「在 workspaces/ 下建选...」。
    // 权重分配：两个重建按钮吃大头（它们文案最长），扫描/全选较短。
    //   重建(原位置) ≈ 170px  重建(便携) ≈ 215px  重新扫描 ≈ 110px  全选/取消 ≈ 100px
    let gap = 8;
    // 【修截断】按中文字数 × 14px + 内边距 24px 估算，宁宽勿窄。
    //   "按原位置重建选中工作区" = 11 字 → 154 + 24 = 178（原来 172 不够）
    //   "在 workspaces/ 下建选中工作区" = 约 15 个字符宽 → 234 + 24 = 258（原来 218 不够）
    //   "重新扫描" = 4 字 → 56 + 24 = 80
    //   "全选" / "取消全选" = 2-4 字 → 80
    let w_rebuild_orig = 186;
    let w_rebuild_port = 266;
    let w_rescan = 96;
    let w_select = 92;
    // 窗口很窄时按比例压缩，避免按钮跑出边界
    let need = w_rebuild_orig + w_rebuild_port + w_rescan + w_select + gap * 3;
    let (b1, b2, b3, b4) = if need <= cw {
        (w_rebuild_orig, w_rebuild_port, w_rescan, w_select)
    } else {
        // 等比压缩（保留最小 70px，否则文字完全看不见）
        let k = cw as f64 / need as f64;
        let f = |v: i32| ((v as f64 * k) as i32).max(70);
        (f(w_rebuild_orig), f(w_rebuild_port), f(w_rescan), f(w_select))
    };
    let mut bx = cx;
    place(IDC_WS_REBUILD_ORIG, bx, by, b1, 30); bx += b1 + gap;
    place(IDC_WS_REBUILD_PORT, bx, by, b2, 30); bx += b2 + gap;
    place(IDC_WS_RESCAN, bx, by, b3, 30); bx += b3 + gap;
    place(IDC_WS_SELECT_ALL, bx, by, b4, 30);

    // 页 3：说明 + 两个按钮 + 输出区
    place(CHILD_STATE, cx, cy, cw, 44);
    // 6 个按钮两行；按比例分宽度，三列均分
    let col_w = (cw - 2 * 12) / 3;
    let y1 = cy + 56;
    let y2 = cy + 96;
    place(IDC_ACT_RESTART, cx, y1, col_w, 32);
    place(IDC_ACT_UPDATE, cx + col_w + 12, y1, col_w, 32);
    place(IDC_ACT_DSHCMD, cx + (col_w + 12) * 2, y1, col_w, 32);
    place(IDC_ACT_OPENUI, cx, y2, col_w, 32);
    place(IDC_ACT_ENV, cx + col_w + 12, y2, col_w, 32);
    // 【A13/A12】第 3 行：两个清理操作并排
    let y3 = cy + 136;
    place(IDC_ACT_CLEAN, cx, y3, col_w, 32);
    place(IDC_ACT_PRUNE, cx + col_w + 12, y3, col_w, 32);
    place(IDC_ACT_HEALTH, cx + (col_w + 12) * 2, y3, col_w, 32);
    // 【P1】第 4 行：检查程序更新 + 关闭调试后台（并排，省一行）
    // 【修重叠】原来 CLOSE_SELF 只在创建时给了初始坐标、从没进过 relayout，
    //   窗口一缩放它就停在原地，边框从「检查程序更新」下面露出来（用户截图发现）。
    let y4 = cy + 176;
    place(IDC_ACT_SELF_UPDATE, cx, y4, col_w, 32);
    place(IDC_ACT_CLOSE_SELF, cx + col_w + 12, y4, col_w, 32);
    place(IDC_ACT_MIGRATE, cx + (col_w + 12) * 2, y4, col_w, 32);
    // 【C4】第 5 行：会话修复
    let y5 = cy + 216;
    place(IDC_ACT_REPAIR, cx, y5, col_w, 32);
    // 【A15】第 5 行第 2 列：内核清理
    place(IDC_ACT_KERNEL_CLEAN, cx + col_w + 12, y5, col_w, 32);
    // 输出区填满剩余高度
    let out_y = y5 + 40;
    let out_h = (cy + ch - out_y - 8).max(100);
    place(IDC_ACT_OUTPUT, cx, out_y, cw, out_h);

    // 状态页的刷新按钮，贴在底部按钮行左侧
    place(IDC_REFRESH, cx, cy + ch + 6, 100, 30);
}

/// 控件 → 所属标签页的映射。返回 None 表示该控件不属于任何页（如 TabControl 本身）。
fn page_of_control(id: i32) -> Option<i32> {
    match id {
        IDC_STATUS_EDIT => Some(TAB_STATUS),
        IDC_LOG_EDIT => Some(TAB_LOGS),
        CHILD_WS_INFO | IDC_WS_LIST | IDC_WS_REBUILD_ORIG | IDC_WS_REBUILD_PORT
        | IDC_WS_RESCAN | IDC_WS_SELECT_ALL
        // 【修串台】扫描来源那几个控件也必须登记，否则切页时不隐藏
        | IDC_WS_SCAN_DEFAULT | IDC_WS_SCAN_PROJECT | IDC_WS_SCAN_EDIT
        | IDC_WS_SCAN_CUSTOM | IDC_WS_SCAN_BROWSE => Some(TAB_WORKSPACE),
        CHILD_STATE | IDC_ACT_RESTART | IDC_ACT_OUTPUT
        | IDC_ACT_UPDATE | IDC_ACT_DSHCMD | IDC_ACT_OPENUI | IDC_ACT_ENV
        | IDC_ACT_CLEAN | IDC_ACT_PRUNE | IDC_ACT_HEALTH
        | IDC_ACT_CLOSE_SELF | IDC_ACT_SELF_UPDATE | IDC_ACT_MIGRATE | IDC_ACT_REPAIR
        | IDC_ACT_KERNEL_CLEAN => Some(TAB_ACTIONS),
        _ => None,
    }
}

/// apply_tab_visibility 的遍历上下文
struct TabVisCtx {
    active: i32,
    hit: i32,
}

/// 按当前 DPI 创建 UI 字体（Microsoft YaHei UI，96 DPI 下 15px）。
///
/// 不用 DEFAULT_GUI_FONT：那是位图字体，高 DPI 下被拉伸会模糊。
/// 显式创建矢量字体并乘缩放系数，任何 DPI 下都清晰。
unsafe fn create_ui_font() -> *mut c_void {
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateFontW(
            h: i32, w: i32, esc: i32, orient: i32, weight: i32,
            italic: u32, underline: u32, strike: u32, charset: u32,
            out_prec: u32, clip_prec: u32, quality: u32, pitch: u32,
            face: *const u16,
        ) -> *mut c_void;
    }
    let face = wide("Microsoft YaHei UI");
    // 15px 设计值 × DPI 缩放 → 150% 屏上是 23px
    CreateFontW(-15, 0, 0, 0, 400, 0, 0, 0, 134, 0, 0, 5, 0, face.as_ptr())
}

/// 同步刷新（仅用于已经有文本、无需重新采集的场合）
fn set_status(state_hwnd: Hwnd, text: &str) {
    if state_hwnd.is_null() { return; }
    let t = wide(text);
    unsafe { SetWindowTextW(state_hwnd, t.as_ptr()); }
}

extern "system" fn wnd_proc(h: Hwnd, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        match msg {
            WM_CREATE => {
                let inst = GetModuleHandleW(std::ptr::null());
                // 【A6-5】不用系统默认字体（DEFAULT_GUI_FONT 是位图字体，
                // 高分屏下会模糊）。改为按当前 DPI 创建 Microsoft YaHei UI，
                // 字号 15px（逻辑像素，系统按 DPI 自动缩放）。
                let font = create_ui_font();
                let _ = GetStockObject(DEFAULT_GUI_FONT); // 保留引用避免未使用告警
                let static_cls = wide("STATIC");

                // ===== 标签页容器（四类功能分页，各自独立布局）=====
                let tab_cls = wide(WC_TABCONTROL);
                let empty_t = wide("");
                let tab = CreateWindowExW(
                    0, tab_cls.as_ptr(), empty_t.as_ptr(),
                    WS_CHILD | WS_VISIBLE,
                    10, 10, 745, 700, h, CHILD_TAB as Hmenu, inst, std::ptr::null_mut(),
                );
                if !tab.is_null() {
                    SendMessageW(tab, WM_SETFONT, font as usize, 1);
                    // 标题字符串必须活到 SendMessage 完成之后：
                    // 放进 Vec 统一持有，避免循环内临时值被提前释放。
                    let mut title_bufs: Vec<Vec<u16>> = TAB_TITLES.iter().map(|t| wide(t)).collect();
                    for (i, buf) in title_bufs.iter_mut().enumerate() {
                        let mut item = TcItemW {
                            mask: TCIF_TEXT,
                            dw_state: 0, dw_state_mask: 0, _pad: 0,
                            psz_text: buf.as_ptr(),
                            cch_text: (buf.len() as i32) - 1,
                            i_image: 0, l_param: 0,
                        };
                        SendMessageW(tab, TCM_INSERTITEMW, i, &mut item as *mut _ as isize);
                    }
                }

                // ===== 页 0：状态（用 EDIT 只读，可滚动）=====
                // 原来是 STATIC，不会滚动 —— 内容一多就溢出，把下面的区域顶出窗口
                // （实测：20 行状态文本让工作区列表完全看不见）。
                let edit_cls = wide("EDIT");
                let st = CreateWindowExW(
                    WS_EX_CLIENTEDGE, edit_cls.as_ptr(), wide("正在读取状态…").as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL,
                    22, 46, 715, 580, h, IDC_STATUS_EDIT as Hmenu, inst, std::ptr::null_mut(),
                );
                if !st.is_null() { SendMessageW(st, WM_SETFONT, font as usize, 1); }

                // ===== 页 1：日志（可滚动、只读、可选中复制）=====
                let log = CreateWindowExW(
                    WS_EX_CLIENTEDGE, edit_cls.as_ptr(), wide("正在读取日志…").as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL,
                    22, 46, 715, 580, h, IDC_LOG_EDIT as Hmenu, inst, std::ptr::null_mut(),
                );
                if !log.is_null() { SendMessageW(log, WM_SETFONT, font as usize, 1); }

                let btn_cls = wide("BUTTON");
                let btn = CreateWindowExW(
                    0, btn_cls.as_ptr(), wide("刷新").as_ptr(),
                    WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
                    22, 636, 100, 30, h, IDC_REFRESH as Hmenu, inst, std::ptr::null_mut(),
                );
                if !btn.is_null() { SendMessageW(btn, WM_SETFONT, font as usize, 1); }

                // ===== 阶段 2：工作区检查区 =====
                let info = CreateWindowExW(
                    0, static_cls.as_ptr(), wide("工作区检查：正在后台扫描…").as_ptr(),
                    WS_CHILD | WS_VISIBLE | SS_LEFT,
                    16, 386, 730, 22, h, CHILD_WS_INFO as Hmenu, inst, std::ptr::null_mut(),
                );
                if !info.is_null() { SendMessageW(info, WM_SETFONT, font as usize, 1); }

                // 【多目录扫描】扫描来源一行：两个预设 + 输入框 + 自定义扫描
                // 位置在信息栏上方；具体坐标由 relayout 统一安排
                for (id, label) in [
                    (IDC_WS_SCAN_DEFAULT, "扫描 ~/.dsh"),
                    (IDC_WS_SCAN_PROJECT, "扫描项目数据"),
                ] {
                    let b = CreateWindowExW(
                        0, btn_cls.as_ptr(), wide(label).as_ptr(),
                        WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
                        16, 360, 110, 26, h, id as Hmenu, inst, std::ptr::null_mut(),
                    );
                    if !b.is_null() { SendMessageW(b, WM_SETFONT, font as usize, 1); }
                }

                let scan_edit = CreateWindowExW(
                    WS_EX_CLIENTEDGE, wide("EDIT").as_ptr(), wide("").as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | 0x0080, // ES_AUTOHSCROLL
                    250, 360, 300, 26, h, IDC_WS_SCAN_EDIT as Hmenu, inst, std::ptr::null_mut(),
                );
                if !scan_edit.is_null() { SendMessageW(scan_edit, WM_SETFONT, font as usize, 1); }

                let scan_btn = CreateWindowExW(
                    0, btn_cls.as_ptr(), wide("自定义扫描").as_ptr(),
                    WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
                    560, 360, 110, 26, h, IDC_WS_SCAN_CUSTOM as Hmenu, inst, std::ptr::null_mut(),
                );
                if !scan_btn.is_null() { SendMessageW(scan_btn, WM_SETFONT, font as usize, 1); }

                // 浏览：调系统选目录对话框，选完把路径填进输入框
                let browse_btn = CreateWindowExW(
                    0, btn_cls.as_ptr(), wide("浏览…").as_ptr(),
                    WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
                    676, 360, 74, 26, h, IDC_WS_SCAN_BROWSE as Hmenu, inst, std::ptr::null_mut(),
                );
                if !browse_btn.is_null() { SendMessageW(browse_btn, WM_SETFONT, font as usize, 1); }

                let lv_cls = wide(COMMCTRL_CLASS);
                let list = CreateWindowExW(
                    WS_EX_CLIENTEDGE, lv_cls.as_ptr(), wide("").as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | LVS_REPORT | LVS_SHOWSELALWAYS,
                    16, 410, 730, 210, h, IDC_WS_LIST as Hmenu, inst, std::ptr::null_mut(),
                );
                if !list.is_null() {
                    SendMessageW(list, WM_SETFONT, font as usize, 1);
                    lvInitColumns(list);
                }

                let mut bx = 16;
                for (id, label) in [
                    // 【文案与宽度】用户指定的完整文案较长，不能用等宽按钮（会截断）。
                    // 改成按内容分配宽度，见下方 relayout 的 w[] 数组。
                    (IDC_WS_REBUILD_ORIG, "按原位置重建选中工作区"),
                    (IDC_WS_REBUILD_PORT, "在 workspaces/ 下建选中工作区"),
                    (IDC_WS_RESCAN, "重新扫描"),
                    (IDC_WS_SELECT_ALL, "全选"),
                ] {
                    let b = CreateWindowExW(
                        0, btn_cls.as_ptr(), wide(label).as_ptr(),
                        WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON,
                        bx, 630, 175, 30, h, id as Hmenu, inst, std::ptr::null_mut(),
                    );
                    if !b.is_null() { SendMessageW(b, WM_SETFONT, font as usize, 1); }
                    bx += 182;
                }

                // ===== 页 3：操作（A6-6b：6 项操作）=====
                let act_tip = CreateWindowExW(
                    0, static_cls.as_ptr(),
                    wide("内核与界面操作。危险操作（重启内核 / 改环境变量）需要输入关键词确认；其余直接执行。").as_ptr(),
                    WS_CHILD | WS_VISIBLE | SS_LEFT,
                    22, 46, 715, 44, h, CHILD_STATE as Hmenu, inst, std::ptr::null_mut(),
                );
                if !act_tip.is_null() { SendMessageW(act_tip, WM_SETFONT, font as usize, 1); }

                // 6 个按钮分两行（一行挤 6 个会截断，A6-2b 踩过）：
                //   第 1 行内核：重连 / 重启 / 检查更新
                //   第 2 行界面与配置：管理 dsh 命令 / 打开界面 / 环境变量
                let mk_act_btn = |label: &str, id: i32, x: i32, y: i32, w: i32| {
                    let c = CreateWindowExW(
                        0, btn_cls.as_ptr(), wide(label).as_ptr(),
                        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
                        x, y, w, 32, h, id as Hmenu, inst, std::ptr::null_mut(),
                    );
                    if !c.is_null() { SendMessageW(c, WM_SETFONT, font as usize, 1); }
                };
                mk_act_btn("重启内核（会中断）", IDC_ACT_RESTART, 22, 100, 220);
                mk_act_btn("检查内核更新", IDC_ACT_UPDATE, 254, 100, 220);
                mk_act_btn("管理 dsh 命令", IDC_ACT_DSHCMD, 486, 100, 180);
                mk_act_btn("打开 / 切回界面", IDC_ACT_OPENUI, 22, 142, 220);
                mk_act_btn("环境变量编辑", IDC_ACT_ENV, 254, 142, 220);
                // 【A13】第 3 行：清理运行时垃圾
                mk_act_btn("清理运行时垃圾", IDC_ACT_CLEAN, 22, 184, 220);
                mk_act_btn("清理空会话", IDC_ACT_PRUNE, 254, 184, 220);
                mk_act_btn("立即体检", IDC_ACT_HEALTH, 486, 184, 180);
                mk_act_btn("关闭调试后台", IDC_ACT_CLOSE_SELF, 254, 268, 220);
                // 【审核修复】原来写 y=176，与第 3 行（184..216）重叠；
                // relayout 只在 WM_SIZE 时跑，初始位置就是用户看到的样子。改到第 5 行 y=268。
                mk_act_btn("检查程序更新", IDC_ACT_SELF_UPDATE, 22, 268, 220);
                // 【C3】一键便携化：把别的 DSH 数据目录合并进本项目 data/
                mk_act_btn("一键便携化…", IDC_ACT_MIGRATE, 486, 268, 180);
                // 【C4】会话日志修复
                mk_act_btn("修复会话日志…", IDC_ACT_REPAIR, 22, 308, 220);
                // 【A15】内核清理：列出 kernels/ 下各版本，勾选后删除
                mk_act_btn("内核清理…", IDC_ACT_KERNEL_CLEAN, 254, 308, 220);

                // 操作结果显示区（可滚动，因为 sidecar 输出可能很长）
                let act_out = CreateWindowExW(
                    WS_EX_CLIENTEDGE, edit_cls.as_ptr(), wide("").as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL,
                    22, 228, 715, 400, h, IDC_ACT_OUTPUT as Hmenu, inst, std::ptr::null_mut(),
                );
                if !act_out.is_null() { SendMessageW(act_out, WM_SETFONT, font as usize, 1); }

                // 【关键修复】所有控件创建完后，立刻应用初始页可见性。
                // 之前只写了个 WM_APP_TAB_INIT 分支却忘了投递消息，
                // 导致 apply_tab_visibility 从未执行 → 所有页控件保持 WS_VISIBLE，
                // 表现为"状态/日志/工作区/操作全堆在一起、按钮常驻"。
                // 【测试钩子】初始页由 --tab= 决定，默认状态页。
                let init_tab = INITIAL_TAB.load(std::sync::atomic::Ordering::Relaxed);
                apply_tab_visibility(h, init_tab);
                // Tab 控件的选中项也要同步，否则界面上高亮的还是第 1 个
                let tab = GetDlgItem(h, CHILD_TAB);
                if !tab.is_null() {
                    SendMessageW(tab, TCM_SETCURSEL, init_tab as usize, 0);
                }
                UI_READY.store(true, std::sync::atomic::Ordering::Relaxed);

                // 【修 N1】不在 WM_CREATE 里同步跑 PowerShell，只投递消息就返回。
                PostMessageW(h, WM_APP_READY, 0, 0);
                PostMessageW(h, WM_APP_WS_START, 0, 0);

                // 启动日志定时刷新（2 秒一次）。只在日志页可见时干活，其它页空转。
                SetTimer(h, TIMER_LOG_REFRESH, LOG_REFRESH_MS, None);
                0
            }
            WM_APP_TAB_INIT => {
                // 控件树已就绪：先切到初始页，再打开"可响应切页"的开关。
                let init_tab = INITIAL_TAB.load(std::sync::atomic::Ordering::Relaxed);
                apply_tab_visibility(h, init_tab);
                let tab = GetDlgItem(h, CHILD_TAB);
                if !tab.is_null() {
                    SendMessageW(tab, TCM_SETCURSEL, init_tab as usize, 0);
                }
                UI_READY.store(true, std::sync::atomic::Ordering::Relaxed);
                0
            }

            WM_NOTIFY => {
                // 标签页切换。用 NmHdr 结构体按 C 布局读取，不用裸指针偏移。
                // 初始化完成前一律忽略：WM_CREATE 期间插入标签也会触发本通知。
                if l != 0 && UI_READY.load(std::sync::atomic::Ordering::Relaxed) {
                    let hdr = &*(l as *const NmHdr);
                    // 【不依赖 code 常量】只判断"通知来自 TabControl"，然后直接查当前选中页。
                    // 原因：TCN_SELCHANGE 的确切值在不同 SDK 头文件里换算容易出错
                    //（实测收到 0xFFFFFFFE，与我算的 0xFFFFFD75 / 0xFFFFFF9B 都不符）。
                    // Tab 的通知本来就只有那么几种，一律按"可能切页了"处理最稳。
                    if hdr.id_from as i32 == CHILD_TAB {
                        // 【关键】不能在这里直接查 TCM_GETCURSEL。
                        // 实测 TabControl 点击时先发 NM_CLICK(-2)，那一刻选中页**还没更新**，
                        // 直接读会拿到旧索引 → 表现为"点工作区却跳回状态页"。
                        // 投递一条消息，等这轮处理完再查，那时选择已生效。
                        PostMessageW(h, WM_APP_TAB_SYNC, 0, 0);
                    }
                    // 【A6-2b】工作区列表选中变化 → 刷新按钮可用态与「全选/取消」文案。
                    // LVN_ITEMCHANGED = LVN_FIRST(-100) - 1 = -101。
                    // 同样不在通知里直接改控件（会与 ListView 内部处理打架），延后做。
                    else if hdr.id_from as i32 == IDC_WS_LIST {
                        PostMessageW(h, WM_APP_WS_SELCHANGED, 0, 0);
                    }
                }
                0
            }
            WM_APP_UPDATE_ASK => {
                // 【补】检查到新版本 → 在 UI 线程弹二级确认（是/否），确认后安装。
                // 为什么必须回 UI 线程：MessageBox 是模态的，在后台线程弹会绑不到父窗口，
                // 且可能与主消息循环争抢（confirm.rs 那次 PostQuitMessage 崩溃就是同类问题）。
                let pending = WS_PENDING_UPDATE.lock().unwrap().take();
                if let Some((_hv, target, ask)) = pending {
                    let go = ask_yes_no("安装内核更新", &ask);
                    if go {
                        set_act_output(h, &format!("正在安装内核 {} …\n下载依赖可能需要几分钟，请稍候。\n", target));
                        let hwnd_val = h as usize;
                        std::thread::spawn(move || {
                            let r = match crate::install_kernel_version(&target) {
                                Ok(ok) => format!("✅ 安装完成\n\n{}", ok),
                                Err(e) => format!("❌ 安装失败\n\n{}", e),
                            };
                            ACT_RESULT.lock().unwrap().replace((hwnd_val, r));
                            PostMessageW(hwnd_val as Hwnd, WM_APP_ACT_DONE, 0, 0);
                        });
                    } else {
                        set_act_output(h, "已取消安装。");
                    }
                }
                0
            }
            WM_APP_REPAIR_ASK => {
                // 【C4-ocr 修复】会话日志扫描完成 → 在 UI 线程弹关键词确认。
                // 为什么不能在后台线程弹：confirm 是模态对话框，后台线程弹绑不到父窗口、
                // 抢不到前台焦点，窗口还能被继续点（WM_APP_UPDATE_ASK 旁的注释已写明这条铁律）。
                let pending = WS_PENDING_REPAIR.lock().unwrap().take();
                if let Some((_hv, scan_text, repairable)) = pending {
                    set_act_output(h, &scan_text);
                    if repairable > 0 {
                        let ok = ask_keyword_confirm(
                            &format!(
                                "将修复 {} 个损坏的会话日志。\n\n\
                                 · 修复 seq 撞车/撕裂尾记录/llm-retry 语义\n\
                                 · 修复前自动备份到 _bak/session-repair/\n\
                                 · 不可修的（真缺行等）会原样跳过，不猜\n\n\
                                 请输入 REPAIR 确认。",
                                repairable
                            ),
                            "REPAIR",
                        );
                        if !ok {
                            set_act_output(
                                h,
                                &format!("{}\n已取消修复（仅扫描，未改任何文件）。", scan_text),
                            );
                        } else {
                            set_act_output(h, &format!("{}\n正在修复…\n", scan_text));
                            let hwnd_val = h as usize;
                            std::thread::spawn(move || {
                                let r = match crate::ops_maint::run_repair_sessions(false) {
                                    Ok(done) => {
                                        let bak = done["backupDir"].as_str().unwrap_or("");
                                        // 本次修复数 = repairable/repaired（clean 含原本就正常的）
                                        let repaired = done["repairable"].as_u64().unwrap_or(0);
                                        let still = done["failed"].as_u64().unwrap_or(0);
                                        format!(
                                            "✅ 修复完成：{} 个会话已处理，{} 个无法修复（需人工处理）\n备份目录：{}\n\n请重启 DSH 后重新打开会话。",
                                            repaired, still, bak
                                        )
                                    }
                                    Err(e) => format!("❌ 修复失败：{}", e),
                                };
                                ACT_RESULT.lock().unwrap().replace((hwnd_val, r));
                                PostMessageW(hwnd_val as Hwnd, WM_APP_ACT_DONE, 0, 0);
                            });
                        }
                    }
                }
                0
            }
            WM_APP_ACT_DONE => {
                // 【A6-6】内核操作完成：把结果写进输出区
                if let Some((_hv, text)) = ACT_RESULT.lock().unwrap().take() {
                    set_act_output(h, &text);
                }
                0
            }
            WM_APP_WS_SELCHANGED => {
                // 列表选中变化后刷新按钮状态（全选/取消切换、重建按钮启停）
                refresh_ws_button_states(h);
                0
            }
            WM_APP_TAB_SYNC => {
                // 延后同步：此时 TabControl 的选中页已经更新
                let tab = GetDlgItem(h, CHILD_TAB);
                let sel = SendMessageW(tab, TCM_GETCURSEL, 0, 0) as i32;
                if sel >= 0 {
                    apply_tab_visibility(h, sel);
                    // 切页日志已移除：日志页会显示它，造成自我刷屏
                }
                0
            }
            WM_APP_READY => {
                // 后台线程采集 → 完成后 PostMessageW(h, WM_APP_READY_DONE)
                let hwnd_val = h as usize;
                std::thread::spawn(move || {
                    let text = render_status();
                    let logtext = render_log_text();
                    // 把结果暂存到全局，再由 UI 线程取（跨线程不能直接 SetWindowTextW 更安全走消息）
                    if let Ok(mut slot) = RESULT.lock() {
                        *slot = Some((hwnd_val, text, logtext));
                    }
                    PostMessageW(hwnd_val as Hwnd, WM_APP_READY_DONE, 0, 0);
                });
                0
            }
            WM_APP_READY_DONE => {
                if let Ok(mut slot) = RESULT.lock() {
                    if let Some((_hv, text, logtext)) = slot.take() {
                        set_status(GetDlgItem(h, IDC_STATUS_EDIT), &text);
                        let lh = GetDlgItem(h, IDC_LOG_EDIT);
                        if !lh.is_null() {
                            let t = wide(&logtext);
                            SetWindowTextW(lh, t.as_ptr());
                        }
                    }
                }
                0
            }
            WM_APP_WS_START => {
                // 扫描开始：先锁住会改文件的按钮，扫完再放开
                set_ws_buttons_enabled(h, false);
                set_status(GetDlgItem(h, CHILD_WS_INFO), "扫描中…（文件操作已暂时锁定）");

                // 工作区扫描：后台线程读配置 + 判断，算完回到 UI 线程填列表。
                // 与状态区同样的模式：不在 WM_CREATE 里同步做，避免拖慢首帧。
                let hwnd_val = h as usize;
                std::thread::spawn(move || {
                    let res = scan_workspaces_blocking();
                    if let Ok(mut slot) = WS_RESULT.lock() {
                        *slot = Some((hwnd_val, res));
                    }
                    PostMessageW(hwnd_val as Hwnd, WM_APP_WS_RESULT, 0, 0);
                });
                0
            }
            WM_APP_WS_RESULT => {
                if let Ok(mut slot) = WS_RESULT.lock() {
                    if let Some((_hv, res)) = slot.take() {
                        let list = GetDlgItem(h, IDC_WS_LIST);
                        lvFillFromCheck(list, &res);

                        // 【只读锁】按扫描来源设置：外部目录一律只读
                        WS_READ_ONLY.store(!res.writable, std::sync::atomic::Ordering::Relaxed);
                        if let Ok(mut last) = WS_LAST_SCAN.lock() {
                            *last = Some(res.scanned_home.clone());
                        }

                        let info = if let Some(reason) = &res.skip_reason {
                            format!("无法检查：{}", reason)
                        } else {
                            // 显示扫描来源 + 只读标记 + 工作区/会话统计
                            let mode = if res.writable { "" } else { "【只读】" };
                            let mut s = format!(
                                "扫描来源：{}{}　|　工作区 {} 个",
                                res.scanned_home, mode, res.total
                            );
                            if res.session_total > 0 {
                                s.push_str(&format!("　|　会话 {} 个", res.session_total));
                            }
                            if !res.broken.is_empty() {
                                s.push_str(&format!("　|　路径失效 {}", res.broken.len()));
                            }
                            if res.session_orphan > 0 {
                                s.push_str(&format!("　|　未分组 {}", res.session_orphan));
                            }
                            if res.session_corrupt > 0 {
                                s.push_str(&format!("　|　损坏 {}", res.session_corrupt));
                            }
                            // 【归属诊断】只读：会话 header 的 cwd 与 workspace.json 登记不一致
                            if !res.owner_issues.is_empty() {
                                s.push_str(&format!("　|　归属异常 {}", res.owner_issues.len()));
                            }
                            s
                        };
                        set_status(GetDlgItem(h, CHILD_WS_INFO), &info);
                    }
                }
                // 扫描结束：恢复按钮（refresh 内部会再检查只读标记）
                set_ws_buttons_enabled(h, true);
                0
            }
            WM_COMMAND => {
                let id = (w & 0xFFFF) as i32;
                let code = ((w >> 16) & 0xFFFF) as u16;
                if code == BN_CLICKED {
                    match id {
                        IDC_REFRESH => {
                            set_status(GetDlgItem(h, IDC_STATUS_EDIT), "正在读取状态…（后台采集中）");
                            PostMessageW(h, WM_APP_READY, 0, 0);
                        }
                        IDC_ACT_RESTART => {
                            // 【A6-6】重启内核：危险操作 → 三级确认（必须输入 RESTART）。
                            // 先查未完成任务数，作为二次确认框里的补充信息。
                            let unfinished = count_unfinished_turns();
                            let body = if unfinished > 0 {
                                format!(
                                    "还有 {} 个任务没有跑完，重启内核会中断它们（已完成的部分已保存）。\n\n重启后需要重新打开 DSH 窗口。",
                                    unfinished
                                )
                            } else {
                                "当前没有运行中的任务。\n\n重启会把内核进程停掉再起，期间页面会短暂不可用。".to_string()
                            };
                            let res = crate::confirm::confirm(h, crate::confirm::ConfirmSpec {
                                title: "确认重启内核".to_string(),
                                body,
                                keyword: Some("RESTART".to_string()),
                            });
                            if res != crate::confirm::ConfirmResult::Ok {
                                set_act_output(h, "已取消重启内核。");
                                return 0;
                            }
                            set_act_output(h, "正在重启内核…（会中断运行中的任务）");
                            let hwnd_val = h as usize;
                            std::thread::spawn(move || {
                                let r = run_sidecar_and_get_url(true);
                                ACT_RESULT.lock().unwrap().replace((hwnd_val, r));
                                PostMessageW(hwnd_val as Hwnd, WM_APP_ACT_DONE, 0, 0);
                            });
                        }
                        IDC_ACT_UPDATE => {
                            // 【补】检查内核更新 —— 与托盘能力一致：查完能选安装。
                            // 先前只显示不装（用户指出后台和托盘不该不一样）。
                            // 后台线程联网查；有新版本则投递消息回 UI 线程做确认弹窗。
                            set_act_output(h, "正在检查内核更新…（联网查询各通道版本）");
                            let hwnd_val = h as usize;
                            std::thread::spawn(move || {
                                let r = check_kernel_update();
                                ACT_RESULT.lock().unwrap().replace((hwnd_val, r.clone()));
                                PostMessageW(hwnd_val as Hwnd, WM_APP_ACT_DONE, 0, 0);

                                if let Some(target) = crate::parse_new_version_from_msg(&r) {
                                    let ask = format!(
                                        "检测到内核新版本 {}。\n\n现在安装吗？\n\n安装位置：环境变量指定目录优先，否则 <程序目录>/kernels/\n安装过程会下载依赖，可能需要几分钟；安装期间原有内核不受影响。",
                                        target
                                    );
                                    WS_PENDING_UPDATE.lock().unwrap().replace((hwnd_val, target, ask));
                                    PostMessageW(hwnd_val as Hwnd, WM_APP_UPDATE_ASK, 0, 0);
                                }
                            });
                        }
                        IDC_ACT_DSHCMD => {
                            // 【A6-8】管理 dsh 命令：调官方 command-manager.js，
                            // 弹专门对话框（路径 + 冲突提示 + 按状态显示的按钮）。
                            //
                            // 分工：对话框只收集「用户想做什么」，
                            // 真正的 PATH 改动在这里经二级确认后执行（不可逆操作要留确认点）。
                            //
                            // 【D1 触发点 1】打开前先查死链：程序目录被搬走后，
                            // PATH 里那条登记会指向不存在的目录。提醒用户移除，但不自动改。
                            // 没装过的人不受影响（check_dsh_command_deadlink 内部静默返回 None）。
                            handle_deadlink_before_dshcmd(h);
                            match crate::ops_maint::inspect_dsh_command() {
                                Ok(st) => {
                                    let choice = crate::dshcmd::show(h, st);
                                    match choice {
                                        crate::dshcmd::Chosen::None => {
                                            set_act_output(h, "已关闭，未做改动。");
                                        }
                                        crate::dshcmd::Chosen::Install => {
                                            let ok = ask_yes_no(
                                                "确认安装 dsh 命令",
                                                "将把本项目的命令目录插到用户级 PATH 最前面。\n\n\
                                                 · 终端里敲 dsh 将使用本项目内核\n\
                                                 · 官方桌面端本身不受影响（它不走 PATH）\n\
                                                 · 官方安装的 dsh 文件不会被改动，只是优先级降低\n\
                                                 · 随时可点「移除」恢复原状\n\n\
                                                 继续吗？",
                                            );
                                            if !ok {
                                                set_act_output(h, "已取消安装。");
                                                return 0;
                                            }
                                            set_act_output(h, "正在安装…");
                                            match crate::ops_maint::run_manager_op("install") {
                                                Ok(s) => set_act_output(h, &format!("✅ 安装完成\n\n{}", s)),
                                                Err(e) => set_act_output(h, &format!("❌ 安装失败\n\n{}", e)),
                                            }
                                        }
                                        crate::dshcmd::Chosen::Remove => {
                                            let ok = ask_yes_no(
                                                "确认移除 dsh 命令",
                                                "将把本项目加到 PATH 的那一条登记移除，恢复原状。\n\n\
                                                 其他 dsh 安装不受影响。\n\n继续吗？",
                                            );
                                            if !ok {
                                                set_act_output(h, "已取消移除。");
                                                return 0;
                                            }
                                            set_act_output(h, "正在移除…");
                                            match crate::ops_maint::run_manager_op("remove") {
                                                Ok(s) => set_act_output(h, &format!("✅ 已移除\n\n{}", s)),
                                                Err(e) => set_act_output(h, &format!("❌ 移除失败\n\n{}", e)),
                                            }
                                        }
                                    }
                                }
                                Err(e) => set_act_output(h, &format!("❌ 读取命令状态失败：\n{}", e)),
                            }
                        }
                        IDC_ACT_CLEAN => {
                            // 【A13】清理运行时垃圾：先干跑展示清单，确认后才真删。
                            // 规则（在 tools/clean-runtime.js 里）：
                            //   截图/临时脚本 >7 天、备份存档 >30 天；
                            //   锁文件、日志、运行状态、手工排查工具按白名单永不删。
                            match crate::ops_maint::run_clean_runtime(false) {
                                Ok((0, _)) => {
                                    set_act_output(
                                        h,
                                        "✅ 没有需要清理的文件。\n\n                                         runtime/ 里现存内容都在保留期内，或命中白名单：\n                                         · 锁文件 / 日志 / 运行状态 —— 永不按年龄删\n                                         · 手工排查工具（负向测试、隔离测试）—— 按名字保留\n
                                         规则：截图与一次性脚本超 7 天、备份存档超 30 天才清。\n",
                                    );
                                }
                                Ok((n, report)) => {
                                    let ok = ask_yes_no(
                                        "确认清理运行时垃圾",
                                        &format!(
                                            "将删除 runtime/ 下 {} 项过期文件：\n\n{}
                                             规则说明：\n                                             · 调试截图、一次性排查脚本：超过 7 天\n                                             · 备份存档（.bak/.off/_task-backup-*.xml）：超过 30 天\n                                             · 锁文件、日志、运行状态、手工排查工具：一律不动\n
                                             删除后不可恢复。继续吗？",
                                            n, report
                                        ),
                                    );
                                    if !ok {
                                        set_act_output(
                                            h,
                                            &format!("已取消，未删除任何文件。\n\n{}", report),
                                        );
                                        return 0;
                                    }
                                    match crate::ops_maint::run_clean_runtime(true) {
                                        Ok((_, r2)) => {
                                            set_act_output(h, &format!("✅ 清理完成\n\n{}", r2))
                                        }
                                        Err(e) => {
                                            set_act_output(h, &format!("❌ 清理失败：\n{}", e))
                                        }
                                    }
                                }
                                Err(e) => {
                                    set_act_output(h, &format!("❌ 读取清理清单失败：\n{}", e))
                                }
                            }
                        }
                        IDC_ACT_PRUNE => {
                            // 【A12】清理空会话：手动挡，绝不自动跑。
                            // 先干跑列清单 → 带警告的二级确认 → 按 id 精确删除。
                            // 脚本侧还有五条安全约束（只删空会话/宽限期/摘登记+三关自检/
                            // 原子写/路径必须在 sessions 之下），程序不重复实现。
                            match crate::ops_maint::run_prune_sessions(true, &[]) {
                                Ok(v) => {
                                    let count = v["count"].as_u64().unwrap_or(0);
                                    if count == 0 {
                                        set_act_output(
                                            h,
                                            concat!(
                                                "✅ 没有空会话。\n\n",
                                                "判据（两条都算空会话）：\n",
                                                "· 有日志但零对话（只有初始化事件）\n",
                                                "· 空目录（连 session.v4.jsonl.zstd 都没有）\n",
                                                "有对话的会话一律不碰；7 天内的也不碰。\n"
                                            ),
                                        );
                                        return 0;
                                    }

                                    let mut report = format!("发现 {} 个空会话：\n\n", count);
                                    let mut ids: Vec<String> = Vec::new();
                                    if let Some(items) = v["items"].as_array() {
                                        for it in items {
                                            let id = it["id"].as_str().unwrap_or("").to_string();
                                            let size = it["size"].as_u64().unwrap_or(0);
                                            let when = it["mtime"].as_str().unwrap_or("");
                                            let kind = if it["empty"].as_bool() == Some(true) {
                                                "空目录"
                                            } else {
                                                "零对话"
                                            };
                                            report.push_str(&format!(
                                                "  {}  {:>6} B  {}  {}\n",
                                                when, size, kind, id
                                            ));
                                            if !id.is_empty() {
                                                ids.push(id);
                                            }
                                        }
                                    }
                                    set_act_output(h, &report);

                                    let ok = ask_yes_no(
                                        "确认清理空会话（不可撤销）",
                                        &format!(
                                            "将删除以下 {} 个空会话：\n\n{}
                                             ⚠ 警告：\n                                             · 删除后不可恢复，会话目录会被整个移除\n                                             · 同时会从 workspace.json 摘除对应登记\n                                             · 只删「零对话」或「空目录」，有对话的一律不碰\n                                             · 删除前会做三关自检，任一不过就整体放弃\n
                                             确定要清理吗？",
                                            count, report
                                        ),
                                    );
                                    if !ok {
                                        set_act_output(
                                            h,
                                            &format!("已取消，未删除任何会话。\n\n{}", report),
                                        );
                                        return 0;
                                    }

                                    match crate::ops_maint::run_prune_sessions(false, &ids) {
                                        Ok(v2) => {
                                            let d = v2["deleted"].as_u64().unwrap_or(0);
                                            let f = v2["failed"].as_u64().unwrap_or(0);
                                            let reg = v2["removedReg"].as_u64().unwrap_or(0);
                                            let mut s = format!(
                                                "✅ 已删除 {} 个空会话，摘除登记 {} 条\n",
                                                d, reg
                                            );
                                            if f > 0 {
                                                s.push_str(&format!("⚠ 失败 {} 个\n", f));
                                                if let Some(fails) = v2["fails"].as_array() {
                                                    for x in fails {
                                                        s.push_str(&format!(
                                                            "  {}\n",
                                                            x.as_str().unwrap_or("")
                                                        ));
                                                    }
                                                }
                                            }
                                            set_act_output(h, &s);
                                        }
                                        Err(e) => {
                                            set_act_output(h, &format!("❌ 清理失败：\n{}", e))
                                        }
                                    }
                                }
                                Err(e) => {
                                    set_act_output(h, &format!("❌ 读取空会话清单失败：\n{}", e))
                                }
                            }
                        }
                        IDC_ACT_MIGRATE => {
                            // 【C3】一键便携化：把其他 DSH 数据目录的会话/工作区合并进本项目 data/。
                            // 高危操作（会改 workspace.json 的 path、搬会话目录）：
                            //   说明 → 关键词确认 → 干跑展示计划 → 执行 → 报告结果。
                            // 源目录：默认官方桌面端 ~/.dsh；也支持用户指定任意符合 DSH 结构的目录。
                            let body = "把 DSH 数据目录的会话与工作区合并进本项目 data/。\n\n\
                                 · 默认迁移官方桌面端（~/.dsh）；也支持任意含 storages/workspace.json\n\
                                   或 sessions/ 的数据目录\n\
                                 · 工作区会改指到 data/workspaces/<标题>，会话目录同步改名\n\
                                 · 同名工作区按 id 合并（sessionIds 取并集），不覆盖已有文件\n\
                                 · 迁移前自动备份 workspace.json 到 _bak/migrate-<时间戳>/\n\
                                 · 源目录只读，绝不修改\n\n\
                                 这是不可逆操作（有备份可回滚）。继续请输入 MIGRATE。";
                            if !ask_keyword_confirm(body, "MIGRATE") {
                                set_act_output(h, "已取消便携化迁移。");
                                return 0;
                            }
                            set_act_output(h, "正在检查数据源…（干跑，不改任何东西）");
                            let hwnd_val = h as usize;
                            std::thread::spawn(move || {
                                let r = match crate::ops_maint::run_migrate(true, None) {
                                    Ok(plan) => {
                                        // 先展示干跑计划
                                        let ws = plan["workspaces"].as_array().cloned().unwrap_or_default();
                                        let mut lines = String::new();
                                        lines.push_str(&format!(
                                            "【将迁移 {} 个工作区】\n源：{}\n目标：{}\n\n",
                                            ws.len(),
                                            plan["source"].as_str().unwrap_or(""),
                                            plan["data"].as_str().unwrap_or(""),
                                        ));
                                        for w in &ws {
                                            let kind = w["kind"].as_str().unwrap_or("");
                                            let title = w["title"].as_str().unwrap_or("");
                                            let added = w["added"].as_u64().unwrap_or(0);
                                            lines.push_str(&format!(
                                                "  [{}] {}  +{} 个会话\n",
                                                kind, title, added
                                            ));
                                        }
                                        lines.push_str("\n开始执行…\n");
                                        // 真正执行
                                        match crate::ops_maint::run_migrate(false, None) {
                                            Ok(done) => {
                                                let bak = done["backup"].as_str().unwrap_or("(无)");
                                                lines.push_str(&format!("\n✅ 迁移完成\n备份：{}\n", bak));
                                                lines.push_str("\n请重启 DSH 让工作区与会话重新加载。");
                                            }
                                            Err(e) => {
                                                lines.push_str(&format!("\n❌ 迁移失败：{}\n\n已回滚到迁移前状态（见上面的备份）。", e));
                                            }
                                        }
                                        lines
                                    }
                                    Err(e) => format!("❌ 干跑失败：{}", e),
                                };
                                ACT_RESULT.lock().unwrap().replace((hwnd_val, r));
                                PostMessageW(hwnd_val as Hwnd, WM_APP_ACT_DONE, 0, 0);
                            });
                        }
                        IDC_ACT_KERNEL_CLEAN => {
                            // 【A15】内核清理：列出 kernels/ 下各版本 → 勾选 → 二次确认 → 删除。
                            // 【不卡死】list_kernel_versions 只读缓存（不遍历目录）；
                            // 目录大小由后台线程算，算完写 runtime/kernel-sizes.json，下次打开就有值。
                            std::thread::spawn(|| crate::kernel_update::refresh_sizes_cache_blocking());
                            let versions = crate::kernel_update::list_kernel_versions();
                            if versions.is_empty() {
                                set_act_output(
                                    h,
                                    concat!(
                                        "✅ 没有可清理的内核版本。\n\n",
                                        "（只列出 <程序目录>/kernels/ 下的版本；官方目录或环境变量指定的外部内核不在列表里）\n"
                                    ),
                                );
                                return 0;
                            }
                            match kernel_clean_dialog(&versions) {
                                None => {
                                    set_act_output(h, "已取消内核清理，未删除任何文件。");
                                    return 0;
                                }
                                Some(picked) if picked.is_empty() => {
                                    set_act_output(h, "没有勾选任何版本，未删除。");
                                    return 0;
                                }
                                Some(picked) => {
                                    let mut list = String::new();
                                    for v in &picked { list.push_str(&format!("  · {}\n", v)); }
                                    let ok = ask_yes_no(
                                        "确认卸载内核（不可恢复）",
                                        &format!(
                                            "将卸载以下 {} 个内核版本：\n\n{}\n\
                                             ⚠ 警告：\n\
                                              · 删除后不可恢复（需要时只能重新下载）\n\
                                              · 正在使用的版本已禁止勾选，不会在此列出现\n\n\
                                             确定卸载吗？",
                                            picked.len(), list
                                        ),
                                    );
                                    if !ok {
                                        set_act_output(h, "已取消，未删除任何内核。");
                                        return 0;
                                    }
                                    // 【不卡死】删除放到后台线程（内核目录几万文件，同步 remove_dir_all 会让界面假死）。
                                    set_act_output(h, &format!("正在删除 {} 个内核版本，请稍候…（删除期间不要关闭调试后台）", picked.len()));
                                    let hwnd_val = h as usize;
                                    let picked_move = picked.clone();
                                    std::thread::spawn(move || {
                                        let r = match crate::kernel_update::uninstall_kernel_versions(&picked_move) {
                                            Ok(report) => {
                                                let remain = crate::kernel_update::list_kernel_versions();
                                                let mut out = format!("✅ 内核清理完成\n\n{}", report);
                                                out.push_str("\n剩余内核：\n");
                                                if remain.is_empty() {
                                                    out.push_str("  （无）\n");
                                                } else {
                                                    for k in &remain {
                                                        out.push_str(&format!("  · {}（{} MB）{}\n",
                                                            k.version, k.size / 1024 / 1024,
                                                            if k.in_use { " [使用中]" } else { "" }));
                                                    }
                                                }
                                                out
                                            }
                                            Err(e) => format!("❌ 内核清理失败：\n{}", e),
                                        };
                                        ACT_RESULT.lock().unwrap().replace((hwnd_val, r));
                                        PostMessageW(hwnd_val as Hwnd, WM_APP_ACT_DONE, 0, 0);
                                    });
                                }
                            }
                        }
                        IDC_ACT_REPAIR => {
                            // 【C4】会话日志修复：后台扫描 → 回 UI 线程关键词确认 → 后台执行。
                            //
                            // 引擎是 dsh-session-log-repair（MIT）的纯函数库（已 vendor）+ 离线脚本，
                            // 修复 seq 撞车/撕裂尾记录/llm/retry 字段级损坏。
                            // 安全：修复前备份（脚本内做）、原子写、修完复验。
                            //
                            // 【ocr high 修复】确认框不能在后台线程弹（模态框绑不到父窗口、抢不到前台焦点，
                            // 用户还能继续点主窗口）。这里只做扫描，结果存进 WS_PENDING_REPAIR，
                            // PostMessage 回 UI 线程由 WM_APP_REPAIR_ASK 弹确认，确认后再开线程修复。
                            set_act_output(h, "正在扫描会话日志…");
                            let hwnd_val = h as usize;
                            std::thread::spawn(move || {
                                match crate::ops_maint::run_repair_sessions(true) {
                                    Ok(scan) => {
                                        let total = scan["total"].as_u64().unwrap_or(0);
                                        let clean = scan["clean"].as_u64().unwrap_or(0);
                                        let repairable = scan["repairable"].as_u64().unwrap_or(0);
                                        let failed = scan["failed"].as_u64().unwrap_or(0);
                                        let mut out = format!(
                                            "扫描 {} 个会话日志：{} 正常，{} 可修复，{} 失败\n\n",
                                            total, clean, repairable, failed
                                        );
                                        // 列出需要处理的条目
                                        if let Some(items) = scan["items"].as_array() {
                                            for it in items {
                                                let st = it["status"].as_str().unwrap_or("");
                                                if st == "clean" { continue; }
                                                let f = it["file"].as_str().unwrap_or("");
                                                let short = f.rsplit(['/', '\\']).next().unwrap_or(f);
                                                let parent = std::path::Path::new(f)
                                                    .parent()
                                                    .and_then(|p| p.parent())
                                                    .and_then(|p| p.file_name())
                                                    .and_then(|n| n.to_str())
                                                    .unwrap_or("");
                                                out.push_str(&format!("  [{}] {}/{}\n", st, parent, short));
                                            }
                                        }
                                        if repairable > 0 {
                                            out.push_str(&format!(
                                                "\n准备修复 {} 个会话（修复前会自动备份到 _bak/session-repair/<时间戳>/）。\n",
                                                repairable
                                            ));
                                        } else if failed > 0 {
                                            out.push_str("\n没有可自动修复的会话；有无法修复的项，见上方清单。");
                                        } else {
                                            out.push_str("\n✅ 所有会话日志正常，无需修复。");
                                        }
                                        WS_PENDING_REPAIR.lock().unwrap().replace((hwnd_val, out, repairable));
                                        PostMessageW(hwnd_val as Hwnd, WM_APP_REPAIR_ASK, 0, 0);
                                    }
                                    Err(e) => {
                                        ACT_RESULT.lock().unwrap()
                                            .replace((hwnd_val, format!("❌ 扫描失败：{}", e)));
                                        PostMessageW(hwnd_val as Hwnd, WM_APP_ACT_DONE, 0, 0);
                                    }
                                }
                            });
                        }
                        IDC_ACT_CLOSE_SELF => {
                            // 与托盘「关闭调试后台」同一行为：结束本调试进程。
                            // 程序进程与内核不受影响（调试后台是独立进程）。
                            std::process::exit(0);
                        }
                        IDC_ACT_SELF_UPDATE => {
                // 【P1】查的是本程序自己的版本（不是内核）。
                // 放后台线程：网络慢时不能卡住调试后台窗口。
                std::thread::spawn(|| {
                    crate::selfupdate::check_and_prompt(false);
                });
                log_line("[shell] 已触发：检查程序更新");
            }
            IDC_ACT_HEALTH => {
                            // 【A14-2】立即体检：单次探活，一级操作（零风险，不弹确认）。
                            // 不等 60 秒定时器，立刻看内核当前是否响应。
                            match read_url_from_shell_state() {
                                Some(u) => {
                                    // 与其他 node 调用一致：CREATE_NO_WINDOW，否则会弹黑窗
                                    let mut cmd = std::process::Command::new("node");
                                    cmd.arg(project_root().join("src/shell/health-watch.js"))
                                        .arg("--probe")
                                        .arg(&u)
                                        .stdout(std::process::Stdio::piped())
                                        .stderr(std::process::Stdio::piped());
                                    #[cfg(windows)]
                                    {
                                        use std::os::windows::process::CommandExt;
                                        cmd.creation_flags(0x0800_0000);
                                    }
                                    match cmd.output() {
                                        Ok(o) => {
                                            let txt = String::from_utf8_lossy(&o.stdout);
                                            let line = txt.lines().find(|l| l.trim_start().starts_with('{'));
                                            let mut msg = String::new();
                                            if let Some(l) = line {
                                                if let Ok(v) = serde_json::from_str::<serde_json::Value>(l) {
                                                    let ok = v["ok"].as_bool().unwrap_or(false);
                                                    let code = v["code"].to_string();
                                                    let ms = v["ms"].as_u64().unwrap_or(0);
                                                    if ok {
                                                        msg.push_str(&format!("✅ 内核正常响应\n\n状态码：{}\n耗时：{} ms\n", code, ms));
                                                    } else {
                                                        msg.push_str(&format!("❌ 内核无响应\n\n原因：{}\n耗时：{} ms\n", code.trim_matches('"'), ms));
                                                        msg.push_str("\n这可能是：内核正在启动、已卡死、或进程已退出。\n");
                                                        msg.push_str("→ 可点「打开 / 切回界面」让它自动拉起，或看日志页的 health.log。\n");
                                                    }
                                                    msg.push_str(&format!("\n地址：{}\n", u.replace("token=", "token=***&x=").split("&x=").next().unwrap_or(&u)));
                                                }
                                            } else {
                                                msg.push_str(&format!("❌ 探活脚本没有返回结果\n\n{}", String::from_utf8_lossy(&o.stderr).chars().take(300).collect::<String>()));
                                            }
                                            // 附带最近的取证文件（如有）
                                            let fdir = project_root().join("runtime/forensics");
                                            if let Ok(rd) = std::fs::read_dir(&fdir) {
                                                let mut files: Vec<String> = rd.filter_map(|e| e.ok())
                                                    .filter_map(|e| e.file_name().into_string().ok()).collect();
                                                files.sort();
                                                if let Some(last) = files.last() {
                                                    msg.push_str(&format!("\n最近取证：runtime/forensics/{}\n", last));
                                                }
                                            }
                                            set_act_output(h, &msg);
                                        }
                                        Err(e) => set_act_output(h, &format!("❌ 无法运行探活：\n{}", e)),
                                    }
                                }
                                None => set_act_output(
                                    h,
                                    "❌ 读不到内核地址。\n\n请先在托盘点「打开/切回界面」，它会自动拉起内核。\n",
                                ),
                            }
                        }
                        IDC_ACT_OPENUI => {
                            // 【A6-6b】打开/切回界面：复用程序的 show_or_open_dsh。
                            // 它内含窗口去重（句柄优先 → 标题筛选 → 防连点），
                            // 所以从后台调用也不会开出多个窗口。
                            // 安全红线：只切前台或开新窗，绝不关闭任何用户窗口。
                            //
                            // 【D3】原「重连内核」按钮已并入这里：读不到地址不再劝用户重启，
                            // 而是后台拉一个新的内核起来再开窗（与托盘「打开/切回界面」同一语义）。
                            // 慢路径（冷启动 8-11 秒）必须在后台线程，不能卡住调试窗口的消息循环。
                            match read_url_from_shell_state() {
                                Some(u) => {
                                    crate::show_or_open_dsh(&u);
                                    set_act_output(h, &format!(
                                        "✅ 已切换到 DSH 界面（或新开了窗口）。\n\n内核地址：\n{}\n",
                                        u
                                    ));
                                }
                                None => {
                                    set_act_output(h, "内核不在运行，正在后台拉起…（冷启动约 8-11 秒）");
                                    let hwnd_val = h as usize;
                                    std::thread::spawn(move || {
                                        let r = match crate::resolve_dsh_url_now() {
                                            Ok(u) => {
                                                crate::show_or_open_dsh(&u);
                                                format!(
                                                    "✅ 内核已重新就绪，界面已打开。\n\n内核地址：\n{}\n",
                                                    u
                                                )
                                            }
                                            Err(e) => format!("❌ 打开界面失败\n\n{}", e),
                                        };
                                        ACT_RESULT.lock().unwrap().replace((hwnd_val, r));
                                        PostMessageW(hwnd_val as Hwnd, WM_APP_ACT_DONE, 0, 0);
                                    });
                                }
                            }
                        }
                        IDC_ACT_ENV => {
                            // 列表式编辑面板：
                            // 一屏列出本项目全部变量 + 当前值 + 右侧输入框 + 清空按钮。
                            // 留空 = 不改；点「清空」只是标记；点「确定」列全部修改二次确认后才执行。
                            set_act_output(h, &format_environment_report());

                            let Some(result) = crate::envedit::show(h) else {
                                set_act_output(h, &format!("已取消，未做任何改动。\n\n{}", format_environment_report()));
                                return 0;
                            };

                            let mut log = String::new();
                            // 先清除（用户可能既要清又改，语义上先清后设更直观）
                            for name in &result.clear {
                                match crate::envedit::delete_user_env(name) {
                                    Ok(msg) => log.push_str(&format!("✅ {}\n", msg)),
                                    Err(e) => log.push_str(&format!("❌ {} 清除失败：{}\n", name, e)),
                                }
                            }
                            for (name, val) in &result.set {
                                match crate::envedit::set_user_env(name, val) {
                                    Ok(msg) => log.push_str(&format!("✅ {}\n", msg)),
                                    Err(e) => log.push_str(&format!("❌ {} 设置失败：{}\n", name, e)),
                                }
                            }
                            if log.is_empty() {
                                log.push_str("没有实际改动。\n");
                            }
                            set_act_output(h, &format!("{}\n\n\n===== 当前状态 =====\n{}", log, format_environment_report()));
                        }
                        IDC_WS_SELECT_ALL => {
                            // 【A6-2b】切换语义：已全选 → 取消全选；否则 → 全选。
                            // 一个按钮承担两个方向，因为「全选」和「取消」不会同时有用。
                            let list = GetDlgItem(h, IDC_WS_LIST);
                            let total = lvItemCount(list);
                            let sel = lvSelectedCount(list);
                            if total > 0 && sel == total {
                                lvDeselectAll(list);
                                set_status(GetDlgItem(h, CHILD_WS_INFO), "已取消全部选择");
                            } else {
                                lvSelectAll(list);
                                set_status(GetDlgItem(h, CHILD_WS_INFO), &format!("已选中全部 {} 个工作区", total));
                            }
                            refresh_ws_button_states(h);
                        }
                        IDC_WS_RESCAN => {
                            set_status(GetDlgItem(h, CHILD_WS_INFO), "正在重新扫描…");
                            PostMessageW(h, WM_APP_WS_START, 0, 0);
                        }
                        // 【多目录扫描】预设1：~/.dsh（只读）
                        IDC_WS_SCAN_DEFAULT => {
                            let target = scan_home_default();
                            set_status(GetDlgItem(h, CHILD_WS_INFO), "扫描中…（~/.dsh，只读）");
                            start_scan_at(h, target, Some(false));
                        }
                        // 【多目录扫描】预设2：项目 data/（可写）
                        IDC_WS_SCAN_PROJECT => {
                            let target = scan_home_project();
                            set_status(GetDlgItem(h, CHILD_WS_INFO), "扫描中…（项目数据）");
                            start_scan_at(h, target, Some(true));
                        }
                        // 【浏览】调系统选目录对话框，填进输入框
                        IDC_WS_SCAN_BROWSE => {
                            if let Some(p) = browse_for_folder(h) {
                                let edit = GetDlgItem(h, IDC_WS_SCAN_EDIT);
                                if !edit.is_null() {
                                    let w = wide(&p);
                                    SetWindowTextW(edit, w.as_ptr());
                                }
                            }
                        }
                        // 【多目录扫描】自定义目录（只读，且必须像数据根）
                        IDC_WS_SCAN_CUSTOM => {
                            let edit = GetDlgItem(h, IDC_WS_SCAN_EDIT);
                            let raw = if edit.is_null() { String::new() } else { get_window_text(edit) };
                            let trimmed = raw.trim().to_string();
                            if trimmed.is_empty() {
                                show_info_box(
                                    "自定义扫描",
                                    "请先在输入框里填一个数据目录\n（例如 C:\\Users\\you\\.dsh）。",
                                );
                            } else {
                                let p = std::path::PathBuf::from(&trimmed);
                                if !looks_like_dsh_home(&p) {
                                    show_info_box(
                                        "自定义扫描：目录不匹配",
                                        &format!(
                                            "{}\n\n这不是一个 DSH 数据目录。\n\n判据：目录下要有 storages/workspace.json 或 sessions/。\n这样可避免误选整个盘符去扫盘。",
                                            trimmed
                                        ),
                                    );
                                } else {
                                    set_status(GetDlgItem(h, CHILD_WS_INFO), "扫描中…（自定义目录，只读）");
                                    // 自定义目录：不写死，交给 check_workspaces_ex 自动判断
                                    // 项目内 -> 可写；项目外 -> 只读
                                    start_scan_at(h, p.to_string_lossy().to_string(), None);
                                }
                            }
                        }
                        IDC_WS_REBUILD_ORIG | IDC_WS_REBUILD_PORT => {
                            // 只建目录，绝不写 workspace.json / 绝不改会话 cwd。
                            // 先确认用户知情：这一步会改动文件系统，但仍不碰 DSH 数据。
                            let mode = if id == IDC_WS_REBUILD_ORIG {
                                crate::workspace::RebuildMode::Original
                            } else {
                                crate::workspace::RebuildMode::Portable
                            };
                            let what = if id == IDC_WS_REBUILD_ORIG {
                                "按原位置重建（会话路径不变，DSH 里会自动恢复）"
                            } else {
                                "建到 <程序目录>/workspaces/ 下（便携布局，但会话需你在 DSH 里手动迁移）"
                            };
                            // 【A6-2b 修正】文案改为「选中的」——重建现在只作用于选中行，
                            // 旧文案说「所有」会让用户以为点了就全改。
                            let picked_now = lvSelectedCount(GetDlgItem(h, IDC_WS_LIST));
                            // 注意：STATIC 控件不解析 Markdown，不能写 **粗体**，否则用户会看到星号。
                            let msg = format!(
                                "将对选中的 {} 个工作区执行：\n\n{}\n\n只创建目录，不修改任何 DSH 数据文件。",
                                picked_now, what
                            );
                            // 二级确认（可逆操作）：是/否即可，不需要输关键词
                            let res = crate::confirm::confirm(h, crate::confirm::ConfirmSpec {
                                title: "确认重建工作区".to_string(),
                                body: msg,
                                keyword: None,
                            });
                            if res != crate::confirm::ConfirmResult::Ok {
                                set_status(GetDlgItem(h, CHILD_WS_INFO), "已取消重建");
                                return 0;
                            }

                            // 【A6-2b 核心】只重建用户**选中**的行，不再无条件处理全部异常项。
                            // 选中行 → 列表行索引 → 重新扫描后按索引取对应 broken 项。
                            // 为什么重扫：列表可能是旧的（用户扫描后又手动改了目录），
                            // 重扫保证拿到的是当前真实状态，而不是点按钮那一刻的过期快照。
                            let list = GetDlgItem(h, IDC_WS_LIST);
                            let picked = lvSelectedIndices(list);
                            if picked.is_empty() {
                                set_status(GetDlgItem(h, CHILD_WS_INFO), "未选中任何工作区，已取消");
                                return 0;
                            }

                            let res = scan_workspaces_blocking();
                            if res.broken.is_empty() {
                                set_status(GetDlgItem(h, CHILD_WS_INFO), "没有需要重建的目录");
                                return 0;
                            }

                            // 按选中索引挑出要重建的项；索引越界就跳过（列表可能已变）
                            let targets: Vec<_> = picked
                                .iter()
                                .filter_map(|&i| res.broken.get(i as usize).cloned())
                                .collect();
                            if targets.is_empty() {
                                set_status(GetDlgItem(h, CHILD_WS_INFO), "选中的工作区已无需重建（可能已被处理）");
                                return 0;
                            }

                            let (ok, errs) = crate::workspace::rebuild_workspaces(&targets, mode);
                            let info = if errs.is_empty() {
                                format!("已重建 {} 个目录。请重启 DSH 让工作区重新加载。", ok)
                            } else {
                                format!("重建 {} 个，失败 {} 个（详见 runtime/workspace-check.log）", ok, errs.len())
                            };
                            set_status(GetDlgItem(h, CHILD_WS_INFO), &info);
                            PostMessageW(h, WM_APP_WS_START, 0, 0);
                        }
                        _ => {}
                    }
                }
                0
            }
            WM_TIMER => {
                if w == TIMER_LOG_REFRESH {
                    // 只在日志页可见时刷新，避免无谓的文件读取
                    let log = GetDlgItem(h, IDC_LOG_EDIT);
                    if !log.is_null() && IsWindowVisible(log) != 0 {
                        let text = render_log_text();
                        let t = wide(&text);
                        SetWindowTextW(log, t.as_ptr());
                    }
                }
                0
            }
            WM_SIZE => {
                // 窗口尺寸变化（最大化/拖拽）时重排控件。
                // 原来是固定坐标，最大化后控件全挤在左上角一小块。
                let w = (l & 0xFFFF) as i32;
                let ht = ((l >> 16) & 0xFFFF) as i32;
                if w > 0 && ht > 0 { relayout(h, w, ht); }
                0
            }
            WM_CLOSE => {
                // 点 × 只隐藏，不退出。真正退出走托盘「关闭调试后台」。
                ShowWindow(h, SW_HIDE);
                0
            }
            WM_DESTROY => { PostQuitMessage(0); 0 }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}

/// 调试后台入口，返回进程退出码。
/// 本调试后台进程的启动时间（Unix 秒）。
///
/// 【A6-7c】日志页只显示这个时刻之后的记录 —— 用户想看的是
/// 「我这次打开后台之后发生了什么」，而不是几天前的历史。
static STARTED_AT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();

fn started_at() -> u64 {
    *STARTED_AT.get_or_init(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    })
}

pub fn run() -> i32 {
    unsafe {
        // 【测试钩子】--tab= 指定初始页签（默认状态页）
        if let Some(t) = parse_tab_arg() {
            INITIAL_TAB.store(t, std::sync::atomic::Ordering::Relaxed);
        }

        let mtx = wide(MUTEX_NAME);
        let _ = CreateMutexW(std::ptr::null_mut(), 0, mtx.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let cls = wide(WND_CLASS);
            let existing = FindWindowW(cls.as_ptr(), std::ptr::null());
            if !existing.is_null() {
                ShowWindow(existing, SW_SHOW);
                force_foreground(existing);
            }
            return 0;
        }

        // LISTVIEW 属于 comctl32，必须先 InitCommonControlsEx 才能创建（阶段 2 依赖）。
        // 不初始化的话 CreateWindowExW("SysListView32") 会返回空句柄，
        // 且不会报错 —— 表现为"列表区一片空白"（这类静默失败最难查）。
        let icc = InitCommonControlsEx {
            dw_size: std::mem::size_of::<InitCommonControlsEx>() as u32,
            dw_icc: ICC_LISTVIEW_CLASSES | ICC_TAB_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);

        // 【A6-7a】启动留痕：保证 debugger.log 一定被创建，
        // 日志页能立刻看到「本次后台何时启动」，而不是一片空白。
        log_line(&format!(
            "[debugger] 后台启动 pid={} 版本={}",
            GetCurrentProcessId(),
            env!("CARGO_PKG_VERSION")
        ));

        let inst = GetModuleHandleW(std::ptr::null());
        let cls_name = wide(WND_CLASS);
        let wc = WndClassW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: (16 + 1) as *mut c_void,
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_name.as_ptr(),
        };
        if RegisterClassW(&wc) == 0 { return 1; }

        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        // 高度要装下：状态区(0-250) + 日志区(272-390) + 工作区区(400-720)。
        // 早先固定 520，导致工作时序加进来的工作区控件全在窗口外，
        // 表现为"提交了代码但界面上什么都看不到"（实测踩过）。
        // 【DPI 说明】窗口尺寸用逻辑像素。系统会按用户缩放比例自动换算成物理像素
        // ——不声明 DPI 感知时系统整体拉伸（模糊），声明后系统按比例重建（清晰）。
        // 两种情况下这里都写逻辑像素即可，不要手动乘缩放系数（乘了会超屏）。
        let w = 780.min(sw - 80);
        let hgt = 760.min(sh - 80);
        let x = (sw - w) / 2;
        let y = (sh - hgt) / 2;

        let title = wide(WND_TITLE);
        let win = CreateWindowExW(
            0, cls_name.as_ptr(), title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            x, y, w, hgt,
            std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null_mut(),
        );
        if win.is_null() { return 1; }

        ShowWindow(win, SW_SHOWNORMAL);
        UpdateWindow(win);

        let mut msg = Msg { hwnd: std::ptr::null_mut(), message: 0, wParam: 0, lParam: 0, time: 0, pt_x: 0, pt_y: 0 };
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        0
    }
}
// ============ 由程序调用：Job Object + 唤起/关闭 ============

#[link(name = "kernel32")]
extern "system" {
    fn CreateJobObjectW(attr: *mut c_void, name: *const u16) -> *mut c_void;
    fn SetInformationJobObject(job: *mut c_void, class: i32, info: *mut c_void, len: u32) -> Bool;
    fn AssignProcessToJobObject(job: *mut c_void, proc: *mut c_void) -> Bool;
    fn OpenProcess(access: u32, inherit: Bool, pid: u32) -> *mut c_void;
    fn CloseHandle(h: *mut c_void) -> Bool;
    fn TerminateProcess(h: *mut c_void, code: u32) -> Bool;
}

// JOBOBJECT_BASIC_LIMIT_INFORMATION（x64 下 40 字节）
// 布局：2×i64 + u32 + 4字节 padding + 2×usize
// JOBOBJECT_BASIC_LIMIT_INFORMATION
// x64 实际布局（64 字节）：
//   PerProcessUserTimeLimit   LARGE_INTEGER  8
//   PerJobUserTimeLimit       LARGE_INTEGER  8
//   LimitFlags                DWORD          4
//   MinimumWorkingSetSize     SIZE_T         8  ← 前面有 4 字节 padding
//   MaximumWorkingSetSize     SIZE_T         8
//   ActiveProcessLimit        DWORD          4
//   Affinity                  ULONG_PTR      8  ← 前面有 4 字节 padding
//   PriorityClass             DWORD          4
//   SchedulingClass           DWORD          4
// 合计 8+8+4+4+8+8+4+4+8+4+4 = 64
#[repr(C)]
#[derive(Default)]
struct JobBasicLimit {
    per_process_user_time: i64,
    per_job_user_time: i64,
    limit_flags: u32,
    _pad1: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    _pad2: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

// IO_COUNTERS（x64 下 48 字节）
#[repr(C)]
#[derive(Default)]
struct IoCounters {
    read_ops: u64, write_ops: u64, other_ops: u64,
    read_bytes: u64, write_bytes: u64, other_bytes: u64,
}

// JOBOBJECT_EXTENDED_LIMIT_INFORMATION（x64 下 40 + 48 + 32 + 4 + 4 = 128... 实为 144）
// JOBOBJECT_EXTENDED_LIMIT_INFORMATION（x64 标准 144 字节）
//   BasicLimitInformation  64
//   IoInfo                 48  → 112
//   ProcessMemoryLimit      8  → 120
//   JobMemoryLimit          8  → 128
//   PeakProcessMemoryUsed   8  → 136
//   PeakJobMemoryUsed       8  → 144
#[repr(C)]
#[derive(Default)]
struct JobExtendedLimit {
    basic: JobBasicLimit,
    io: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory: usize,
    peak_job_memory: usize,
}

const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
const PROCESS_SET_QUOTA: u32 = 0x0100;
const PROCESS_TERMINATE: u32 = 0x0001;

/// 全局持有 Job 句柄：程序进程结束时句柄关闭 → 内核杀掉 Job 内所有进程。
static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

/// 创建「程序亡则子亡」的 Job Object。程序启动时调一次。
pub fn ensure_kill_on_close_job() -> bool {
    if JOB.get().is_some() { return true; }
    unsafe {
        let job = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
        if job.is_null() { return false; }
        let mut info = JobExtendedLimit::default();
        info.basic.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let sz = std::mem::size_of::<JobExtendedLimit>();
        log_line(&format!("[job] JobExtendedLimit 结构体长度 = {} 字节（x64 标准应为 144）", sz));
        let ok = SetInformationJobObject(
            job, JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
            &mut info as *mut _ as *mut c_void,
            sz as u32,
        ) != 0;
        if !ok {
            let err = GetLastError();
            CloseHandle(job);
            log_line(&format!("[job] SetInformationJobObject 失败，GetLastError={}", err));
            return false;
        }
        let _ = JOB.set(job as usize);
        log_line(&format!("[job] Job Object 创建成功，句柄=0x{:X}，已设置 KILL_ON_JOB_CLOSE", job as usize));
        true
    }
}

/// 把指定 pid 加入 Job（程序拉起调试进程后调用）
pub fn assign_to_job(pid: u32) -> bool {
    let Some(&job) = JOB.get() else {
        log_line(&format!("[job] assign pid={} 失败：Job 尚未创建", pid));
        return false;
    };
    unsafe {
        let proc = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
        if proc.is_null() {
            log_line(&format!("[job] assign pid={} 失败：OpenProcess 返回空，错误码={}", pid, GetLastError()));
            return false;
        }
        let ok = AssignProcessToJobObject(job as *mut c_void, proc) != 0;
        let err = if ok { 0 } else { GetLastError() };
        CloseHandle(proc);
        if ok {
            log_line(&format!("[job] 已把 pid={} 纳入 Job", pid));
        } else {
            log_line(&format!("[job] AssignProcessToJobObject 失败 pid={} 错误码={}（1700=进程已在别的 Job 里）", pid, err));
        }
        ok
    }
}

/// 程序单实例锁的句柄。存起来是为了「重启程序」时能主动释放。
static SHELL_INSTANCE_HANDLE: std::sync::Mutex<usize> = std::sync::Mutex::new(0);

/// 释放程序单实例锁（供「重启程序」使用）。
///
/// 为什么需要：重启程序的流程是"启动新进程 → 自己退出"。
/// 如果不断开旧进程持有的锁，新进程启动时会被判定为"已有实例"，
/// 只激活窗口就退出 —— 重启实际上没发生，工作区检查也不会重跑。
///
/// 必须在启动新进程**之前**调用。
pub fn release_shell_single_instance() {
    unsafe {
        let mut h = SHELL_INSTANCE_HANDLE.lock().unwrap_or_else(|p| p.into_inner());
        if *h != 0 {
            CloseHandle(*h as *mut c_void);
            *h = 0;
            log_line("[shell] 已释放单实例锁（准备重启程序）");
        }
    }
}

/// 程序本体单实例锁：创建一个命名 Mutex，返回 true 表示本进程是唯一实例。
///
/// 关键点：返回的句柄必须**活到进程结束**，句柄一关锁就释放，第二个实例就能进来了。
/// 所以这里 `mem::forget` 掉，故意不释放 —— 进程退出时由系统回收。
///
/// 为什么用命名 Mutex 而不是端口/文件：句柄是内核对象，进程被强杀时系统自动释放，
/// 不会留下"锁文件残留导致再也起不来"的死局。
pub fn acquire_shell_single_instance() -> bool {
    unsafe {
        let name = wide("Global\\DshShellSingleInstance");
        let mtx = CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr());
        if mtx.is_null() {
            // 拿不到句柄：宁可允许启动，也不要因为锁机制本身故障而打不开程序
            log_line("[shell] 单实例锁创建失败，本次不限制多实例");
            return true;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            log_line("[shell] 检测到已有程序实例在运行，本次退出");
            return false;
        }
        // 句柄存进全局，进程存活期间一直持有；
        // 「重启程序」时通过 release_shell_single_instance 主动释放，
        // 让新进程能接管，而不是被自己的锁挡住。
        if let Ok(mut h) = SHELL_INSTANCE_HANDLE.lock() {
            *h = mtx as usize;
        }
        true
    }
}

/// 唤起调试后台：已存在则置顶并返回 true；不存在返回 false（由程序去 spawn）。
pub fn bring_to_front_if_exists() -> bool {
    unsafe {
        let cls = wide(WND_CLASS);
        let h = FindWindowW(cls.as_ptr(), std::ptr::null());
        if h.is_null() { return false; }
        ShowWindow(h, SW_SHOW);
        force_foreground(h);
        true
    }
}

/// 关闭调试后台：找到窗口所属进程并终止。
pub fn kill_existing() -> bool {
    unsafe {
        let cls = wide(WND_CLASS);
        let h = FindWindowW(cls.as_ptr(), std::ptr::null());
        if h.is_null() { return false; }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if pid == 0 { return false; }
        let proc = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if proc.is_null() { return false; }
        let ok = TerminateProcess(proc, 0) != 0;
        CloseHandle(proc);
        log_line(&format!("[debugger] kill_existing pid={} -> {}", pid, ok));
        ok
    }
}
/// 写日志到 runtime/debugger.log（程序是 GUI 进程，stderr 无人接收，必须落盘）
pub fn log_line(msg: &str) {
    let dir = project_root().join("runtime");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("debugger.log");
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs()).unwrap_or(0);
    let line = format!("[{}] {}\n", secs, msg);
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }

    // 【自动清理】日志不能无限膨胀。
    // 超过 2MB 就只保留末尾 512KB（约几千行，足够排查），
    // 否则调试后台长时间开着，日志会一直涨到几百 MB。
    trim_log_if_needed(&path, 2 * 1024 * 1024, 512 * 1024);
}

#[cfg(test)]
mod parse_log_ts_tests {
    use super::parse_log_ts;

    #[test]
    fn 正常格式能解析() {
        assert_eq!(parse_log_ts("[1796092022] 消息"), Some(1796092022));
    }

    #[test]
    fn 带空格也能解析() {
        assert_eq!(parse_log_ts("[ 1796092022 ] x"), Some(1796092022));
    }

    #[test]
    fn 没有方括号返回None() {
        assert_eq!(parse_log_ts("1796092022 消息"), None);
    }

    #[test]
    fn 没有右括号返回None() {
        assert_eq!(parse_log_ts("[1796092022 消息"), None);
    }

    #[test]
    fn 非数字返回None() {
        assert_eq!(parse_log_ts("[abc] 消息"), None);
    }

    #[test]
    fn 空字符串返回None() {
        assert_eq!(parse_log_ts(""), None);
    }

    #[test]
    fn 可读时间格式返回None() {
        // health.log 早期用过 [2026-11-25 14:38:45]，这种不该被当成 unix 秒
        assert_eq!(parse_log_ts("[2026-11-25 14:38:45] x"), None);
    }
}