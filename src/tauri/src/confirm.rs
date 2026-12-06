//! 危险操作确认对话框（A6-3 三级确认模型）。
//!
//! 为什么单独成模块：确认框要自绘窗口 + 子控件 + 颜色控制 + 定时器，
//! 与 debugger.rs 的窗口逻辑彼此独立，混在 1900 行的文件里更难读。
//!
//! 为什么不用 MessageBoxW：它不支持输入框，而三级确认的核心正是
//! 让用户亲手输入关键词。点错一个「是」和打字输入 RESTART，误触成本差一个量级。

use std::ffi::c_void;

type Hwnd = *mut c_void;
type Hinstance = *mut c_void;
type Hmenu = *mut c_void;
type Bool = i32;

#[link(name = "user32")]
extern "system" {
    fn CreateWindowExW(
        ex_style: u32, class: *const u16, title: *const u16, style: u32,
        x: i32, y: i32, w: i32, h: i32,
        parent: Hwnd, menu: Hmenu, inst: Hinstance, param: *mut c_void,
    ) -> Hwnd;
    fn DefWindowProcW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
    fn RegisterClassW(wc: *const WndClassW) -> u16;
    fn GetModuleHandleW(name: *const u16) -> Hinstance;
    fn ShowWindow(h: Hwnd, cmd: i32) -> Bool;
    fn UpdateWindow(h: Hwnd) -> Bool;
    fn EnableWindow(h: Hwnd, enable: Bool) -> Bool;
    fn DestroyWindow(h: Hwnd) -> Bool;
    fn SetWindowTextW(h: Hwnd, s: *const u16) -> Bool;
    fn GetWindowTextW(h: Hwnd, s: *mut u16, n: i32) -> i32;
    fn GetDlgItem(h: Hwnd, id: i32) -> Hwnd;
    fn GetDlgCtrlID(h: Hwnd) -> i32;
    fn SetFocus(h: Hwnd) -> Hwnd;
    fn SetTimer(h: Hwnd, id: usize, ms: u32, cb: *const c_void) -> usize;
    fn KillTimer(h: Hwnd, id: usize) -> Bool;
    fn GetSystemMetrics(i: i32) -> i32;
    fn GetDC(h: Hwnd) -> *mut c_void;
    fn ReleaseDC(h: Hwnd, dc: *mut c_void) -> i32;
    fn SetTextColor(dc: *mut c_void, c: u32) -> u32;
    fn SetBkColor(dc: *mut c_void, c: u32) -> u32;
    fn SetBkMode(dc: *mut c_void, mode: i32) -> i32;
    fn GetMessageW(msg: *mut Msg, h: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> Bool;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn IsDialogMessageW(dlg: Hwnd, msg: *const Msg) -> Bool;
    fn InvalidateRect(h: Hwnd, r: *const c_void, erase: Bool) -> Bool;
    fn PostMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> Bool;
    fn IsWindow(h: Hwnd) -> Bool;
    fn PeekMessageW(msg: *mut Msg, h: Hwnd, min: u32, max: u32, remove: u32) -> Bool;
    // 【x64 必须用 Ptr 版本】
    // GetWindowLongW/SetWindowLongW 是 32 位 API：在 64 位进程里存指针会被截断，
    // 取回来就是野指针 → 解引用直接崩溃（实测 c000041d 用户回调内异常）。
    fn GetWindowLongPtrW(h: Hwnd, idx: i32) -> isize;
    fn SetWindowLongPtrW(h: Hwnd, idx: i32, val: isize) -> isize;
    fn LoadIconW(inst: Hinstance, name: *const u16) -> *mut c_void;
    fn BeginPaint(h: Hwnd, ps: *mut PaintStruct) -> *mut c_void;
    fn EndPaint(h: Hwnd, ps: *const PaintStruct) -> Bool;
    fn DrawIconEx(dc: *mut c_void, x: i32, y: i32, icon: *mut c_void, cx: i32, cy: i32, step: u32, brush: *mut c_void, flags: u32) -> Bool;
    fn CreateSolidBrushRef(c: u32) -> *mut c_void;
}

// 【关键】GetStockObject / CreateSolidBrush 属于 gdi32，不是 user32。
// 放错库的后果：运行时找不到入口点，刷子返回空 → STATIC 背景退回白色，
// 表现为正文后面一块白方块（实测踩过）。
#[link(name = "gdi32")]
extern "system" {
    fn GetStockObject(i: i32) -> *mut c_void;
    fn CreateSolidBrush(c: u32) -> *mut c_void;
    fn DeleteObject(o: *mut c_void) -> Bool;
    fn GetSysColor(idx: i32) -> u32;
}

// GDI 文本测量与字体
#[link(name = "gdi32")]
extern "system" {
    fn GetTextExtentPoint32W(dc: *mut c_void, s: *const u16, n: i32, sz: *mut Size) -> Bool;
    fn SelectObject(dc: *mut c_void, obj: *mut c_void) -> *mut c_void;
    fn CreateCompatibleDC(dc: *mut c_void) -> *mut c_void;
    fn DeleteDC(dc: *mut c_void) -> Bool;
}

#[link(name = "user32")]
extern "system" {
    fn DrawTextW(dc: *mut c_void, s: *const u16, n: i32, r: *mut Rect, fmt: u32) -> i32;
    fn SendMessageW(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
    fn CreateFontW(
        h: i32, w: i32, esc: i32, orient: i32, weight: i32,
        italic: u32, underline: u32, strike: u32, charset: u32,
        out_prec: u32, clip_prec: u32, quality: u32, pitch: u32,
        face: *const u16,
    ) -> *mut c_void;
    fn SendMessageA(h: Hwnd, m: u32, w: usize, l: isize) -> isize;
}

#[repr(C)]
#[derive(Default)]
struct Size { cx: i32, cy: i32 }

#[repr(C)]
#[derive(Default)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }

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
struct PaintStruct {
    hdc: *mut c_void,
    f_erase: Bool,
    rc_paint: [i32; 4],
    f_inc_update: Bool,
    f_restore: Bool,
    f_update: Bool,
    reserved: [u8; 32],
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

// ============ 控件 ID ============
const IDC_PROMPT: i32 = 5001;
const IDC_HINT: i32 = 5002;
const IDC_INPUT: i32 = 5003;
const IDC_ERR: i32 = 5004;
const IDC_OK: i32 = 5010;
const IDC_CANCEL: i32 = 5011;

// ============ 消息与样式 ============
const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_PAINT: u32 = 0x000F;
const WM_SETFOCUS: u32 = 0x0007;
const WM_CLOSE: u32 = 0x0010;
const WM_COMMAND: u32 = 0x0111;
const WM_TIMER: u32 = 0x0113;
const WM_CTLCOLOREDIT: u32 = 0x0133;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
const EN_CHANGE: u16 = 0x0300;
const BN_CLICKED: u16 = 0;

const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_POPUP: u32 = 0x8000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
const ES_AUTOHSCROLL: u32 = 0x0080;
const ES_LEFT: u32 = 0x0000;
const SS_LEFT: u32 = 0x0000;
const BS_PUSHBUTTON: u32 = 0x0000_0000;
const BS_DEFPUSHBUTTON: u32 = 0x0000_0001;

const TIMER_ERR_HIDE: usize = 1;
const GWLP_USERDATA: i32 = -21;

/// COLORREF = 0x00BBGGRR（注意不是 RGB 顺序）
const CLR_RED: u32 = 0x0000_00D7;
const CLR_GREEN: u32 = 0x0022_9A22;
const CLR_BLACK: u32 = 0x0000_0000;

/// 一次确认请求
pub struct ConfirmSpec {
    pub title: String,
    pub body: String,
    /// 要求输入的关键词；None = 二级确认（是/否）
    pub keyword: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum ConfirmResult {
    Ok,
    Cancel,
}

/// 对话框运行时状态。Box 分配，指针存 GWLP_USERDATA，
/// wnd_proc 里只做**借用**（&*ptr），绝不 Box::from_raw —— 那会在每次取值时释放一次。
struct DlgState {
    body: String,
    keyword: Option<String>,
    matches: bool,
}

static OK_FLAG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 显示确认框并阻塞到用户操作完成。
pub unsafe fn confirm(parent: Hwnd, spec: ConfirmSpec) -> ConfirmResult {
    let inst = GetModuleHandleW(std::ptr::null());
    let cls_name = wide("DshConfirmDialog");
    let wc = WndClassW {
        style: 0,
        lpfn_wnd_proc: Some(wnd_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: inst,
        h_icon: std::ptr::null_mut(),
        h_cursor: std::ptr::null_mut(),
        // 【颜色必须与 face_brush 一致】hbrBackground 的规则是 COLOR_XXX + 1：
        //   COLOR_BTNFACE = 15 → 写 16
        // 之前误写 (16+1)=17（那是 COLOR_BTNSHADOW 的下一号），
        // 与 WM_CTLCOLORSTATIC 返回的 BTNFACE 画刷不一致 → 窗口灰、文字区白 → 明显色块。
        hbr_background: (15 + 1) as *mut c_void, // COLOR_BTNFACE + 1
        lpsz_menu_name: std::ptr::null(),
        lpsz_class_name: cls_name.as_ptr(),
    };
    let _ = RegisterClassW(&wc); // 已注册时返回 0，可忽略

    OK_FLAG.store(false, std::sync::atomic::Ordering::Relaxed);

    let _has_input = spec.keyword.is_some();
    // 加宽到 560：字体放大到 16px 后，460 宽会让正文挤成很多行。
    let w = 560;
    // 【高度必须留够】客户区 ≈ 窗口高 - 39（标题栏 ~31 + 边框 ~8）。
    // 之前无输入框时用 250：客户区只剩 ~211，而按钮底边在 220 → 下半截被切掉。
    // 现在：无输入 280（客户区 ~241，按钮底 226 安全）；有输入 330（客户区 ~291，按钮底 266）。
    // 窗口高度按正文估算高度算出来，不再写死。
    // 估算：26(上边距) + 正文 + (有输入? 86+20 : 16) + 30(按钮) + 39(标题栏+边框) + 12(余量)
    // 窗口高 = 客户区需求 + 非客户区（标题栏 + 边框）。
    // 非客户区高度用 AdjustWindowRectEx 精确算，别自己猜 39 ——
    // 猜小了按钮就被切掉（用户连着两次指出）。
    let est_body = estimate_body_height(&spec.body);
    let content_h = calc_content_height(est_body, spec.keyword.is_some());
    let hgt = content_h + nonclient_height(w);
    let sw = GetSystemMetrics(0);
    let sh = GetSystemMetrics(1);

    let state = Box::new(DlgState {
        body: spec.body,
        keyword: spec.keyword,
        matches: false,
    });
    let state_ptr = Box::into_raw(state);

    let title = wide(&spec.title);
    let dlg = CreateWindowExW(
        0, cls_name.as_ptr(), title.as_ptr(),
        WS_POPUP | WS_CAPTION | WS_SYSMENU,
        (sw - w) / 2, (sh - hgt) / 2, w, hgt,
        parent, std::ptr::null_mut(), inst, state_ptr as *mut c_void,
    );
    if dlg.is_null() {
        drop(Box::from_raw(state_ptr));
        return ConfirmResult::Cancel;
    }

    if !parent.is_null() { EnableWindow(parent, 0); }
    ShowWindow(dlg, 5);
    UpdateWindow(dlg);

    // 模态循环。
    // 【关键】不能靠 GetMessage 返回 0（WM_QUIT）来退出：
    // WM_QUIT 是**线程级**的，一旦由 PostQuitMessage 产生，
    // 主窗口的消息循环（同线程）也会跟着退出 → 整个后台静默死亡（实测崩溃 c000041d）。
    // 改为：对话框被 DestroyWindow 后就结束循环。
    let mut msg = Msg::default();
    loop {
        if IsWindow(dlg) == 0 { break; }           // 对话框已销毁 → 结束
        let r = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
        if r <= 0 { break; }                        // 外部 WM_QUIT / 错误
        if IsDialogMessageW(dlg, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // 【关键】把本线程残留的 WM_QUIT 消费掉。
    // 不这么做的话，主窗口的消息循环下一次 GetMessage 会拿到它 →
    // 返回 0 → 主循环退出 → 整个调试后台静默消失（实测崩溃码 c000041d）。
    const WM_QUIT_MSG: u32 = 0x0012;
    const PM_REMOVE: u32 = 0x0001;
    let mut drain = Msg::default();
    while PeekMessageW(&mut drain, std::ptr::null_mut(), WM_QUIT_MSG, WM_QUIT_MSG, PM_REMOVE) != 0 {}

    if !parent.is_null() { EnableWindow(parent, 1); }

    if OK_FLAG.load(std::sync::atomic::Ordering::Relaxed) {
        ConfirmResult::Ok
    } else {
        ConfirmResult::Cancel
    }
}

/// 只读借用状态（不接管所有权）
unsafe fn state_ref(h: Hwnd) -> Option<&'static DlgState> {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut DlgState;
    if p.is_null() { None } else { Some(&*p) }
}

unsafe fn state_mut(h: Hwnd) -> Option<&'static mut DlgState> {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut DlgState;
    if p.is_null() { None } else { Some(&mut *p) }
}

unsafe fn get_child(h: Hwnd, id: i32) -> Hwnd {
    GetDlgItem(h, id)
}

unsafe fn read_input_text(h: Hwnd) -> String {
    let c = get_child(h, IDC_INPUT);
    if c.is_null() { return String::new(); }
    let mut buf = [0u16; 128];
    let n = GetWindowTextW(c, buf.as_mut_ptr(), 128);
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

unsafe fn show_error(h: Hwnd) {
    let c = get_child(h, IDC_ERR);
    if c.is_null() { return; }
    // 不用 emoji：中文 STATIC 字体没有该字形，会渲染成竖线占位符（截图确认）。
    let t = wide("输入不正确，请重新输入");
    SetWindowTextW(c, t.as_ptr());
    ShowWindow(c, 5);
    SetTimer(h, TIMER_ERR_HIDE, 3000, std::ptr::null());
}

/// 对话框布局常量（与 confirm() 里的窗口宽保持一致）
const DLG_W: i32 = 560;
/// 正文左边界：给左侧大图标留出空间
const BODY_X: i32 = 84;
const BODY_W: i32 = 448;

/// 估算正文需要的高度。
///
/// 为什么估而不量：控件还没建出来，拿不到真实行数；
/// 建完再量一遍会闪一下（先小后大）。估得偏大一点无害（多留空白），
/// 估小则截断文字 —— 抑制损失优先，宁大勿小。
///
/// 参数依据：正文宽 380px，中文字约 13px/字 → 每行约 29 字；行高 20px。
/// 为对话框创建统一字体。所有控件和文本测量都必须用它，否则量出来的高度对不上
/// —— 之前测量的用雅黑、显示的用系统默认宋体，宽度不同 → 行数算少 → 按钮被切。
unsafe fn make_font() -> *mut c_void {
    let face = wide("Microsoft YaHei UI");
    // -12 = 12px 高（约 9pt），常规粗细，GB2312 charset(134)，CLEARTYPE(5)
    // -16 = 16px 高（约 12pt）。原来 -12 太小，用户反馈"看不清字"。
    CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, 134, 0, 0, 5, 0, face.as_ptr())
}

fn estimate_body_height(body: &str) -> i32 {
    // 【彻底修法】不再按字数折算行数 —— 中英文宽度不同、换行与标点也不规则，永远估不准。
    // 改成让 Windows 自己算：建内存 DC + 同字体，用 DrawTextW + DT_CALCRECT 量真实高度。
    // 这是唯一可靠办法，之前估算导致正文被截断（用户连续两次指出）。
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() { return 80; }
        let font = make_font();
        let old = if font.is_null() { std::ptr::null_mut() } else { SelectObject(dc, font) };

        let t = wide(body);
        let mut r = Rect { left: 0, top: 0, right: BODY_W, bottom: 0 };
        const DT_CALCRECT: u32 = 0x0400;
        const DT_WORDBREAK: u32 = 0x0010;
        const DT_NOPREFIX: u32 = 0x0800;
        let h = DrawTextW(dc, t.as_ptr(), -1, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);

        if !old.is_null() { SelectObject(dc, old); }
        if !font.is_null() { DeleteObject(font); }
        DeleteDC(dc);
        (h + 10).max(44)
    }
}

/// 统一创建控件并设置字体。
/// 字体必须和 estimate_body_height 测量时用的**完全一致**：
/// 之前测量用雅黑、控件用系统默认宋体（更宽）→ 实际行数多于测量值 → 正文溢出、按钮被挤出窗口。
unsafe fn make_ctrl(
    ex: u32, class: &str, text: &str, style: u32,
    x: i32, y: i32, w: i32, ht: i32,
    parent: Hwnd, id: i32, inst: Hinstance, font: *mut c_void,
) -> Hwnd {
    let c = CreateWindowExW(
        ex, wide(class).as_ptr(), wide(text).as_ptr(), style,
        x, y, w, ht, parent, id as Hmenu, inst, std::ptr::null_mut(),
    );
    if !c.is_null() && !font.is_null() {
        SetWindowTextFont(c, font);
    }
    c
}

unsafe fn SetWindowTextFont(h: Hwnd, font: *mut c_void) {
    const WM_SETFONT: u32 = 0x0030;
    SendMessageW(h, WM_SETFONT, font as usize, 1);
}

/// 精确算「非客户区」高度（标题栏 + 上下边框）。
///
/// 不能自己猜 39：不同 DPI/主题下标题栏高度不同，
/// 猜小了窗口装不下内容 → 按钮被切掉（用户两次指出）。
/// AdjustWindowRectEx 让 Windows 按实际样式算，最可靠。
unsafe fn nonclient_height(width: i32) -> i32 {
    #[link(name = "user32")]
    extern "system" {
        fn AdjustWindowRectEx(r: *mut Rect, style: u32, menu: Bool, ex_style: u32) -> Bool;
    }
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
    let mut r = Rect { left: 0, top: 0, right: width, bottom: 0 };
    if AdjustWindowRectEx(&mut r, style, 0, 0) == 0 {
        return 60; // 兜底：理论上不会失败
    }
    // 客户区 0 高时，调整后的 rect 高度就是非客户区高度（负数取绝对值）
    (r.bottom - r.top).abs().max(40)
}

/// 算对话框客户区需要多高（与 build_controls 的布局顺序严格对应）。
/// 抽出来共用，避免「布局改了、窗口高度没跟着改」导致按钮被切。
fn calc_content_height(body_h: i32, has_input: bool) -> i32 {
    // 必须与 build_controls 里 next_y 的累加**严格一致**，
    // 否则窗口高度算少 → 按钮被挤出窗口（这坑踩过多次）。
    let mut y = 26 + body_h + 20;      // 正文 + 间隙
    if has_input {
        y += 24 + 6;                    // 提示（24 高 + 6 间隙）
        y += 32 + 6;                    // 输入框（32 高 + 6 间隙）
        y += 24 + 6;                    // 错误位
    } else {
        y += 10;
    }
    y + 36 + 20                          // 按钮 + 底部边距
}

unsafe fn build_controls(h: Hwnd, st: &DlgState) {
    let inst = GetModuleHandleW(std::ptr::null());
    let has_input = st.keyword.is_some();
    let font = make_font();

    let body_h = estimate_body_height(&st.body);

    // 正文（图标右侧）
    make_ctrl(
        0, "STATIC", &st.body, WS_CHILD | WS_VISIBLE | SS_LEFT,
        BODY_X, 26, BODY_W, body_h, h, IDC_PROMPT, inst, font,
    );

    // 按钮 y：正文下方。留 20px 间隙。
    let mut next_y = 26 + body_h + 20;

    if has_input {
        let kw = st.keyword.as_deref().unwrap_or("");
        let hint = format!("请输入 {} 以确认：", kw);
        make_ctrl(
            0, "STATIC", &hint, WS_CHILD | WS_VISIBLE | SS_LEFT,
            BODY_X, next_y, BODY_W, 24, h, IDC_HINT, inst, font,
        );
        next_y += 30;
        make_ctrl(
            WS_EX_CLIENTEDGE, "EDIT", "", WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_LEFT | ES_AUTOHSCROLL,
            BODY_X, next_y, BODY_W, 32, h, IDC_INPUT, inst, font,
        );
        next_y += 38;
        make_ctrl(
            0, "STATIC", "", WS_CHILD | SS_LEFT,
            BODY_X, next_y, BODY_W, 24, h, IDC_ERR, inst, font,
        );
        next_y += 30;
    } else {
        next_y += 10;
    }

    // 按钮行居中
    // 字体放大到 16px 后按钮也要跟着放大，否则字挤在框里
    let BTN_W: i32 = 120;
    let BTN_H: i32 = 36;
    let btn_x = (DLG_W - (BTN_W + 16 + BTN_W)) / 2;
    make_ctrl(
        0, "BUTTON", "确定", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON,
        btn_x, next_y, BTN_W, BTN_H, h, IDC_OK, inst, font,
    );
    make_ctrl(
        0, "BUTTON", "取消", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
        btn_x + BTN_W + 16, next_y, BTN_W, BTN_H, h, IDC_CANCEL, inst, font,
    );
    // font 归窗口所有，退出时释放（这里不删：控件仍在使用，删了会崩）
}

unsafe extern "system" fn wnd_proc(h: Hwnd, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_CREATE => {
            let cs = &*(l as *const CreateStruct);
            let p = cs.create_params as *mut DlgState;
            SetWindowLongPtrW(h, GWLP_USERDATA, p as isize);
            if let Some(st) = p.as_ref() {
                build_controls(h, st);
            }
            0
        }
        WM_COMMAND => {
            let id = (w & 0xFFFF) as i32;
            let code = ((w >> 16) & 0xFFFF) as u16;
            match id {
                IDC_INPUT if code == EN_CHANGE => {
                    // 实时检测。只更新标志 + 重绘颜色，绝不 SetWindowText（会循环触发）
                    let matched = match state_ref(h) {
                        Some(st) => match st.keyword.as_ref() {
                            None => true,
                            Some(kw) => read_input_text(h) == *kw,
                        },
                        None => false,
                    };
                    if let Some(st) = state_mut(h) { st.matches = matched; }
                    let c = get_child(h, IDC_INPUT);
                    if !c.is_null() {
                        InvalidateRect(c, std::ptr::null(), 1);
                    }
                    0
                }
                IDC_OK if code == BN_CLICKED => {
                    let stored_kw = state_ref(h).and_then(|s| s.keyword.clone());
                    let passed = match stored_kw {
                        None => true,
                        Some(kw) => read_input_text(h) == kw,
                    };
                    if passed {
                        OK_FLAG.store(true, std::sync::atomic::Ordering::Relaxed);
                        DestroyWindow(h);
                    } else {
                        show_error(h);
                    }
                    0
                }
                IDC_CANCEL if code == BN_CLICKED => {
                    DestroyWindow(h);
                    0
                }
                _ => 0,
            }
        }
        WM_TIMER => {
            if w == TIMER_ERR_HIDE {
                KillTimer(h, TIMER_ERR_HIDE);
                let c = get_child(h, IDC_ERR);
                if !c.is_null() { ShowWindow(c, 0); }
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let dc = w as *mut c_void;
            let ctrl = l as Hwnd;
            if GetDlgCtrlID(ctrl) == IDC_INPUT {
                let matched = state_ref(h).map(|s| s.matches).unwrap_or(false);
                SetTextColor(dc, if matched { CLR_GREEN } else { CLR_RED });
                SetBkColor(dc, 0x00FF_FFFF);
                SetBkMode(dc, 1);
                return white_brush() as isize;
            }
            DefWindowProcW(h, msg, w, l)
        }
        WM_CTLCOLORSTATIC => {
            // 【外观修正】静态文字一律用窗口底色（BTNFACE），文字透明。
            // 之前返回 WHITE_BRUSH，导致正文后面出现一块白色方块，跟灰窗口打架
            // ——这是"丑"的主因（截图确认）。
            let dc = w as *mut c_void;
            let ctrl = l as Hwnd;
            let id = GetDlgCtrlID(ctrl);
            if id == IDC_ERR {
                SetTextColor(dc, CLR_RED);
            } else if id == IDC_HINT || id == IDC_PROMPT {
                SetTextColor(dc, CLR_BLACK);
            } else {
                return DefWindowProcW(h, msg, w, l);
            }
            SetBkMode(dc, 1); // TRANSPARENT：让底色透出窗口灰
            face_brush() as isize
        }
        WM_PAINT => {
            // 左侧画一个图标，让对话框看起来像标准 Windows 提示框。
            // 用系统图标（IDI_WARNING=32515 / IDI_QUESTION=32514），不引入资源文件。
            let mut ps: PaintStruct = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            if !dc.is_null() {
                let has_input = state_ref(h).and_then(|s| s.keyword.clone()).is_some();
                // 三级确认（会中断任务的危险操作）用警告图标，二级用问号
                let icon_id = if has_input { 32515u16 } else { 32514u16 };
                // 【图标不完整的根因】DrawIconEx 的 cx/cy 传 0 = 用图标自身尺寸，
                // 而 LoadIconW 拿到的是 32x32 小图标（不是系统的 48x48 大图标）。
                // 显式指定 32x32 并按位置绘制，才能完整显示。
                // 48px：窗口加宽到 560 后，32px 图标显得过于不起眼（用户反馈"不完整/小"）。
                // 系统 IDI_WARNING 只有 32x32 一份，DrawIconEx 会按需缩放绘制。
                let ICON_SZ: i32 = 48;
                let icon = LoadImageForDialog(icon_id, ICON_SZ);
                if !icon.is_null() {
                    // 左内边距 24，垂直与正文首行居中对齐
                    // x=20, y=26：48px 图标与正文首行（y=26）顶端对齐
                    DrawIconEx(dc, 20, 26, icon, ICON_SZ, ICON_SZ, 0, std::ptr::null_mut(), 0x0003);
                }
                EndPaint(h, &ps);
                return 0;
            }
            DefWindowProcW(h, msg, w, l)
        }
        WM_SETFOCUS => {
            let target = {
                let ci = get_child(h, IDC_INPUT);
                if !ci.is_null() { ci } else { get_child(h, IDC_OK) }
            };
            if !target.is_null() { SetFocus(target); }
            0
        }
        WM_CLOSE => { DestroyWindow(h); 0 }
        WM_DESTROY => {
            let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut DlgState;
            if !p.is_null() {
                SetWindowLongPtrW(h, GWLP_USERDATA, 0);
                drop(Box::from_raw(p));  // 唯一一次释放
            }
            // PostQuitMessage 打破 GetMessage 的阻塞（否则框关了循环还挂着）。
            // 代价：WM_QUIT 进的是**线程**队列，主窗口循环也会看到它。
            // 所以 confirm() 返回前必须把它消费掉，见下方 PeekMessage 清理。
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

/// 窗口底色画刷（COLOR_BTNFACE 的实际颜色）。
///
/// 【重大修正】不能写 `GetStockObject(15)`：
/// GetStockObject 的 15 号是 **DEFAULT_PALETTE（调色板）**，不是画刷！
/// 拿调色板句柄当 HBRUSH 返回 → 系统忽略 → STATIC 退回默认白底
/// → 表现为文字后面一块白方块（截图确认，排查了两轮才定位）。
///
/// 正确做法：GetSysColor(COLOR_BTNFACE=15) 取**颜色值**，再 CreateSolidBrush 建画刷。
/// 画刷是进程级资源，缓存一份避免每次绘制都新建（否则句柄泄漏）。
fn face_brush() -> *mut c_void {
    static CACHE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    unsafe {
        let v = CACHE.load(std::sync::atomic::Ordering::Relaxed);
        if v != 0 { return v as *mut c_void; }
        const COLOR_BTNFACE: i32 = 15;
        let color = GetSysColor(COLOR_BTNFACE);
        let b = CreateSolidBrush(color);
        CACHE.store(b as usize, std::sync::atomic::Ordering::Relaxed);
        b
    }
}

/// 取指定尺寸的系统图标。
///
/// 为什么不用 LoadIconW：它只能拿到 SM_CXICON 尺寸（通常 32x32），
/// 在高 DPI 或需要更大显示时会被拉伸或显示不全。
/// LoadImageW 可以显式要求尺寸，并直接从系统资源加载。
unsafe fn LoadImageForDialog(icon_id: u16, size: i32) -> *mut c_void {
    #[link(name = "user32")]
    extern "system" {
        fn LoadImageW(
            inst: Hinstance, name: *const u16, ty: u32,
            cx: i32, cy: i32, flags: u32,
        ) -> *mut c_void;
    }
    const IMAGE_ICON: u32 = 1;
    const LR_SHARED: u32 = 0x0000_8000;
    // MAKEINTRESOURCE: 把整数 ID 直接当地址传入
    let img = LoadImageW(std::ptr::null_mut(), icon_id as *const u16, IMAGE_ICON, size, size, LR_SHARED);
    if !img.is_null() {
        return img;
    }
    // 兜底：退回 LoadIconW
    LoadIconW(std::ptr::null_mut(), icon_id as *const u16)
}

fn white_brush() -> *mut c_void {
    static CACHE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    unsafe {
        let v = CACHE.load(std::sync::atomic::Ordering::Relaxed);
        if v != 0 { return v as *mut c_void; }
        let b = GetStockObject(0); // WHITE_BRUSH
        CACHE.store(b as usize, std::sync::atomic::Ordering::Relaxed);
        b
    }
}
