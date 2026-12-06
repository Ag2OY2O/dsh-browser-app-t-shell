//! 环境变量编辑面板（A6-4 重做）。
//!
//! 设计要点（用户 2026-11-23 明确要求）：
//!  - **列表式**而不是逐个弹窗：一屏看到所有变量及其当前值
//!  - 每行右侧一个输入框 + 一个「清空」按钮
//!  - **留空 = 不改变**（不是清空！）
//!  - 点「清空」才重置该变量（真正删除，不是设成空串）
//!  - 有内容填入之前「确定」不可用
//!  - **只显示本项目自己的变量**，不碰也不展示别人的（含 EAC 的）
//!
//! 为什么不再显示 EAC_LAUNCHER_HOME：项目已与 EAC 解耦，界面上挂着它
//! 会把「历史耦合」暴露给用户，也会让人误以为还要依赖 EAC。

use std::ffi::c_void;

type Hwnd = *mut c_void;
type Hinstance = *mut c_void;
type Hmenu = *mut c_void;
type Bool = i32;

#[link(name = "user32")]
extern "system" {
    fn CreateWindowExW(ex: u32, cls: *const u16, t: *const u16, st: u32,
        x: i32, y: i32, w: i32, h: i32, parent: Hwnd, menu: Hmenu,
        inst: Hinstance, param: *mut c_void) -> Hwnd;
    fn DefWindowProcW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
    fn RegisterClassW(wc: *const WndClassW) -> u16;
    fn GetModuleHandleW(n: *const u16) -> Hinstance;
    fn ShowWindow(h: Hwnd, c: i32) -> Bool;
    fn UpdateWindow(h: Hwnd) -> Bool;
    fn IsWindow(h: Hwnd) -> Bool;
    fn DestroyWindow(h: Hwnd) -> Bool;
    fn EnableWindow(h: Hwnd, e: Bool) -> Bool;
    fn GetMessageW(m: *mut Msg, h: Hwnd, a: u32, b: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> Bool;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn PostQuitMessage(c: i32);
    fn PeekMessageW(m: *mut Msg, h: Hwnd, a: u32, b: u32, r: u32) -> Bool;
    fn IsDialogMessageW(h: Hwnd, m: *const Msg) -> Bool;
    fn GetDlgItem(h: Hwnd, id: i32) -> Hwnd;
    fn GetWindowTextW(h: Hwnd, s: *mut u16, n: i32) -> i32;
    fn SetWindowTextW(h: Hwnd, s: *const u16) -> Bool;
    fn SendMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
    fn GetSystemMetrics(i: i32) -> i32;
    fn SetFocus(h: Hwnd) -> Hwnd;
    fn GetWindowLongPtrW(h: Hwnd, i: i32) -> isize;
    fn SetWindowLongPtrW(h: Hwnd, i: i32, v: isize) -> isize;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateFontW(a: i32, b: i32, c: i32, d: i32, e: i32, f: u32, g: u32,
        h: u32, i: u32, j: u32, k: u32, l: u32, m: u32, n: *const u16) -> *mut c_void;
    fn GetStockObject(i: i32) -> *mut c_void;
    fn CreateSolidBrush(c: u32) -> *mut c_void;
    fn GetSysColor(i: i32) -> u32;
}

#[repr(C)]
struct WndClassW {
    style: u32,
    lpfn: Option<unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize>,
    cls_extra: i32, wnd_extra: i32,
    inst: Hinstance, icon: *mut c_void, cursor: *mut c_void,
    bg: *mut c_void, menu: *const u16, cls_name: *const u16,
}

#[repr(C)]
#[derive(Default)]
struct Msg { hwnd: Hwnd, msg: u32, wp: usize, lp: isize, time: u32, x: i32, y: i32 }

#[repr(C)]
struct CreateStruct {
    params: *mut c_void, inst: Hinstance, menu: Hmenu, parent: Hwnd,
    cy: i32, cx: i32, y: i32, x: i32, style: i32,
    name: *const u16, class: *const u16, ex: u32,
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_SETFOCUS: u32 = 0x0007;
const WM_CLOSE: u32 = 0x0010;
const WM_COMMAND: u32 = 0x0111;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
const WM_CTLCOLOREDIT: u32 = 0x0133;

const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_POPUP: u32 = 0x8000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_BORDER: u32 = 0x0080_0000;
const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
const ES_AUTOHSCROLL: u32 = 0x0080;
const SS_LEFT: u32 = 0x0000;
const SS_RIGHT: u32 = 0x0002;
const BS_PUSHBUTTON: u32 = 0x0000_0000;
const BS_DEFPUSHBUTTON: u32 = 0x0000_0001;

const GWLP: i32 = -21;
const EN_CHANGE: u16 = 0x0300;
const BN_CLICKED: u16 = 0;

/// 只属于本项目的变量。刻意不含 EAC_LAUNCHER_HOME / DSH_EAC_DATA_ROOT。
pub const OWN_VARS: [(&str, &str); 5] = [
    ("DSH_LOCAL_SHELL_KERNEL", "内核目录（最高优先，不设=用项目内 kernels/）"),
    ("DSH_LOCAL_SHELL_DATA_ROOT", "数据根（不设=项目内 data/）"),
    ("DSH_SHELL_BROWSER", "渲染浏览器路径（不设=系统默认浏览器）"),
    ("DSH_LOCAL_SHELL_PROFILE", "内核 profile（不设=web）"),
    ("DSH_LOCAL_SHELL_PORT", "内核端口（不设=3080）"),
];

const BASE_ID_EDIT: i32 = 9100;
const BASE_ID_CLEAR: i32 = 9200;
const IDC_OK: i32 = 9300;
const IDC_CANCEL: i32 = 9301;
const IDC_HINT: i32 = 9302;

const DLG_W: i32 = 900;
const ROW_H: i32 = 38;
const TOP: i32 = 62;

/// 一次编辑的结果
#[derive(Debug, Default)]
pub struct EditResult {
    /// 要设置的变量 (名称, 新值)
    pub set: Vec<(String, String)>,
    /// 要删除的变量名
    pub clear: Vec<String>,
}

struct State {
    result: EditResult,
    /// 每行输入框是否有内容（决定「确定」是否可用）
    dirty: Vec<bool>,
}

static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 显示编辑面板，返回用户的选择（阻塞到关闭）。
pub unsafe fn show(parent: Hwnd) -> Option<EditResult> {
    let inst = GetModuleHandleW(std::ptr::null());
    let cls = wide("DshEnvEditPanel");
    let wc = WndClassW {
        style: 0,
        lpfn: Some(wnd_proc),
        cls_extra: 0, wnd_extra: 0,
        inst,
        icon: std::ptr::null_mut(),
        cursor: std::ptr::null_mut(),
        bg: 16 as *mut c_void, // COLOR_BTNFACE + 1
        menu: std::ptr::null(),
        cls_name: cls.as_ptr(),
    };
    let _ = RegisterClassW(&wc);

    let n = OWN_VARS.len();
    let hgt = TOP + (n as i32) * ROW_H + 90;
    let sw = GetSystemMetrics(0);
    let sh = GetSystemMetrics(1);

    let st = Box::into_raw(Box::new(State {
        result: EditResult::default(),
        dirty: vec![false; n],
    }));
    DONE.store(false, std::sync::atomic::Ordering::Relaxed);

    let title = wide("编辑环境变量（本项目）");
    let h = CreateWindowExW(
        0, cls.as_ptr(), title.as_ptr(),
        WS_POPUP | WS_CAPTION | WS_SYSMENU,
        (sw - DLG_W) / 2, (sh - hgt) / 2, DLG_W, hgt,
        parent, std::ptr::null_mut(), inst, st as *mut c_void,
    );
    if h.is_null() {
        drop(Box::from_raw(st));
        return None;
    }

    if !parent.is_null() { EnableWindow(parent, 0); }
    ShowWindow(h, 5);
    UpdateWindow(h);

    let mut msg = Msg::default();
    loop {
        if IsWindow(h) == 0 { break; }
        let r = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
        if r <= 0 { break; }
        if IsDialogMessageW(h, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let mut d = Msg::default();
    while PeekMessageW(&mut d, std::ptr::null_mut(), 0x0012, 0x0012, 1) != 0 {}

    if !parent.is_null() { EnableWindow(parent, 1); }

    if !DONE.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    // 结果在 WM_DESTROY 前已拷出（见 TAKEN）
    TAKEN.lock().unwrap().take()
}

/// 确认后的结果快照（窗口销毁后仍可读）
static TAKEN: std::sync::Mutex<Option<EditResult>> = std::sync::Mutex::new(None);

unsafe fn state_ptr(h: Hwnd) -> *mut State {
    GetWindowLongPtrW(h, GWLP) as *mut State
}

/// 刷新「确定」按钮的可用性。
///
/// 用户明确要求：**只要有任意改动**（输入框填了内容，或某行被标记为「清空」），
/// 「确定」就应可用。点「清空」也算改动。
unsafe fn refresh_ok(h: Hwnd) {
    let p = state_ptr(h);
    if p.is_null() { return; }
    let has_input = (*p).dirty.iter().any(|x| *x);
    let has_clear = !(*p).result.clear.is_empty();
    let ok = GetDlgItem(h, IDC_OK);
    if !ok.is_null() {
        EnableWindow(ok, if has_input || has_clear { 1 } else { 0 });
    }
}

unsafe fn build(h: Hwnd, st: &State) {
    let inst = GetModuleHandleW(std::ptr::null());
    let face = wide("Microsoft YaHei UI");
    let font = CreateFontW(-15, 0, 0, 0, 400, 0, 0, 0, 134, 0, 0, 5, 0, face.as_ptr());
    let _ = &st.dirty;

    let mk = |cls: &str, txt: &str, style: u32, x: i32, y: i32,
                  w: i32, hh: i32, id: i32, ex: u32| -> Hwnd {
        let c = CreateWindowExW(ex, wide(cls).as_ptr(), wide(txt).as_ptr(), style,
            x, y, w, hh, h, id as Hmenu, inst, std::ptr::null_mut());
        if !c.is_null() && !font.is_null() { SendMessageW(c, 0x0030, font as usize, 1); }
        c
    };

    // 顶部说明 —— 明确语义，避免「留空是否清空」的歧义
    mk("STATIC", "只列出本项目自己的变量。留空 = 不做任何改动；要清除某个变量请点它右侧的「清空」。",
        0x50000000, 20, 16, DLG_W - 40, 22, 0, 0);
    mk("STATIC", "变量名", 0x50000000, 20, 42, 300, 20, 0, 0);
    mk("STATIC", "当前值", 0x50000000, 330, 42, 260, 20, 0, 0);
    mk("STATIC", "新值（留空不改）", 0x50000000, 600, 42, 170, 20, 0, 0);

    for (i, (name, _desc)) in OWN_VARS.iter().enumerate() {
        let y = TOP + (i as i32) * ROW_H;
        let cur = std::env::var(name).unwrap_or_default();
        let shown = if cur.is_empty() { "（未设置）".to_string() } else { cur };

        mk("STATIC", name, 0x50000000, 20, y + 6, 300, 22, 0, 0);
        mk("STATIC", &shown, 0x50000000, 330, y + 6, 260, 22, 0, 0);
        mk("EDIT", "", 0x50000000 | WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL,
            600, y + 2, 170, 26, BASE_ID_EDIT + i as i32, WS_EX_CLIENTEDGE);
        mk("BUTTON", "清空", 0x50000000 | WS_TABSTOP | BS_PUSHBUTTON,
            782, y + 2, 70, 26, BASE_ID_CLEAR + i as i32, 0);
    }

    // 底部按钮 —— 居中（用户指出的 bug：原来贴右边缘，取消被截断）
    let by = TOP + (OWN_VARS.len() as i32) * ROW_H + 16;
    let bw = 120;
    let gap = 24;
    let total = bw * 2 + gap;
    let x0 = (DLG_W - total) / 2;

    mk("STATIC", "（「确定」仅在存在改动时可用）", 0x50000000, 20, by + 6, 400, 22, IDC_HINT, 0);
    let ok = mk("BUTTON", "确定", 0x50000000 | WS_TABSTOP | BS_DEFPUSHBUTTON,
        x0, by, bw, 36, IDC_OK, 0);
    if !ok.is_null() { EnableWindow(ok, 0); } // 初始禁用：无输入
    mk("BUTTON", "取消", 0x50000000 | WS_TABSTOP | BS_PUSHBUTTON,
        x0 + bw + gap, by, bw, 36, IDC_CANCEL, 0);
}

fn ui_font() -> *mut c_void {
    unsafe {
        let face = wide("Microsoft YaHei UI");
        CreateFontW(-15, 0, 0, 0, 400, 0, 0, 0, 134, 0, 0, 5, 0, face.as_ptr())
    }
}

fn face_brush() -> *mut c_void {
    static CACHE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    unsafe {
        let v = CACHE.load(std::sync::atomic::Ordering::Relaxed);
        if v != 0 { return v as *mut c_void; }
        let c = GetSysColor(15);
        let b = CreateSolidBrush(c);
        CACHE.store(b as usize, std::sync::atomic::Ordering::Relaxed);
        b
    }
}

unsafe extern "system" fn wnd_proc(h: Hwnd, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_CREATE => {
            let cs = &*(lp as *const CreateStruct);
            SetWindowLongPtrW(h, GWLP, cs.params as isize);
            if let Some(st) = (cs.params as *mut State).as_ref() {
                build(h, st);
            }
            0
        }
        WM_COMMAND => {
            let id = (wp & 0xFFFF) as i32;
            let code = ((wp >> 16) & 0xFFFF) as u16;
            let p = state_ptr(h);

            // 输入框变化 → 更新 dirty 并刷新「确定」
            if code == EN_CHANGE && (BASE_ID_EDIT..BASE_ID_EDIT + 20).contains(&id) {
                let i = (id - BASE_ID_EDIT) as usize;
                let c = GetDlgItem(h, id);
                if !c.is_null() && !p.is_null() {
                    let mut buf = [0u16; 4];
                    let n = GetWindowTextW(c, buf.as_mut_ptr(), 4);
                    let nonempty = n > 0;
                    let st = &mut *p;
                    if i < st.dirty.len() {
                        st.dirty[i] = nonempty;
                    }
                    refresh_ok(h);
                }
                return 0;
            }

            if code != BN_CLICKED { return 0; }

            // 「清空」某行 → **只做标记，不立即执行**（用户 2026-11-23 明确要求：
            // 任何修改都要点「确定」后才生效）。再次点击可撤销标记。
            if (BASE_ID_CLEAR..BASE_ID_CLEAR + 20).contains(&id) {
                let i = (id - BASE_ID_CLEAR) as usize;
                if !p.is_null() && i < OWN_VARS.len() {
                    let name = OWN_VARS[i].0.to_string();
                    let btn = GetDlgItem(h, id);
                    let editing = GetDlgItem(h, BASE_ID_EDIT + i as i32);

                    if (*p).result.clear.contains(&name) {
                        // 已标记 → 撤销
                        (*p).result.clear.retain(|x| x != &name);
                        if !btn.is_null() {
                            let t = wide("清空");
                            SetWindowTextW(btn, t.as_ptr());
                        }
                        if !editing.is_null() { EnableWindow(editing, 1); }
                    } else {
                        // 标记为待清除；同时清掉该行输入框内容并禁用编辑
                        // （避免「既清空又设新值」的语义冲突）
                        (*p).result.clear.push(name.clone());
                        (*p).result.set.retain(|(n, _)| n != &name);
                        { let st = &mut *p; if i < st.dirty.len() { st.dirty[i] = false; } }
                        if !btn.is_null() {
                            let t = wide("撤销清空");
                            SetWindowTextW(btn, t.as_ptr());
                        }
                        if !editing.is_null() {
                            let empty = wide("");
                            SetWindowTextW(editing, empty.as_ptr());
                            EnableWindow(editing, 0);
                        }
                    }
                    refresh_ok(h);
                }
                return 0;
            }

            if id == IDC_OK {
                if !p.is_null() {
                    for (i, (name, _)) in OWN_VARS.iter().enumerate() {
                        let e = GetDlgItem(h, BASE_ID_EDIT + i as i32);
                        if e.is_null() { continue; }
                        let mut buf = vec![0u16; 2048];
                        let n = GetWindowTextW(e, buf.as_mut_ptr(), 2048);
                        let v = String::from_utf16_lossy(&buf[..n.max(0) as usize]).trim().to_string();
                        if !v.is_empty() {
                            // 清空列表里移除同名项（用户改为设置）
                            (*p).result.clear.retain(|x| x != name);
                            (*p).result.set.push((name.to_string(), v));
                        }
                    }
                    let snapshot = EditResult {
                        set: (*p).result.set.clone(),
                        clear: (*p).result.clear.clone(),
                    };
                    // 用户要求：点「确定」后先列出本次全部修改，二次确认才执行。
                    // 确认框就建在本对话框之上，取消则留在面板里继续编辑。
                    if !confirm_changes(h, &snapshot) {
                        return 0;
                    }
                    TAKEN.lock().unwrap().replace(snapshot);
                    DONE.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                DestroyWindow(h);
                return 0;
            }

            if id == IDC_CANCEL {
                DONE.store(false, std::sync::atomic::Ordering::Relaxed);
                DestroyWindow(h);
                return 0;
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            let dc = wp as *mut c_void;
            #[link(name = "gdi32")]
            extern "system" {
                fn SetBkMode(dc: *mut c_void, m: i32) -> i32;
            }
            SetBkMode(dc, 1);
            face_brush() as isize
        }
        WM_SETFOCUS => {
            let e = GetDlgItem(h, BASE_ID_EDIT);
            if !e.is_null() { SetFocus(e); }
            0
        }
        WM_CLOSE => { DestroyWindow(h); 0 }
        WM_DESTROY => {
            let p = state_ptr(h);
            if !p.is_null() {
                SetWindowLongPtrW(h, GWLP, 0);
                drop(Box::from_raw(p));
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// 二次确认：列出本次全部修改，用户同意才返回 true。
///
/// 为什么单独列：用户可能一边清一边设，散在界面里看不全。
/// 在这里一次性摊开「将设置 X=Y」「将清除 Z」，比让用户自己回忆更可靠。
unsafe fn confirm_changes(parent: Hwnd, r: &EditResult) -> bool {
    if r.set.is_empty() && r.clear.is_empty() {
        return false; // 没有改动，不该走到这
    }
    let mut detail = String::from("本次将执行以下修改：\r\n\r\n");
    for (k, v) in &r.set {
        detail.push_str(&format!("  · 设置 {} = {}\r\n", k, v));
    }
    for k in &r.clear {
        detail.push_str(&format!("  · 清除 {}（从注册表删除）\r\n", k));
    }
    detail.push_str("\r\n这些改动只影响【当前用户】的环境变量（HKCU\\Environment）。\r\n");
    detail.push_str("新开的程序会看到新值；已运行的程序不受影响。\r\n\r\n确认执行吗？");

    // 复用 confirm 模块的二级确认（无关键词）
    let spec = crate::confirm::ConfirmSpec {
        title: "确认修改环境变量".to_string(),
        body: detail,
        keyword: None,
    };
    matches!(
        crate::confirm::confirm(parent, spec),
        crate::confirm::ConfirmResult::Ok
    )
}

/// 真正删除用户级环境变量（REG delete，不是 setx 设空）。
pub fn delete_user_env(name: &str) -> Result<String, String> {
    use std::process::Command;
    let mut cmd = Command::new("reg");
    cmd.args(["delete", "HKCU\\Environment", "/v", name, "/f"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("无法运行 reg：{}", e))?;
    if out.status.success() {
        Ok(format!("已清除 {}", name))
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("reg delete 失败：{}", err.trim()))
    }
}

/// 写用户级环境变量（setx：处理类型 + 广播变更）。
pub fn set_user_env(name: &str, value: &str) -> Result<String, String> {
    use std::process::Command;
    let escaped = value.replace('"', "\\\"");
    let script = format!(
        r#"setx {} "{}" | Out-Null; if ($LASTEXITCODE -eq 0) {{ 'OK' }} else {{ 'FAIL:' + $LASTEXITCODE }}"#,
        name, escaped
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("无法运行 setx：{}", e))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if stdout.contains("OK") {
        Ok(format!("已设置 {} = {}", name, value))
    } else {
        Err(format!("setx 失败：{}", stdout.trim()))
    }
}
