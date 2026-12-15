//! 「管理 dsh 命令」对话框（A6-8）。
//!
//! 设计来源：官方 Desktop 的同名功能。核心逻辑直接复用官方
//! \`command-manager.js\`（零依赖，已搬入 src/shell/vendor/），
//! 本模块只负责界面与调用。
//!
//! 为什么不自己实现 PATH 读写：官方那套有所有权追踪、PATH 原本不存在时的
//! 恢复、重复项幂等、互斥锁、指纹校验 —— 自己重写极易破坏用户环境。
//!
//! 【安全底线】不静默改 PATH。所有会改环境的操作都要用户点按钮才执行，
//! 按钮可用性按当前状态决定（例如环境已就绪时「安装」不可点），
//! 避免用户在不需要的时候误触。

use std::ffi::c_void;

type Hwnd = *mut c_void;
type Hinstance = *mut c_void;
type Hmenu = *mut c_void;
type Bool = i32;

#[link(name = "user32")]
extern "system" {
    fn CreateWindowExW(
        ex: u32, class: *const u16, title: *const u16, style: u32,
        x: i32, y: i32, w: i32, h: i32,
        parent: Hwnd, menu: Hmenu, inst: Hinstance, param: *mut c_void,
    ) -> Hwnd;
    fn DefWindowProcW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
    fn RegisterClassW(wc: *const WndClassW) -> u16;
    fn GetModuleHandleW(name: *const u16) -> Hinstance;
    fn ShowWindow(h: Hwnd, cmd: i32) -> Bool;
    fn UpdateWindow(h: Hwnd) -> Bool;
    fn IsWindow(h: Hwnd) -> Bool;
    fn EnableWindow(h: Hwnd, enable: Bool) -> Bool;
    fn DestroyWindow(h: Hwnd) -> Bool;
    fn SetWindowTextW(h: Hwnd, s: *const u16) -> Bool;
    fn GetDlgItem(h: Hwnd, id: i32) -> Hwnd;
    fn SendMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
    fn GetSystemMetrics(i: i32) -> i32;
    fn GetClientRect(h: Hwnd, r: *mut Rect) -> Bool;
    fn MoveWindow(h: Hwnd, x: i32, y: i32, w: i32, hh: i32, repaint: Bool) -> Bool;
    fn GetMessageW(msg: *mut Msg, h: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> Bool;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn IsDialogMessageW(dlg: Hwnd, msg: *const Msg) -> Bool;
    fn PeekMessageW(msg: *mut Msg, h: Hwnd, min: u32, max: u32, remove: u32) -> Bool;
    fn GetWindowLongPtrW(h: Hwnd, idx: i32) -> isize;
    fn SetWindowLongPtrW(h: Hwnd, idx: i32, val: isize) -> isize;
    fn SetFocus(h: Hwnd) -> Hwnd;
    fn PostMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> Bool;
}

#[link(name = "gdi32")]
extern "system" {
    fn GetStockObject(i: i32) -> *mut c_void;
    fn CreateSolidBrush(c: u32) -> *mut c_void;
    fn DeleteObject(o: *mut c_void) -> Bool;
    fn GetSysColor(idx: i32) -> u32;
}

#[repr(C)]
struct WndClassW {
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: Hinstance,
    h_icon: *mut c_void,
    h_cursor: *mut c_void,
    hbr_background: *mut c_void,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
}

#[repr(C)]
#[derive(Default)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    pt_x: i32,
    pt_y: i32,
}

#[repr(C)]
struct CreateStruct {
    create_params: *mut c_void,
    h_instance: Hinstance,
    h_menu: Hmenu,
    hwnd_parent: Hwnd,
    cy: i32,
    cx: i32,
    y: i32,
    x: i32,
    style: i32,
    lpsz_name: *const u16,
    lpsz_class: *const u16,
    dw_ex_style: u32,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_SETFOCUS: u32 = 0x0007;
const WM_CLOSE: u32 = 0x0010;
const WM_COMMAND: u32 = 0x0111;
const WM_CTLCOLORSTATIC: u32 = 0x0138;

const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_POPUP: u32 = 0x8000_0000;
// 【D4】可缩放窗口：WS_THICKFRAME 允许拖边框改变大小，WS_MAXIMIZEBOX 允许最大化。
// 后台窗口一直有这两项，托盘对话框原来没有，所以尺寸写死、用户没法放大看长文本。
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const WM_SIZE: u32 = 0x0005;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
const ES_MULTILINE: u32 = 0x0004;
const ES_READONLY: u32 = 0x0800;
const ES_AUTOVSCROLL: u32 = 0x0040;
const SS_LEFT: u32 = 0x0000;
const BS_PUSHBUTTON: u32 = 0x0000_0000;
const BS_DEFPUSHBUTTON: u32 = 0x0000_0001;
const BN_CLICKED: u16 = 0;

const GWLP_USERDATA: i32 = -21;

/// 用户的选择（0=无 1=安装/修复 2=移除）。
/// 用全局原子量传值，因为窗口销毁时状态盒已释放，拿不到 Box 里的字段。
static TAKEN_CHOICE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }

const IDC_INFO: i32 = 7101;
/// 【D4】状态区：一行大字说明当前是「已安装 / 需修复 / 未安装」。
const IDC_STATUS: i32 = 7100;
const IDC_BTN_INSTALL: i32 = 7110;
const IDC_BTN_REPAIR: i32 = 7111;
const IDC_BTN_REMOVE: i32 = 7112;
const IDC_BTN_CLOSE: i32 = 7113;

// 【D4】尺寸对齐调试后台那套（780x760）：原来 680x520 又小又挤，
// 正文全塞在一个只读框里，用户评价「好丑」「有点小」。
// 现在与之保持一致，并且可缩放（WS_THICKFRAME），布局在 WM_SIZE 里重排。
const DLG_W: i32 = 780;
const DLG_H: i32 = 760;

/// 官方脚本 inspect 返回的状态
#[derive(Debug, Default, Clone)]
pub struct CmdState {
    pub directory: String,
    pub owned_directory: String,
    pub active_command: String,
    pub managed: bool,
    pub available: bool,
    pub fingerprint: String,
}

impl CmdState {
    /// 目录里的 dsh.cmd 是否真实存在。
    ///
    /// 官方脚本只返回一个 available（= PATH 有登记 **且** 文件存在），
    /// 两个条件合并了，看不出到底缺哪个。这里自己再查一次文件，
    /// 把故障说清楚 —— 用户看到「需要修复」时应该知道是哪里出问题。
    pub fn launcher_exists(&self) -> bool {
        !self.directory.is_empty()
            && std::path::Path::new(&self.directory).join("dsh.cmd").is_file()
    }

    /// 故障细分；没有故障返回 None。
    pub fn failure_detail(&self) -> Option<&'static str> {
        if !self.managed || self.available {
            return None;
        }
        if self.launcher_exists() {
            Some("命令文件还在，但 PATH 里的登记已经失效。点「修复」重新登记即可。")
        } else {
            Some("PATH 里还有登记，但命令文件已经不见了（程序可能被移动或删除）。\n点「修复」按当前路径重新登记，或点「移除」清掉残留登记。")
        }
    }
}

/// 用户在对话框里选了哪个操作。关闭对话框时带出去，由调用方执行。
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Chosen {
    /// 什么都没选（直接关掉）
    None,
    /// 安装（未装时）/ 修复（已装但失效时）—— 底层是同一个 install
    Install,
    /// 移除
    Remove,
}

struct DlgState {
    state: CmdState,
    /// 详情文本（已按 C 方案组织：状态 + 路径 + 冲突提示 + 影响说明）
    detail: String,
    /// 用户的最终选择
    chosen: Chosen,
}

/// 生成 C 方案要求的详情文本。
///
/// 用户选的方案 C = 老实说明 + 检测到冲突时额外警告。
/// 特别注意：本机不实际安装（用户正在用官方桌面端工作）。
pub fn build_detail(st: &CmdState) -> String {
    let mut out = String::new();

    // ① 总体状态
    let headline = if st.managed {
        if st.available { "Desktop 命令已安装。" } else { "Desktop 命令需要修复。" }
    } else {
        "本项目的 dsh 命令尚未添加到终端。"
    };
    out.push_str(headline);
    out.push_str("\r\n\r\n");

    // ② 两条路径
    out.push_str(&format!("本项目的命令目录：\r\n  {}\r\n\r\n", st.directory));
    if !st.active_command.is_empty() {
        out.push_str(&format!("当前终端里的 dsh 指向：\r\n  {}\r\n\r\n", st.active_command));
    } else {
        out.push_str("当前终端里找不到 dsh 命令。\r\n\r\n");
    }

    // ③ 冲突提示（方案 C 的核心）—— 只在确实指向别处时才说
    if !st.active_command.is_empty() && !st.managed {
        let ours = st.directory.replace('/', "\\").to_lowercase();
        let theirs = st.active_command.replace('/', "\\").to_lowercase();
        if !theirs.starts_with(&ours) {
            out.push_str("注意：终端里的 dsh 目前指向上方那个路径，不是本项目。\r\n");
            out.push_str("如果安装，本项目的目录会被插到 PATH 最前面，dsh 将改用本项目内核；\r\n");
            out.push_str("原命令会保留在 PATH 中（优先级降低），随时可以通过「移除」恢复。\r\n\r\n");
        }
    }

    // ④ 故障细分：managed 但 available=false 时要说明到底缺什么
    // 官方只给一个合并的 available，这里自己再查文件，把两种故障分开讲
    if let Some(fd) = st.failure_detail() {
        out.push_str("── 故障诊断 ──\r\n");
        out.push_str(fd);
        out.push_str("\r\n\r\n");
    }

    // ⑤ 装了之后会怎样（用户最关心的问题，写清楚）
    if !st.managed {
        out.push_str("── 安装会改变什么 ──\r\n");
        out.push_str("只会改当前的用户级 PATH（注册表 HKCU\\Environment），\r\n");
        out.push_str("把上面的目录插到最前面，改动 1 条记录。\r\n");
        out.push_str("· 官方桌面端本身不受影响（它不走 PATH）\r\n");
        out.push_str("· 官方安装的 dsh 文件不会被改动，只是优先级降低\r\n");
        out.push_str("· 任何时候点「移除」都能恢复原状\r\n");
    }

    out
}

/// 显示管理对话框（阻塞到关闭），返回用户的选择。
///
/// 本函数不改任何东西 —— 只收集意图。真正的 install/remove 由调用方
/// 在拿到返回值、并且用户二次确认之后才执行（PATH 是不可逆环境改动）。
pub unsafe fn show(parent: Hwnd, st: CmdState) -> Chosen {
    let inst = GetModuleHandleW(std::ptr::null());
    let cls = wide("DshCommandDialog");
    let wc = WndClassW {
        style: 0,
        lpfn_wnd_proc: Some(wnd_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: inst,
        h_icon: std::ptr::null_mut(),
        h_cursor: std::ptr::null_mut(),
        hbr_background: (15 + 1) as *mut c_void, // COLOR_BTNFACE + 1
        lpsz_menu_name: std::ptr::null(),
        lpsz_class_name: cls.as_ptr(),
    };
    let _ = RegisterClassW(&wc);

    let detail = build_detail(&st);
    let box_state = Box::new(DlgState { state: st, detail, chosen: Chosen::None });
    let ptr = Box::into_raw(box_state);

    let sw = GetSystemMetrics(0);
    let sh = GetSystemMetrics(1);
    // 【D4】尺寸对齐调试后台（780x760），并支持拖边框缩放。
    //
    // 小屏要能装下：GetSystemMetrics 给的是**屏幕**尺寸，但任务栏会吃掉底部一条，
    // 所以按「屏幕高 - 120」留出标题栏 + 任务栏的余量（实测 1440x900 屏上
    // 760 的窗口 + 标题栏会顶到任务栏，按钮行被遮住）。
    let w = DLG_W.min(sw - 80);
    let hgt = DLG_H.min(sh - 120).max(420);
    let title = wide("管理 dsh 命令");
    let h = CreateWindowExW(
        0, cls.as_ptr(), title.as_ptr(),
        WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MAXIMIZEBOX,
        (sw - w) / 2, (sh - hgt) / 2, w, hgt,
        parent, std::ptr::null_mut(), inst, ptr as *mut c_void,
    );
    if h.is_null() {
        drop(Box::from_raw(ptr));
        return Chosen::None;
    }

    if !parent.is_null() { EnableWindow(parent, 0); }
    ShowWindow(h, 5);
    UpdateWindow(h);
    // 【D4】WM_CREATE 里那次 layout 用的是「窗口还没显示」时的客户区，
    // 尺寸不准（实测按钮会摆到客户区外）。显示完再排一次，这次拿到的是真实客户区。
    layout(h);

    let mut msg = Msg::default();
    let mut chosen = Chosen::None;
    loop {
        if IsWindow(h) == 0 {
            // 窗口已销毁，状态盒也在 WM_DESTROY 里释放了。
            // 选择值必须在销毁前存进全局槽，这里取出来。
            chosen = match TAKEN_CHOICE.load(std::sync::atomic::Ordering::Relaxed) {
                1 => Chosen::Install,
                2 => Chosen::Remove,
                _ => Chosen::None,
            };
            break;
        }
        let r = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
        if r <= 0 { break; }
        if IsDialogMessageW(h, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // 清掉本线程残留的 WM_QUIT，否则主窗口消息循环会退出（confirm.rs 踩过的坑）
    const WM_QUIT_MSG: u32 = 0x0012;
    const PM_REMOVE: u32 = 0x0001;
    let mut drain = Msg::default();
    while PeekMessageW(&mut drain, std::ptr::null_mut(), WM_QUIT_MSG, WM_QUIT_MSG, PM_REMOVE) != 0 {}

    if !parent.is_null() { EnableWindow(parent, 1); }
    chosen
}

unsafe fn state_ref(h: Hwnd) -> Option<&'static DlgState> {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut DlgState;
    if p.is_null() { None } else { Some(&*p) }
}

/// 【D4】按窗口当前大小重排所有控件。
///
/// 为什么单独抽出来：窗口现在可缩放（WS_THICKFRAME），
/// 拖边框时要跟着重算；写死在 build 里就只能在初始尺寸下正确。
unsafe fn layout(h: Hwnd) {
    let mut rc = Rect { left: 0, top: 0, right: 0, bottom: 0 };
    GetClientRect(h, &mut rc);
    layout_size(h, rc.right - rc.left, rc.bottom - rc.top);
}

/// 用**系统给的确切客户区尺寸**重排。
///
/// 【为什么需要单独一个函数】GetClientRect 在窗口还没最终定型时返回的是旧值：
/// 实测窗口已显示 760 高、客户区 721，但某次 layout 里读到 752（差 31），
/// 按钮按 752 排，画出来就超到客户区外 7px。
/// WM_SIZE 的 lParam 低 16 位/高 16 位是系统算好的**权威**客户区宽高，用它绝不会错。
unsafe fn layout_size(h: Hwnd, cw: i32, ch: i32) {
    if cw <= 0 || ch <= 0 { return; }

    let margin = 20;
    let inner_w = cw - margin * 2;

    // 分区高度：状态块(固定 92) + 详情框(自适应) + 按钮行(48)
    let status_h = 92;
    let detail_y = margin + status_h + 10;
    // 【D4】详情框 + 间距 + 按钮 + 底部留白 必须等于客户区高度：
    //   detail_y + detail_h + 8 + 34 + margin = ch
    // 反推 detail_h，让按钮下沿距客户区底留一个 margin（20px），视觉上不贴边。
    //
    // 【曾经算错的坑】之前把「相对窗口顶的坐标」和「客户区高度」直接相减，
    // 得出「溢出 7px」的错误结论。实际客户区底(相对窗口顶) = 标题栏(31) + 客户区高(721) = 752。
    // 两个参照系不能混用 —— 现在统一在客户区坐标系里算，不再碰窗口绝对坐标。
    let detail_h = (ch - detail_y - 8 - 34 - margin).max(120);

    if let Some(c) = non_null(GetDlgItem(h, IDC_STATUS)) {
        MoveWindow(c, margin, margin, inner_w, status_h, 1);
    }
    if let Some(c) = non_null(GetDlgItem(h, IDC_INFO)) {
        MoveWindow(c, margin, detail_y, inner_w, detail_h, 1);
    }

    // 按钮行紧贴详情框下沿（不用 ch 反推，避免客户区高度取错时掉到窗口外）
    let by = detail_y + detail_h + 8;
    let bw = 112;
    let gap = 12;
    // 从右往左排：关闭固定最右，其余按「修复/移除/安装」的逆序往左递推。
    // 顺序与 build() 里创建顺序相反，保证视觉上是 [安装] [关闭] 这种自然排布。
    let mut x = cw - margin - bw;
    for id in [IDC_BTN_CLOSE, IDC_BTN_REMOVE, IDC_BTN_REPAIR, IDC_BTN_INSTALL] {
        if !button_visible(h, id) { continue; }
        if let Some(c) = non_null(GetDlgItem(h, id)) {
            MoveWindow(c, x, by, bw, 34, 1);
            x -= bw + gap;
        }
    }
}

unsafe fn non_null(h: Hwnd) -> Option<Hwnd> { if h.is_null() { None } else { Some(h) } }

/// 某个按钮在当前状态下是否应该显示。
///
/// 【为什么用函数而不是 Vec】layout() 在拖动窗口时会被 WM_SIZE 高频调用，
/// 每次构造 Vec 都是无谓的堆分配。直接按 id 判断，零分配。
unsafe fn button_visible(h: Hwnd, id: i32) -> bool {
    if id == IDC_BTN_CLOSE { return true; }
    let Some(st) = state_ref(h) else { return id == IDC_BTN_CLOSE };
    match id {
        IDC_BTN_INSTALL => !st.state.managed,
        IDC_BTN_REMOVE => st.state.managed,
        IDC_BTN_REPAIR => st.state.managed && !st.state.available,
        _ => false,
    }
}

unsafe fn build(h: Hwnd, st: &DlgState) {
    let inst = GetModuleHandleW(std::ptr::null());
    let font = make_font();
    // 状态早已由 WM_CREATE 存进 GWLP_USERDATA，layout/button_visible 直接读，
    // 不再另设全局裸指针（那在多线程下是 UB）。

    // ① 状态区：大字标题 + 副标题（原来这些东西混在正文里，看不出重点）
    let headline = if st.state.managed {
        if st.state.available { "Desktop 命令已安装" } else { "Desktop 命令需要修复" }
    } else {
        "本项目的 dsh 命令尚未添加到终端"
    };
    let status = CreateWindowExW(
        0, wide("STATIC").as_ptr(), wide(headline).as_ptr(),
        WS_CHILD | WS_VISIBLE | SS_LEFT,
        20, 20, 700, 92, h, IDC_STATUS as Hmenu,
        inst, std::ptr::null_mut(),
    );
    if !status.is_null() { SendMessageW(status, 0x0030, font as usize, 1); }

    // ② 详情区：只读多行 EDIT（路径 + 影响说明，内容可能很长，保留滚动条）
    let info = CreateWindowExW(
        WS_EX_CLIENTEDGE, wide("EDIT").as_ptr(), wide(&st.detail).as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL,
        20, 122, 700, 500, h, IDC_INFO as Hmenu, inst, std::ptr::null_mut(),
    );
    if !info.is_null() { SendMessageW(info, 0x0030, font as usize, 1); }

    // ③ 按钮：按真实状态显示（未装→[安装][关闭] / 已装可用→[移除][关闭] / 已装失效→[修复][移除][关闭]）
    let mk = |label: &str, id: i32, enabled: bool, default: bool| {
        let c = CreateWindowExW(
            0, wide("BUTTON").as_ptr(), wide(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP
                | if default { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON },
            0, 0, 112, 34, h, id as Hmenu, inst, std::ptr::null_mut(),
        );
        if !c.is_null() {
            SendMessageW(c, 0x0030, font as usize, 1);
            if !enabled { EnableWindow(c, 0); }
        }
        c
    };
    if !st.state.managed {
        mk("安装", IDC_BTN_INSTALL, true, false);
    } else if st.state.available {
        mk("移除", IDC_BTN_REMOVE, true, false);
    } else {
        mk("修复", IDC_BTN_REPAIR, true, false);
        mk("移除", IDC_BTN_REMOVE, true, false);
    }
    mk("关闭", IDC_BTN_CLOSE, true, true);

    // 位置统一交给 layout（初始尺寸与后续缩放走同一套算法）
    layout(h);
}

fn make_font() -> *mut c_void {
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateFontW(
            h: i32, w: i32, esc: i32, orient: i32, weight: i32,
            italic: u32, underline: u32, strike: u32, charset: u32,
            out_prec: u32, clip_prec: u32, quality: u32, pitch: u32,
            face: *const u16,
        ) -> *mut c_void;
    }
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
        let color = GetSysColor(15); // COLOR_BTNFACE
        let b = CreateSolidBrush(color);
        CACHE.store(b as usize, std::sync::atomic::Ordering::Relaxed);
        b
    }
}

unsafe extern "system" fn wnd_proc(h: Hwnd, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_CREATE => {
            let cs = &*(l as *const CreateStruct);
            let p = cs.create_params as *mut DlgState;
            SetWindowLongPtrW(h, GWLP_USERDATA, p as isize);
            if let Some(st) = p.as_ref() { build(h, st); }
            0
        }
        WM_SIZE => {
            // 【D4】窗口尺寸变化（拖边框/最大化）时重排。
            // 没有这一条的话，layout 只在 WM_CREATE 跑一次，
            // 那时窗口还没最终定位，按钮会按错的客户区高度摆放（实测溢出到屏幕外）。
            //
            // 防护：WM_CREATE 期间也会收到 WM_SIZE，此时 build() 还没跑完、
            // 控件都还不存在。用 GWLP_USERDATA 是否已设置来判断「窗口已初始化」，
            // 没设置就直接跳过（layout 里 GetDlgItem 会拿到空句柄，但那是无谓开销）。
            if GetWindowLongPtrW(h, GWLP_USERDATA) != 0 {
                // lParam 低 16 位 = 客户区宽，高 16 位 = 客户区高（系统算好的，最准）
                let cw = (l & 0xFFFF) as i32;
                let ch = ((l >> 16) & 0xFFFF) as i32;
                layout_size(h, cw, ch);
            }
            0
        }
        WM_COMMAND => {
            let id = (w & 0xFFFF) as i32;
            let code = ((w >> 16) & 0xFFFF) as u16;
            if code == BN_CLICKED {
                // 先记下选择再关窗 —— 关窗后状态盒就释放了。
                // 真正的 install/remove 由调用方执行（本对话框只收集意图）。
                let code_val: u8 = match id {
                    IDC_BTN_INSTALL | IDC_BTN_REPAIR => 1, // 两者都是 install
                    IDC_BTN_REMOVE => 2,
                    _ => 0,
                };
                TAKEN_CHOICE.store(code_val, std::sync::atomic::Ordering::Relaxed);
                DestroyWindow(h);
            }
            0
        }
        WM_CTLCOLORSTATIC => {
            let dc = w as *mut c_void;
            SetBkModeRaw(dc, 1);
            face_brush() as isize
        }
        WM_SETFOCUS => {
            let b = GetDlgItem(h, IDC_BTN_CLOSE);
            if !b.is_null() { SetFocus(b); }
            0
        }
        WM_CLOSE => { DestroyWindow(h); 0 }
        WM_DESTROY => {
            let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut DlgState;
            if !p.is_null() {
                SetWindowLongPtrW(h, GWLP_USERDATA, 0);
                drop(Box::from_raw(p));
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

unsafe fn SetBkModeRaw(dc: *mut c_void, mode: i32) {
    #[link(name = "gdi32")]
    extern "system" {
        fn SetBkMode(dc: *mut c_void, mode: i32) -> i32;
    }
    SetBkMode(dc, mode);
}
