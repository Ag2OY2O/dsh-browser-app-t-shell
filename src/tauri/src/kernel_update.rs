//! 内核版本管理（P4 从 main.rs 拆出）。
//!
//! 【职责】发现本机内核、查远端版本、判断是否有更新、下载安装。
//!
//! 【零内核耦合】这里**不读内核任何配置文件**，只做两件事：
//!   · 扫目录名（semver 解析）判断本机装了哪些版本
//!   · 查 GitHub Release 判断远端有哪些版本
//! 内核对本模块而言始终是个黑盒目录。
//!
//! 【为什么拆出来】原 main.rs 2374 行，这一组约 400 行且高度内聚，
//! 与窗口/托盘/浏览器逻辑零交集，留在主文件里只会让 main() 更难读。

use std::os::windows::process::CommandExt; // creation_flags（CREATENOWINDOW）
use std::process::Command;

/// 列出本机已安装的内核版本，按 semver 从低到高排序（目录名字典序不可靠）。
///
/// 【扫描范围】只扫「本程序自己管理」的两处：
///   1. 环境变量 DSH_LOCAL_SHELL_KERNEL 指向的内核
///      （其父目录即 kernels 容器，也可能直接是版本目录）
///   2. <程序目录>/kernels/
///
/// 【与 kernel-locator.js 的关系 —— 刻意不同，不是 bug】
/// kernel-locator.js 是**启动时找内核**，会多扫三个兜底位置：
///   数据根同级 kernels/、%LOCALAPPDATA%/dsh-local-shell/kernels/、~/.dsh/kernels/，
///   以及 npm 全局安装目录。
/// 本函数是**更新检查**，只关心程序目录内的内核 —— 理由：
///   · 更新检查要说的是「把新版本放进 <程序目录>/kernels/」，
///     列一堆散落在系统各处的内核只会让用户困惑该动哪个
///   · 万一用户从 npm 全局装过内核，把它列为"已安装"并提示升级
///     反而可能改坏那份独立安装
///
/// 所以两处扫描范围不同是**有意的**。只有一种情况会不一致：
/// 用户把内核放在那三个兜底位置、而 <程序目录>/kernels/ 是空的 ——
/// 此时启动能找到内核、更新检查却说"未找到任何已安装内核"。
/// 那种情况下界面给的是「把内核放进 <程序目录>/kernels/ 或设 DSH_LOCAL_SHELL_KERNEL」
/// 的明确指引，不会静默失效。
///
/// 注意：同一版本可能在两个位置都存在，这里按「版本号」去重合并。
pub fn installed_kernels() -> Vec<String> {
    fn scan(dir: &std::path::Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().to_string();
            if semver::Version::parse(&name).is_ok() {
                out.push(name);
            }
        }
    }

    let mut out: Vec<String> = Vec::new();
    let mut root = crate::debugger::project_root();

    // 1) 环境变量指定的位置
    if let Ok(v) = std::env::var("DSH_LOCAL_SHELL_KERNEL") {
        let p = std::path::Path::new(v.trim()).to_path_buf();
        if !v.trim().is_empty() {
            // 可能是版本目录本身，也可能是 kernels 容器
            scan(&p, &mut out);
            if let Some(parent) = p.parent() {
                scan(parent, &mut out);
            }
        }
    }

    // 2) 程序目录内的 kernels/
    scan(&root.join("kernels"), &mut out);

    // 内核发现只查本项目自己的位置：程序目录、数据根同级、平台目录、npm 全局。
    // 影响：依赖它找内核的用户改用 DSH_LOCAL_SHELL_KERNEL=<目录>，
    //       或把内核放进 <程序目录>/kernels/。

    out.sort_by(|a, b| {
        let (pa, pb) = (semver::Version::parse(a), semver::Version::parse(b));
        match (pa, pb) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            _ => a.cmp(b),
        }
    });
    out.dedup();
    out
}

/// 一个可清理的内核版本（内核清理对话框用）。
pub struct KernelVersionInfo {
    pub version: String,
    /// 目录路径（含 version 子目录）
    pub dir: std::path::PathBuf,
    /// 目录大小（字节）
    pub size: u64,
    /// 是否当前正在使用（运行中内核 / 环境变量显式指定）→ 禁止勾选
    pub in_use: bool,
    /// 是否为 kernel-locator 的默认选择（版本号最高且合法）
    pub is_default: bool,
}

/// 递归统计目录大小（跳过不可读项，不抛错）。
///
/// 【为什么不再在 UI 线程调用】kernels/ 下三个版本就有 23 万文件、3.3GB，
/// 同步遍历会把界面卡死（用户点「内核清理」就像程序没响应）。
/// 现在只在后台线程算，结果缓存到 runtime/kernel-sizes.json。
pub fn dir_size(root: &std::path::Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(md) = std::fs::metadata(&p) {
                total = total.saturating_add(md.len());
            }
        }
    }
    total
}

/// 缓存文件：runtime/kernel-sizes.json，{ "版本": 字节数 }。
fn sizes_cache_path() -> std::path::PathBuf {
    crate::debugger::project_root().join("runtime/kernel-sizes.json")
}

fn read_sizes_cache() -> std::collections::HashMap<String, u64> {
    let Ok(s) = std::fs::read_to_string(sizes_cache_path()) else { return Default::default() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) else { return Default::default() };
    let mut m = std::collections::HashMap::new();
    if let Some(o) = v.as_object() {
        for (k, val) in o {
            if let Some(n) = val.as_u64() { m.insert(k.clone(), n); }
        }
    }
    m
}

/// 后台刷新目录大小缓存（异步调用，不阻塞 UI）。
pub fn refresh_sizes_cache_blocking() {
    let root = crate::debugger::project_root().join("kernels");
    let Ok(rd) = std::fs::read_dir(&root) else { return };
    let mut sizes: std::collections::HashMap<String, u64> = Default::default();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if semver::Version::parse(&name).is_err() { continue; }
        let dir = e.path();
        if !dir.is_dir() { continue; }
        sizes.insert(name, dir_size(&dir));
    }
    if let Ok(json) = serde_json::to_string(&sizes) {
        let _ = std::fs::create_dir_all(sizes_cache_path().parent().unwrap_or(std::path::Path::new(".")));
        let _ = std::fs::write(sizes_cache_path(), json);
    }
}

/// 当前运行的内核目录（来自 runtime/shell-state.json 的 kernelDir），读不到返回 None。
fn running_kernel_dir() -> Option<std::path::PathBuf> {
    let root = crate::debugger::project_root();
    let s = std::fs::read_to_string(root.join("runtime/shell-state.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&s).ok()?;
    let k = v.get("kernelDir")?.as_str()?.trim();
    if k.is_empty() { None } else { Some(std::path::PathBuf::from(k)) }
}

/// 环境变量 DSH_LOCAL_SHELL_KERNEL 指向的目录（可能是版本目录或容器）。
fn env_kernel_dir() -> Option<std::path::PathBuf> {
    let v = std::env::var("DSH_LOCAL_SHELL_KERNEL").ok()?;
    let t = v.trim();
    if t.is_empty() { None } else { Some(std::path::PathBuf::from(t)) }
}

/// 列出 <程序目录>/kernels/ 下的内核版本（带大小 / 使用状态）。
/// 只列项目内 kernels/；环境变量指向的外部目录不在「项目内下载的」范围内。
pub fn list_kernel_versions() -> Vec<KernelVersionInfo> {
    let root = crate::debugger::project_root().join("kernels");
    let running = running_kernel_dir();
    let env_dir = env_kernel_dir();
    // 大小来自缓存（后台线程刷新）；这里绝不遍历目录——kernels/ 可能有几十万文件。
    let sizes = read_sizes_cache();
    let mut out: Vec<KernelVersionInfo> = Vec::new();
    let Ok(rd) = std::fs::read_dir(&root) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if semver::Version::parse(&name).is_err() { continue; }
        let dir = e.path();
        if !dir.is_dir() || !looks_like_kernel_dir(&dir) { continue; }
        let in_use = running.as_ref().map(|r| *r == dir).unwrap_or(false)
            || env_dir.as_ref().map(|r| *r == dir || r.parent() == Some(dir.as_path()) || **r == dir.join(&name)).unwrap_or(false);
        out.push(KernelVersionInfo {
            version: name.clone(),
            dir: dir.clone(),
            size: sizes.get(&name).copied().unwrap_or(0),
            in_use,
            is_default: false,
        });
    }
    // 默认选择 = 版本最高（与 kernel-locator 一致）
    out.sort_by(|a, b| {
        let (pa, pb) = (semver::Version::parse(&a.version), semver::Version::parse(&b.version));
        match (pa, pb) { (Ok(x), Ok(y)) => x.cmp(&y), _ => a.version.cmp(&b.version) }
    });
    if let Some(last) = out.last_mut() { last.is_default = true; }
    out
}

/// 卸载指定内核版本目录（内核清理）。
///
/// 保护：
///   · 正在使用（运行中 / 环境变量指定）一律拒绝删除；
///   · 最后剩下一个可用内核时拒绝删除（除非一个都不剩也愿意——不允许，避免把程序清成不可用）；
///   · 目录不存在 / 删除失败如实返回，不静默。
/// 结果写 debugger.log，日志页可见。
pub fn uninstall_kernel_versions(versions: &[String]) -> Result<String, String> {
    if versions.is_empty() { return Err("没有勾选任何版本。".to_string()); }
    let all = list_kernel_versions();
    let by_ver: std::collections::HashMap<&str, &KernelVersionInfo> =
        all.iter().map(|k| (k.version.as_str(), k)).collect();

    let mut targets: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    // 校验
    for v in versions {
        let Some(info) = by_ver.get(v.as_str()) else {
            errors.push(format!("未找到内核版本 {}，跳过。", v));
            continue;
        };
        if info.in_use {
            errors.push(format!("{} 正在使用中（运行中或环境变量指定），拒绝删除。", v));
            continue;
        }
        targets.push(v.clone());
    }
    if targets.is_empty() {
        return Err(if errors.is_empty() { "没有可删除的版本。".to_string() } else { errors.join("\n") });
    }
    // 最后一版保护：删除后至少还要剩 1 个
    let remaining = all.iter().filter(|k| !targets.contains(&k.version)).count();
    if remaining == 0 {
        return Err("拒绝删除：这是最后一个内核版本，删掉后程序将无法启动内核。".to_string());
    }
    let mut removed: Vec<String> = Vec::new();
    for v in &targets {
        let info = by_ver.get(v.as_str()).unwrap();
        crate::debugger::log_line(&format!("[kernel-clean] 正在删除内核 {} -> {}", v, info.dir.display()));
        match std::fs::remove_dir_all(&info.dir) {
            Ok(()) => {
                removed.push(v.clone());
                crate::debugger::log_line(&format!("[kernel-clean] 已删除内核 {}（{} 字节）", v, info.size));
            }
            Err(e) => {
                let msg = format!("删除 {} 失败：{}", v, e);
                crate::debugger::log_line(&format!("[kernel-clean] {}", msg));
                errors.push(msg);
            }
        }
    }
    let mut report = String::new();
    if !removed.is_empty() {
        report.push_str(&format!("已删除 {} 个内核版本：{}\n", removed.len(), removed.join("、")));
    }
    if !errors.is_empty() {
        report.push_str(&format!("未删除 / 失败：\n{}\n", errors.join("\n")));
    }
    if removed.is_empty() && !errors.is_empty() { return Err(report); }
    Ok(report)
}

/// 查 npm dist-tags 全部通道，返回 (通道名, 版本) 列表；失败返回 Err。
/// 【实测】@deepseek-ai/dsh 的 dist-tags 是 {alpha, latest, next}，**没有 rc 键**。
/// 早先查 .rc 永远拿到空值，误判成"网络失败"。改为全量取回后按 semver 挑最高。
pub fn remote_versions() -> Result<Vec<(String, String)>, String> {
    // 【实测 2026-11-15】registry.npmjs.org 在本机几乎不可达：
    //   curl 20s → http=000；Invoke-RestMethod → 252s 后"无法连接到远程服务器"。
    //   registry.npmmirror.com 0.46s 返回，dist-tags 内容完全一致。
    // 且必须带超时：早先不加超时，点一下菜单要干等一分多钟还没有反馈。
    const ENDPOINT: &str =
        "https://registry.npmmirror.com/-/package/@deepseek-ai/dsh/dist-tags";
    let script = format!(
        "$ProgressPreference='SilentlyContinue'; \
         $t = Invoke-RestMethod -TimeoutSec 12 -Uri '{}'; \
         $t.PSObject.Properties | ForEach-Object {{ $_.Name + '=' + $_.Value }}",
        ENDPOINT
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("无法启动 powershell：{}", e))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let brief = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("未知错误").trim();
        return Err(format!("registry 请求失败（12 秒超时或网络不可达）\n{}", brief));
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let mut list: Vec<(String, String)> = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if semver::Version::parse(v.trim()).is_ok() {
                list.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
    }
    if list.is_empty() {
        return Err("registry 未返回任何可解析版本".to_string());
    }
    Ok(list)
}

/// 各通道的实际含义（依据 npm 发布时间线实测归纳，2026-11-15）：
/// - alpha：内部开发快照，版本号最低，功能不稳，一般不用于日常工作
/// - rc  ：Release Candidate，候选发布版。0.1.x、0.2.1 时期的主发布线；
///         从 0.2.2 起 rc 被拆成多条线并行（latest/next 分别指向不同 rc）
/// - latest：npm 约定的"默认安装"通道，但本项目实测存在滞后（当前指向旧 rc）
/// - next  ：预发布前进通道，本项目当前指向最新 rc
pub fn channel_meaning(name: &str) -> &'static str {
    match name {
        "alpha" => "早期开发版，功能未锁，不建议日用",
        "latest" => "npm 默认安装通道（本项目实测存在滞后，不等同于最新）",
        "next" => "预发布前进通道，通常指向最新候选版",
        _ => "其他自定义通道",
    }
}

/// 从版本号字符串里判断它属于哪种形态：alpha / rc / 正式。
pub fn version_kind(v: &str) -> &'static str {
    if v.contains("-alpha") {
        "alpha 开发版"
    } else if v.contains("-rc") {
        "rc 候选发布版"
    } else {
        "正式版"
    }
}

/// 返回 (标题, 正文)，纯文本，不带任何 HTML。
/// 【A6-6b】声明 pub：调试后台操作页复用同一套逻辑，
/// 避免两处实现不一致（后台原来只列本地目录，不联网、不比较通道，明显更弱）。
pub fn check_kernel_update() -> (String, String) {
    let (title, msg, _) = check_kernel_update_cached();
    (title, msg)
}

/// 一次算完的内核更新检查：文本结果 + 已安装列表 + 远端最高版本。
///
/// 【审核修复 2026-12-11】原来 check_kernel_update 与 check_kernel_update_structured
/// 各自调一遍 remote_versions() 和 installed_kernels()。前者要起 PowerShell 走网络
/// （超时 12 秒），后者要扫目录，点一次"检查更新"要付两倍代价——
/// 网络不可达时最坏多等 12 秒。现在只算一次，两个公开函数共用。
fn check_kernel_update_cached() -> (String, String, Option<String>) {
    let installed = installed_kernels();
    let local = match installed.last() {
        Some(v) => v.clone(),
        None => {
            return (
                "检查内核更新".to_string(),
                "未找到任何已安装内核。\n\n请任选一种方式：\n  1) 把内核放进 <程序目录>/kernels/<版本>/\n  2) 设置环境变量 DSH_LOCAL_SHELL_KERNEL=<内核目录>".to_string(),
                None,
            )
        }
    };
    let channels = match remote_versions() {
        Ok(v) => v,
        Err(e) => return ("检查内核更新失败".to_string(), e, None),
    };
    // 挑所有通道里 semver 最高的那个作为"远端最新"
    let (best_channel, best_ver) = channels
        .iter()
        .filter_map(|(k, v)| semver::Version::parse(v).ok().map(|p| (k.clone(), v.clone(), p)))
        .max_by(|a, b| a.2.cmp(&b.2))
        .map(|(k, v, _)| (k, v))
        .unwrap_or_else(|| (String::new(), String::new()));

    // 标注每个通道：版本、它是否是本地当前所用、以及通道含义
    let is_local_channel = |v: &str| v == local.as_str();
    let all: Vec<String> = channels
        .iter()
        .map(|(k, v)| {
            let mark = if is_local_channel(v) { "  ← 当前内核在此" } else { "" };
            format!("{} = {}  [{}]{}\n    {}", k, v, version_kind(v), mark, channel_meaning(k))
        })
        .collect();
    let current_channel = channels
        .iter()
        .find(|(_, v)| is_local_channel(v))
        .map(|(k, _)| k.clone())  // clone 而非 move，后面 best_channel 还要用
        .unwrap_or_else(|| "无对应通道".to_string());

    let current_line = format!(
        "当前内核：{}（{}）\n所处通道：{}\n",
        local,
        version_kind(&local),
        if current_channel == "无对应通道" {
            "不在任何 dist-tag 通道上（本地安装但未发布到该通道）".to_string()
        } else {
            format!("{} — {}", current_channel, channel_meaning(&current_channel))
        }
    );

    let msg = match (
        semver::Version::parse(&local),
        semver::Version::parse(&best_ver),
    ) {
        (Ok(l), Ok(r)) => {
            if r > l {
                format!(
                    "发现新内核：{} → {}\n\n{}\n远端最高：{}（通道 {}）\n\n安装方式：把新版本放进 <程序目录>/kernels/<版本>/，\n或用 DSH_LOCAL_SHELL_KERNEL 指向它，重启本程序即可自动识别。\n\n【各通道说明】\n{}",
                    local, best_ver, current_line, best_ver, best_channel, all.join("\n")
                )
            } else if r == l {
                format!(
                    "内核已是最新。\n\n{}\n已安装 {} 个版本：{}\n\n【各通道说明】\n{}",
                    current_line, installed.len(), installed.join("、"), all.join("\n")
                )
            } else {
                format!(
                    "本地内核比远端所有通道都新。\n\n{}\n远端最高：{}（通道 {}）\n\n你可能在用更新的预发布版本，无需处理。\n\n【各通道说明】\n{}",
                    current_line, best_ver, best_channel, all.join("\n")
                )
            }
        }
        _ => format!(
            "版本号无法比较（非标准 semver）：\n本地 {}／远端 {}",
            local, best_ver
        ),
    };
    // 【审核修复】远端严格大于本地才给安装目标（不能用字符串不等）
    let target = match (semver::Version::parse(&best_ver), semver::Version::parse(&local)) {
        (Ok(r), Ok(l)) if r > l => Some(best_ver.clone()),
        _ => None,
    };
    ("检查内核更新".to_string(), msg, target)
}

/// 从「检查更新」的结果文本里抠出新版本号。
///
/// 依赖 check_kernel_update 的固定句式：
///   「发现新内核：0.2.2-rc.3 → 0.2.2-rc.4」
/// 抠不到（= 已是最新 / 本地更新 / 检查失败）就返回 None，调用方据此跳过安装询问。
/// 检查更新，返回结构化结果（B16 修技术债）。
///
/// 原来 check_kernel_update 只返回 (标题, 正文) 文本，调用方想知道要装哪个版本，
/// 只能从正文里用字符串切割再抠一遍 —— 改一句文案就坏，且没有测试保护。
/// 这个函数直接返回版本号。
///
/// 返回 None = 没有可用更新（已是最新 / 未安装内核 / 检查失败）。
pub fn check_kernel_update_structured() -> (String, String, Option<String>) {
    // 【审核修复 2026-12-11】直接复用一次算完的结果。
    // 原实现自己又调了一遍 installed_kernels() 与 remote_versions()，
    // 而后者要起 PowerShell 走网络（超时 12 秒）——点一次「检查更新」付双倍代价。
    check_kernel_update_cached()
}

/// 【B16】已废弃：改用 check_kernel_update_structured() 直接拿版本号。
/// 保留此函数只为兼容旧调用点，新代码不要用。
pub fn parse_new_version_from_msg(msg: &str) -> Option<String> {
    let head = msg.lines().find(|l| l.contains("发现新内核"))?;
    let after_arrow = head.split('→').nth(1)?;
    let v = after_arrow.trim().trim_end_matches('。').trim();
    // 必须像版本号才认，防止把说明文字当版本
    if v.is_empty() || semver::Version::parse(v).is_err() { return None; }
    Some(v.to_string())
}

/// 安装指定版本内核到 <程序目录>/kernels/<版本>/（原子替换）。
///
/// 步骤：
///   1. 决定落点：环境变量 DSH_LOCAL_SHELL_KERNEL 的父目录优先 → 程序目录 kernels/
///   2. 在目标目录旁建临时目录 <dest>.tmp-<pid>，把包解压/安装进去
///   3. 安装完成后原子改名成 <dest>；失败则删临时目录，不动已有目录
///
/// 为什么用临时目录 + 改名：直接往目标目录写，中途失败会留下半截目录，
/// 内核下次启动就是坏的，而且用户不知道发生了什么。改名是原子的。
/// 判断某路径是不是一个「合法内核目录」。
///
/// 标志：有 package.json，或有 @deepseek-ai/dsh 的 bin.js / package.json。
///
/// 为什么不用目录名判断：版本号是子串关系，
///   0.2.2-rc.5 的目录名 contains("0.2.2") == true
/// 导致「装正式版 0.2.2」时把 rc 目录误认成同一版本。
/// 看内容比看名字可靠。
pub fn looks_like_kernel_dir(p: &std::path::Path) -> bool {
    if !p.is_dir() {
        return false;
    }
    p.join("package.json").is_file()
        || p.join("node_modules/@deepseek-ai/dsh/lib/bin.js").is_file()
        || p.join("node_modules/@deepseek-ai/dsh/package.json").is_file()
}

/// 内核安装的进程级互斥锁。
///
/// 【为什么必须在这里而不是调用方】安装入口有 4 个（启动自动检查 / 托盘 /
/// 调试后台 / 首次运行引导），每个都自己判重是防不住的——漏一个就失效。
/// 把锁放在 install_kernel_version 内部，所有调用点自动受保护。
///
/// 【为什么不能用文件系统判断（我原来的做法是错的）】
/// 临时目录名是 .installing-<ver>-<pid>，同进程内两个并发安装**pid 相同**，
/// 于是它们指向完全一样的临时目录；而 install_kernel_version 里有
/// 「if tmp.exists() { remove_dir_all(&tmp) }」——第二个安装会直接把
/// 第一个正在下载的目录删掉。所以那种"检查有没有 .installing-*"的做法
/// 不但没用，还给人虚假的安全感。必须用真正的进程内互斥。
static INSTALL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 把 canonicalize 产生的 Windows 扩展长度前缀 \\?\ 剥掉（仅限本地盘符形式）。
///
/// 【为什么存在】npm 11.6.2 的 Arborist 对 --prefix "\\?\D:\..." 做 realpathCached
/// 会无限递归、栈溢出（Maximum call stack size exceeded，exit 1，见
/// 2026-12-18T10_26_07_628Z-debug-0.log）。普通 "D:\..." 路径 npm 处理正常，
/// 所以传给 npm 前必须剥前缀。\\?\UNC\server\share 这类网络形式本函数不动——
/// 剥掉反而会让 npm 收到一个它不认识的路径。
fn strip_extended_prefix(p: std::path::PathBuf) -> std::path::PathBuf {
    // 【ocr 修复 + 实测】在 Windows 上 \\?\ 是 Verbatim 前缀，Path::strip_prefix
    // 匹配它是失败的（测试实证：\\?\D:\Apps\x 原样返回）。所以这里按宽字符逐位比较
    // 前缀：走 encode_wide / from_wide，也不经过 to_str()——含非法 UTF-16
    // （unpaired surrogate）的路径 to_str() 返回 None，会导致前缀剥不掉。
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let wide: Vec<u16> = p.as_os_str().encode_wide().collect();
    // 前缀恰好 4 个宽字符：\ \ ? \
    if wide.len() >= 6
        && wide[0] == b'\\' as u16
        && wide[1] == b'\\' as u16
        && wide[2] == b'?' as u16
        && wide[3] == b'\\' as u16
    {
        // 直接读 wide 判断盘符，不再先 from_wide 建 rw 再重新 encode_wide；
        // 先做 < 128 的范围检查再转 u8，避免截断误判（如 0x141 截成 'A'）。
        let d = wide[4];
        if d < 128 && (d as u8).is_ascii_alphabetic() && wide[5] == b':' as u16 {
            // 只有本地盘符（D:\...）才剥；\\?\UNC\... 这类网络形式不动
            return std::path::PathBuf::from(std::ffi::OsString::from_wide(&wide[4..]));
        }
    }
    p
}

pub fn install_kernel_version(version: &str) -> Result<String, String> {
    // 拿锁：已有安装在进行时立即返回明确错误，不排队（排队会让用户以为卡住）。
    let _guard = match INSTALL_LOCK.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::WouldBlock) => {
            return Err(
                concat!(
                    "已有内核安装正在进行，请等它完成后重试。\n\n",
                    "（同时只能有一个安装任务，避免两个进程互相覆盖临时目录）"
                )
                .to_string(),
            );
        }
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
    };

    // 1) 决定 kernels 容器目录
    //
    // 【修 bug】原来靠「目录名是否 contains(version)」判断环境变量指向的是容器还是版本目录。
    // 这在两种情况下会出错：
    //   a) 指向 0.2.2-rc.5 却要装 0.2.2-rc.3 → 名字不含 → 误当成容器
    //      → 装成 0.2.2-rc.5/0.2.2-rc.3（嵌套在旧版本里面）
    //   b) 装 0.2.2 时，0.2.2-rc.5 这种目录名也 contains("0.2.2") → 误判成"就是这个版本"
    // 正确做法：不看名字，直接看它是不是一个合法内核目录（有 package.json），
    // 与目录怎么命名无关，也不会被版本号的子串关系骗到。
    let kernels_root = {
        let from_env = std::env::var("DSH_LOCAL_SHELL_KERNEL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        match from_env {
            Some(v) => {
                let p = std::path::PathBuf::from(&v);
                if looks_like_kernel_dir(&p) {
                    // 是内核目录本身 → 用它所在的那一级当容器
                    p.parent().map(|x| x.to_path_buf()).unwrap_or(p)
                } else {
                    // 不是内核目录 → 当作容器目录用
                    p
                }
            }
            None => crate::debugger::project_root().join("kernels"),
        }
    };

    std::fs::create_dir_all(&kernels_root)
        .map_err(|e| format!("无法创建内核目录 {}：{}", kernels_root.display(), e))?;

    let dest = kernels_root.join(version);
    if dest.exists() {
        return Err(format!("目标已存在，未做任何改动：\n{}", dest.display()));
    }

    // 2) 临时目录
    // 临时目录以点开头，扫描器会跳过；加上 pid 避免并发安装互相覆盖
    let tmp = kernels_root.join(format!(".installing-{}-{}", version, std::process::id()));
    if tmp.exists() { let _ = std::fs::remove_dir_all(&tmp); }
    std::fs::create_dir_all(&tmp)
        .map_err(|e| format!("无法创建临时目录 {}：{}", tmp.display(), e))?;

    // 3) 用 npm 把指定版本装进临时目录。
    //
    // 【实测】--prefix 必须传绝对路径。传相对路径/靠 cwd 推断时，
    // npm 11 的 Arborist 会把前缀解析成盘符根，报 EPERM: mkdir D:\ 直接失败。
    // 同时显式指定 registry：本机 registry.npmjs.org 几乎不可达，npmmirror 0.5s 返回。
    let pkg = format!("@deepseek-ai/dsh@{}", version);
    // 必须先 canonicalize 成绝对路径：拿到相对路径就退化成实测里必然失败的写法，
    // 所以这里失败直接报错，不做"用相对路径凑合"的降级。
    // 【根因修复 2026-12-18】canonicalize 在 Windows 返回 \\?\D:\... 形式，
    // npm 11.6.2 对这种前缀会栈溢出（详见 strip_extended_prefix 的注释），先剥掉。
    let tmp_abs = strip_extended_prefix(std::fs::canonicalize(&tmp).map_err(|e| {
        let _ = std::fs::remove_dir_all(&tmp);
        format!("无法解析临时目录的绝对路径（{}）：{}", tmp.display(), e)
    })?);
    // 【稳定性修复】原脚本用 $ErrorActionPreference='Stop' + 2>&1 | Out-String：
    // npm 只要往 stderr 写任何一行（警告、deprecation、重试提示），PowerShell 5.1
    // 就会把它变成终止错误并中断管道，导致 npm 根本没跑完就报「安装失败」，
    // 而错误文本只是一段与真实原因无关的 NativeCommandError。
    // 改为：不设 ErrorActionPreference，自己读 $LASTEXITCODE 并原样输出，退出码才可信。
    let script = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; $out = & npm install '{}' --prefix '{}' --registry https://registry.npmmirror.com --no-audit --no-fund --loglevel=error 2>&1 | Out-String; $code = $LASTEXITCODE; Write-Output $out; if ($code -eq $null) {{ $code = 1 }}; exit $code",
        pkg,
        tmp_abs.display()
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script]);
    cmd.creation_flags(0x0800_0000);
    let out = cmd.output().map_err(|e| format!("无法运行 npm：{}", e))?;
    let npm_log = String::from_utf8_lossy(&out.stdout).to_string();

    // 退出码不可全信：实测见过 npm 退出 0 但实际失败（命令被 unicode/引号搞坏时）。
    // 所以退出码 + 输出行首的 npm 错误标记双重判定。
    // 【ocr 修复】改用「行首」匹配：整段 contains("npm error") 会被包名/描述里的
    // 正常文字误伤（比如某个依赖的描述里出现这两个词），把成功安装误判成失败。
    let npm_reported_error = npm_log
        .lines()
        .any(|l| l.trim_start().starts_with("npm error") || l.trim_start().starts_with("npm ERR!"));
    if !out.status.success() || npm_reported_error {
        let _ = std::fs::remove_dir_all(&tmp);
        let shown: String = npm_log.chars().take(800).collect();
        crate::debugger::log_line(&format!(
            "[kernel-install] 安装 {} 失败：exit={:?}\n{}",
            version,
            out.status.code(),
            npm_log.chars().take(2000).collect::<String>()
        ));
        return Err(format!("npm 安装失败，已清理临时目录。\n\n{}", shown));
    }

    // 4) 校验：临时目录里必须有 bin.js，否则不算装好
    //
    // 【加强】不只看存在，还看大小和内容特征。
    // 实测该文件正常约 1.2KB（转发器，导入真正的 CLI）。npm 装一半被中断、
    // 或包发布缺文件时，可能留下 0 字节或几百字节的空占位 —— 只验存在会放过去，
    // 结果用户装了「成功」却启动不了，还得手工排查。
    //
    // 不跑 `node bin.js --version` 的原因（已验证）：该文件是转发器，
    // 条件满足时直接 await runCli() 进完整 CLI，--version 会被传下去，
    // 行为取决于内核内部实现。要确认就得读内核源码，越过零耦合边界。
    let bin = tmp_abs.join("node_modules/@deepseek-ai/dsh/lib/bin.js");
    if !bin.is_file() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!("安装后未找到内核入口，已清理临时目录：\n{}", bin.display()));
    }
    const MIN_BIN_SIZE: u64 = 200;
    match std::fs::metadata(&bin) {
        Ok(md) if md.len() >= MIN_BIN_SIZE => {}
        Ok(md) => {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(format!(
                "内核入口文件异常小（{} 字节，正常约 1.2KB），疑似下载或解包不完整。\n已清理临时目录，请重试。\n路径：{}",
                md.len(),
                bin.display()
            ));
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(format!("无法读取内核入口文件信息（{}），已清理临时目录：\n{}", e, bin.display()));
        }
    }
    // 再确认它是 JS 入口而不是别的东西（防止空文件/占位文件混过去）
    // 【审核修复】原实现 std::fs::read(&bin) 把整个文件读进内存，却只用前 200 字节。
    // 当前 bin.js 只有 1.2KB 看不出问题，但这是内核发布方控制的文件，
    // 将来若变大（或误装成别的东西），整读既浪费又可能吃内存。
    // 改成只取头部 200 字节。
    if let Ok(head) = std::fs::File::open(&bin).and_then(|f| {
        use std::io::Read;
        let mut buf = Vec::with_capacity(200);
        (&f).take(200).read_to_end(&mut buf).map(|_| buf)
    }) {
        let snippet = String::from_utf8_lossy(&head);
        if !snippet.contains("import") && !snippet.contains("require") && !snippet.contains("#!/") {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(format!(
                "内核入口文件内容不像 JS 模块（既无 import/require 也无 shebang）。\n已清理临时目录。\n路径：{}",
                bin.display()
            ));
        }
    }

    // 5) 原子改名
    std::fs::rename(&tmp, &dest).map_err(|e| {
        let _ = std::fs::remove_dir_all(&tmp);
        format!("临时目录改名失败，已清理：{}", e)
    })?;

    crate::debugger::log_line(&format!(
        "[kernel-install] 安装 {} 成功 -> {}",
        version,
        dest.display()
    ));
    Ok(format!("已安装 {} 到：\n{}\n\n重启程序后即可使用新版本。", version, dest.display()))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_extended_prefix() {
        use std::path::PathBuf;
        // 【主路径】本地盘符的 \\?\ 前缀必须剥掉（npm 栈溢出的根因）
        assert_eq!(
            strip_extended_prefix(PathBuf::from(r"\\?\D:\Apps\x")),
            PathBuf::from(r"D:\Apps\x")
        );
        // 普通路径原样保留
        assert_eq!(
            strip_extended_prefix(PathBuf::from(r"D:\Apps\x")),
            PathBuf::from(r"D:\Apps\x")
        );
        // UNC 网络形式不动（剥掉会让 npm 收到不认识的路径）
        assert_eq!(
            strip_extended_prefix(PathBuf::from(r"\\?\UNC\server\share")),
            PathBuf::from(r"\\?\UNC\server\share")
        );
    }
}
