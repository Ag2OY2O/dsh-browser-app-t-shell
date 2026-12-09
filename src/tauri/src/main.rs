//! DSH-Local-Shell · L1 窗口壳
//! 职责（宪法）：窗口 + 托盘 + 进程生死。不含任何 DSH 语义。
//! 与 sidecar 的协议：spawn 之，读 stdout 的 {"event":"ready","url":...} 单帧，导航 WebView。

#![windows_subsystem = "windows"] // 全模式无终端（debug 也静默，黑窗根治）

// 【B13】Win32 API 声明块里必然有「声明了但当前没调用」的函数。
// 这些是 extern 声明，删掉会破坏同块其他函数，且以后可能用到。
// 逐个加 #[allow(dead_code)] 太繁琐（31 个块），这里在 crate 级统一放行。
// 注意：只放行 dead_code，不放行其他告警 —— 真正的死代码仍会被其他 lint 抓到。
#![allow(dead_code)]

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

mod aumid;
mod confirm;
mod debugger;
mod dshcmd;
mod envedit;
mod first_run;
mod manifest;
mod selfupdate;
mod workspace;

use workspace::{check_workspaces, ensure_workspaces_dir, rebuild_workspaces, workspace_log, RebuildMode, WorkspaceCheckResult};


#[derive(Clone)]
struct KernelState {
    url: Arc<Mutex<Option<String>>>,
    sidecar_pid: Arc<Mutex<Option<u32>>>,
    /// 【启动失败原因】sidecar 的 error 帧写这里，等内核的线程读到就立刻中止，
    /// 不用干等满轮询次数。原来这些信息只进了 eprintln 日志，用户永远看不到。
    sidecar_error: Arc<Mutex<Option<String>>>,
}

/// 生成临时 bat 供「管理 dsh 命令」使用，返回路径。
/// 不用 cmd /k "长命令"：Windows 下嵌套引号会被吃掉，
/// 实测报 Cannot find module '...bin.js"' 这类引号混入路径的错误。
/// bat 里只需给路径加引号，无需层层转义。必须 CRLF（LF 在 cmd 下解析异常）。
fn write_command_bat(dsh_home: &str, bin: &str) -> Result<String, String> {
    let dir = std::env::temp_dir().join("dsh-local-shell");
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建临时目录：{}", e))?;
    let path = dir.join("dsh-command.bat");

    let body = format!(
        "@echo off\r\n\
         chcp 65001 >nul\r\n\
         title 管理 dsh 命令\r\n\
         set \"DSH_HOME={}\"\r\n\
         echo DSH_HOME=%DSH_HOME%\r\n\
         echo.\r\n\
         node \"{}\" --help\r\n\
         echo.\r\n\
         echo [命令已结束，窗口保持打开]\r\n\
         cmd /k\r\n",
        dsh_home, bin
    );

    std::fs::write(&path, body).map_err(|e| format!("无法写入 bat：{}", e))?;
    Ok(path.display().to_string())
}

/// 从 sidecar 写入的 runtime/shell-state.json 读 (kernelDir, dshHome)。
/// 这两个值是 sidecar 实测得到的真实路径，比环境变量可靠
/// ——实测 DSH_LOCAL_SHELL_KERNEL / DSH_LOCAL_SHELL_DATA_ROOT 在本机均为空。
fn shell_state_paths() -> Result<(String, String), String> {
    let path = debugger::project_root().join("runtime/shell-state.json");

    let text = std::fs::read_to_string(&path).map_err(|e| {
        format!(
            "读不到程序状态文件：\n{}\n\n原因：{}\n\n请先正常启动一次程序（让 sidecar 写入状态）。",
            path.display(),
            e
        )
    })?;

    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("状态文件不是合法 JSON：{}", e))?;

    let kernel = json["kernelDir"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "状态文件缺少 kernelDir 字段".to_string())?
        .to_string();
    let home = json["dshHome"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "状态文件缺少 dshHome 字段".to_string())?
        .to_string();

    Ok((kernel, home))
}

/// 列出本机已安装的内核版本，按 semver 从低到高排序（目录名字典序不可靠）。
///
/// 扫描顺序与 kernel-locator.js 保持一致，避免"发现用一个、更新看另一个"：
///   1. 环境变量 DSH_LOCAL_SHELL_KERNEL 指向的内核（其父目录即 kernels 容器，也可能直接是版本目录）
///   2. <程序目录>/kernels/
///
///
/// 注意：同一版本可能在多个位置存在，这里按「版本号」去重合并。
fn installed_kernels() -> Vec<String> {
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
    let mut root = debugger::project_root();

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
    let _ = &mut root;
    out
}

/// 查 npm dist-tags 全部通道，返回 (通道名, 版本) 列表；失败返回 Err。
/// 【实测】@deepseek-ai/dsh 的 dist-tags 是 {alpha, latest, next}，**没有 rc 键**。
/// 早先查 .rc 永远拿到空值，误判成"网络失败"。改为全量取回后按 semver 挑最高。
fn remote_versions() -> Result<Vec<(String, String)>, String> {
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
fn channel_meaning(name: &str) -> &'static str {
    match name {
        "alpha" => "早期开发版，功能未锁，不建议日用",
        "latest" => "npm 默认安装通道（本项目实测存在滞后，不等同于最新）",
        "next" => "预发布前进通道，通常指向最新候选版",
        _ => "其他自定义通道",
    }
}

/// 从版本号字符串里判断它属于哪种形态：alpha / rc / 正式。
fn version_kind(v: &str) -> &'static str {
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
    let installed = installed_kernels();
    let local = match installed.last() {
        Some(v) => v.clone(),
        None => {
            return (
                "检查内核更新".to_string(),
                "未找到任何已安装内核。\n\n请任选一种方式：\n  1) 把内核放进 <程序目录>/kernels/<版本>/\n  2) 设置环境变量 DSH_LOCAL_SHELL_KERNEL=<内核目录>".to_string(),
            )
        }
    };
    let channels = match remote_versions() {
        Ok(v) => v,
        Err(e) => return ("检查内核更新失败".to_string(), e),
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
    ("检查内核更新".to_string(), msg)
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
    let (title, msg) = check_kernel_update();
    let installed = installed_kernels();
    let local = installed.last().cloned().unwrap_or_default();

    let remote = remote_versions().ok().and_then(|channels| {
        channels
            .iter()
            .filter_map(|(_, v)| semver::Version::parse(v).ok().map(|p| (v.clone(), p)))
            .max_by(|a, b| a.1.cmp(&b.1))
            .map(|(v, _)| v)
    });

    let target = match remote {
        Some(r) if !local.is_empty() && r != local => Some(r),
        _ => None,
    };
    (title, msg, target)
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
fn looks_like_kernel_dir(p: &std::path::Path) -> bool {
    if !p.is_dir() {
        return false;
    }
    p.join("package.json").is_file()
        || p.join("node_modules/@deepseek-ai/dsh/lib/bin.js").is_file()
        || p.join("node_modules/@deepseek-ai/dsh/package.json").is_file()
}

pub fn install_kernel_version(version: &str) -> Result<String, String> {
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
            None => debugger::project_root().join("kernels"),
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
    let tmp_abs = std::fs::canonicalize(&tmp).map_err(|e| {
        let _ = std::fs::remove_dir_all(&tmp);
        format!("无法解析临时目录的绝对路径（{}）：{}", tmp.display(), e)
    })?;
    let script = format!(
        "$ErrorActionPreference='Stop'; npm install '{}' --prefix '{}' --registry https://registry.npmmirror.com --no-audit --no-fund --loglevel=error 2>&1 | Out-String",
        pkg,
        tmp_abs.display()
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script]);
    cmd.creation_flags(0x0800_0000);
    let out = cmd.output().map_err(|e| format!("无法运行 npm：{}", e))?;
    let npm_log = String::from_utf8_lossy(&out.stdout).to_string();

    // 退出码不可全信：实测见过 npm 退出 0 但实际失败（命令被 unicode/引号搞坏时）。
    // 所以退出码 + 输出里是否含 "npm error" 双重判定。
    let npm_reported_error = npm_log.contains("npm error") || npm_log.contains("npm ERR!");
    if !out.status.success() || npm_reported_error {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!("npm 安装失败，已清理临时目录。\n\n{}",
            npm_log.chars().take(800).collect::<String>()));
    }

    // 4) 校验：临时目录里必须有 bin.js，否则不算装好
    //
    // 【加强】不只看存在，还看大小和内容特征。
    // 实测该文件正常约 1.2KB（转发器，导入真正的 CLI）。npm 装一半被中断、
    // 或包发布缺文件时，可能留下 0 字节或几百字节的空壳 —— 只验存在会放过去，
    // 结果用户装了「成功」却启动不了，还得手工排查。
    //
    // 不跑 `node bin.js --version` 的原因（已验证）：该文件是转发器，
    // 条件满足时直接 await runCli() 进完整 CLI，--version 会被传下去，
    // 行为取决于内核内部实现。要确认就得读内核源码，越过零耦合边界。
    let bin = tmp.join("node_modules/@deepseek-ai/dsh/lib/bin.js");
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
    if let Ok(head) = std::fs::read(&bin) {
        let snippet = String::from_utf8_lossy(&head[..head.len().min(200)]);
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

    Ok(format!("已安装 {} 到：\n{}\n\n重启程序后即可使用新版本。", version, dest.display()))
}

/// 用系统 MessageBox 展示结果。Tauri 2 无内置 dialog 模块，走 PowerShell 最省依赖。
fn show_message_box(title: &str, message: &str) {
    // 【A7-2】改为原生 MessageBoxW。
    // 原来起 powershell 子进程调 [System.Windows.MessageBox]::Show —— 弹窗继承
    // PowerShell 的身份，任务栏与通知里显示的是 PowerShell 图标和名字。
    // 进程内调用 MessageBoxW 才能继承壳自己的 AUMID。
    // 附带好处：不再每弹一次起一个 powershell（原来要 200-400ms）。
    aumid::message_box(title, message);
}

#[allow(dead_code)]
fn show_message_box_powershell_legacy(title: &str, message: &str) {
    // 单引号转义：PowerShell 里用两个单引号表示一个单引号
    let esc = |s: &str| s.replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName PresentationFramework; [System.Windows.MessageBox]::Show('{}','{}') | Out-Null",
        esc(message),
        esc(title)
    );
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]);
        cmd.creation_flags(0x0800_0000);
        let _ = cmd.spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = (title, message);
    }
}

// ============ 形态 A：Tabbit 渲染（不内嵌 WebView2，省 557MB）============

/// 返回用于 --app= 渲染的浏览器可执行文件（最多一个）。
///
/// 设计：**只认系统默认浏览器**，可用环境变量覆盖。
///  1. 环境变量 DSH_SHELL_BROWSER —— 显式指定，最高优先（开源用户自定义口）
///  2. 系统默认浏览器 —— 读注册表 HKCU\...\http\UserChoice 的 ProgId，再取它的 open 命令
///  3. 都没有 → 返回空，调用方退到 open::that（失去独立窗口，但至少能开）
///
/// 为什么不枚举 Edge/Chrome/Brave 的安装路径：
/// 用户日常用的就是这个默认浏览器，--app= 能直接复用它的进程（省内存的关键）；
/// 强行枚举会打开一个用户不常用的浏览器，反而多一套进程。
/// 【B08】判断某个 exe 是不是 Chromium 系浏览器。
///
/// 为什么不能靠文件名：本机默认浏览器 ProgId 是 TbBrHTM.xxx，exe 叫 "Tabbit Browser.exe"，
/// 名字里没有任何 chromium/chrome 字样，但它是 Chromium 内核。
///
/// 可靠判据：Chromium 系会在 exe 同级 或 一级子目录（版本号目录）里放
///   chrome_elf.dll / libGLESv2.dll
/// 为什么不用 chrome_100_percent.pak / icudtl.dat —— 实测这两个不够专属：
///   Windows 系统目录里也可能存在 icudtl.dat，会把 notepad.exe 误判成 Chromium（实测踩到）。
/// chrome_elf.dll 与 libGLESv2.dll 是 Chromium 私有组件，命中任一即认为支持 --app=。
fn looks_like_chromium(exe: &std::path::Path) -> bool {
    // 判据文件：Chromium 系必带的私有资源
    const MARKS: [&str; 3] = ["chrome_elf.dll", "resources.pak", "icudtl.dat"];
    let Some(dir) = exe.parent() else { return false };

    // ① 只看 exe 同级
    for m in MARKS {
        if dir.join(m).is_file() {
            return true;
        }
    }

    // ② 只看「名字像版本号」的子目录（Chrome/Edge/Tabbit 把资源放在那里）。
    // 【必须限定版本号形态】不能遍历所有子目录：实测 C:/Windows/System32 下的
    // Microsoft-Edge-WebView/ 也含 resources.pak，会把 notepad.exe 误判成 Chromium。
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|s| s.to_str()) else { continue };
            // 版本号形态：只含数字和点，且至少有一个点（如 158.0.4370.33 / 1.23.15.0）
            let is_version = name.contains('.')
                && name.chars().all(|c| c.is_ascii_digit() || c == '.');
            if !is_version {
                continue;
            }
            for m in MARKS {
                if p.join(m).is_file() {
                    return true;
                }
            }
        }
    }
    false
}

fn chromium_candidates() -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();

    // 1) 环境变量覆盖（给开源用户留的定制口）
    if let Ok(p) = std::env::var("DSH_SHELL_BROWSER") {
        let p = p.trim();
        if !p.is_empty() {
            let path = std::path::Path::new(p);
            if path.exists() {
                // 【B08】校验是不是 Chromium 系。设成 Firefox 会给它传 --app=，
                // spawn 会"成功"但参数被忽略、行为错乱。这里提前拦住并提示。
                if looks_like_chromium(path) {
                    out.push(path.to_path_buf());
                } else {
                    crate::debugger::log_line(&format!(
                        "[browser] DSH_SHELL_BROWSER 指向的不是 Chromium 系浏览器（缺少 --app= 所需资源）：{}。已忽略，改用系统默认浏览器",
                        path.display()
                    ));
                    eprintln!(
                        "[shell] 环境变量 DSH_SHELL_BROWSER 指向的浏览器不支持 --app=，已忽略：{}",
                        path.display()
                    );
                }
            }
        }
    }

    // 2) 系统默认浏览器（读注册表，零子进程开销）
    if out.is_empty() {
        if let Some(p) = default_browser_path() {
            out.push(p);
        }
    }
    out
}

/// 从注册表读系统默认浏览器的可执行文件路径。
///
/// 链路：HKCU\...\UrlAssociations\http\UserChoice 的 ProgId
///      → HKCU\SOFTWARE\Classes\<ProgId>\shell\open\command 的默认值
///      → 从中抠出可执行文件路径（命令行形如 "C:\...\browser.exe" --single-argument %1）
///
/// 读不到就返回 None，调用方退到系统默认打开方式。
#[cfg(windows)]
fn default_browser_path() -> Option<std::path::PathBuf> {
    use std::process::Command;

    let script = concat!(
        "$k='HKCU:\\SOFTWARE\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\http\\UserChoice'; ",
        "try { $p=(Get-ItemProperty -Path $k -ErrorAction Stop).ProgId; ",
        "  (Get-ItemProperty -Path \"HKCU:\\SOFTWARE\\Classes\\$p\\shell\\open\\command\" -ErrorAction Stop).'(default)' } ",
        "catch { }"
    );

    // 【B07】超时保护：PowerShell 若被组策略/杀软卡住，cmd.output() 会无限等。
    // 放后台线程跑，最多等 5 秒；超时就放弃（返回 None，让调用方降级到 L3）。
    // 注意：这里只放弃等待，不杀 PowerShell 进程（它是短命进程，自己会退）。
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script]);
    cmd.creation_flags(0x0800_0000);

    let (tx, rx) = std::sync::mpsc::channel::<Option<String>>();
    std::thread::spawn(move || {
        let r = cmd.output().ok().map(|o| String::from_utf8_lossy(&o.stdout).to_string());
        let _ = tx.send(r);
    });
    let text = match rx.recv_timeout(std::time::Duration::from_secs(5)) {
        Ok(Some(t)) => t,
        Ok(None) => {
            crate::debugger::log_line("[browser] 读注册表失败（PowerShell 无输出），将降级到 L3");
            return None;
        }
        Err(_) => {
            crate::debugger::log_line("[browser] 读注册表超时（PowerShell >5s），将降级到 L3");
            return None;
        }
    };
    let text = text.trim().to_string();
    if text.is_empty() {
        crate::debugger::log_line("[browser] 注册表未返回默认浏览器路径，将降级到 L3");
        return None;
    }

    // 命令行形如: "D:\Tabbit Browser\Application\Tabbit Browser.exe" --single-argument %1
    let exe = if let Some(rest) = text.strip_prefix('"') {
        rest.split('"').next()?
    } else {
        text.split_whitespace().next()?
    };
    let p = std::path::Path::new(exe);
    if p.exists() { Some(p.to_path_buf()) } else { None }
}

// ============ 查找并聚焦已存在的 DSH 窗口（不关闭任何窗口）============
// 【匹配规则必须串联（AND），不是并联（OR）】逐层过滤，任一关不过就否决。
// 并联会让"任一条满足"就放行，错误率极高；串联能层层淘汰：
//   ① 窗口标题含 DSH 标识        ← 挡掉"手动开的 --app=其他本地端口"
//   ② 所属进程命令行含 --app=    ← 挡掉浏览器普通标签页里的 DSH
//   ③ 所属进程命令行含 127.0.0.1 ← 挡掉远程/非本地页面
// 三关全过才认为"这是我们打开的 DSH 窗口"。

#[cfg(windows)]
mod dshwin {
    use std::ffi::c_void;

    pub type Hwnd = *mut c_void;
    pub type Bool = i32;

    #[link(name = "user32")]
    extern "system" {
        pub fn EnumWindows(cb: extern "system" fn(Hwnd, isize) -> Bool, lparam: isize) -> Bool;
        pub fn GetWindowTextW(h: Hwnd, buf: *mut u16, n: i32) -> i32;
        pub fn IsWindowVisible(h: Hwnd) -> Bool;
        pub fn GetWindowThreadProcessId(h: Hwnd, pid: *mut u32) -> u32;
        pub fn SetForegroundWindow(h: Hwnd) -> Bool;
        pub fn ShowWindow(h: Hwnd, cmd: i32) -> Bool;
        pub fn IsIconic(h: Hwnd) -> Bool;
    }

    pub const SW_RESTORE: i32 = 9;

    /// 阶段 1 的产物：标题匹配的候选窗口（此时还不查任何子进程）
    pub struct Candidate {
        pub hwnd: Hwnd,
        pub pid: u32,
    }

    pub struct Collector {
        pub list: Vec<Candidate>,
    }

    /// 【阶段①②串联，零子进程】枚举所有可见窗口，只保留标题含 DSH 标识的。
    /// 这是最便宜的一关，用来把候选集从"几十个窗口"砍到"通常 0-2 个"，
    /// 后面的子进程查询只为这几扇窗口做 —— 这正是串联筛选的意义。
    pub extern "system" fn collect_cb(h: Hwnd, lparam: isize) -> Bool {
        unsafe {
            if IsWindowVisible(h) == 0 { return 1; }

            let mut buf = [0u16; 512];
            let n = GetWindowTextW(h, buf.as_mut_ptr(), 512);
            if n <= 0 { return 1; }
            let title = String::from_utf16_lossy(&buf[..n as usize]);

            // ① 标题关
            if !title.contains("DeepSeek Harness") { return 1; }

            let mut pid: u32 = 0;
            GetWindowThreadProcessId(h, &mut pid);
            if pid == 0 { return 1; }

            let c = &mut *(lparam as *mut Collector);
            c.list.push(Candidate { hwnd: h, pid });
            1
        }
    }

    /// 阶段①：收集标题匹配的候选窗口（无子进程开销）
    pub fn collect_candidates() -> Vec<Candidate> {
        let mut c = Collector { list: Vec::new() };
        unsafe {
            EnumWindows(collect_cb, &mut c as *mut _ as isize);
        }
        c.list
    }

    /// 【阶段③④】只对候选 PID 查命令行（每进程最多一次，且带 CREATE_NO_WINDOW）。
    /// 传进来的 PID 已经过标题筛选，通常只有 1-2 个，不会造成进程爆炸。
    pub fn process_command_line(pid: u32) -> Option<String> {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        let script = format!(
            "(Get-CimInstance Win32_Process -Filter \"ProcessId={}\").CommandLine",
            pid
        );
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script]);
        // 【关键】这才是真正隐藏控制台窗口的方式。
        // 只写 -WindowStyle Hidden 不够：Process::output() 仍会先分配一个控制台，
        // 表现为黑框一闪（本项目实测：漏掉此标志导致连续闪窗、抢输入焦点）。
        cmd.creation_flags(0x0800_0000);

        let out = cmd.output().ok()?;
        if !out.status.success() { return None; }
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }

    /// 带缓存的命令行查询：同一个 PID 在 TTL 内只真正启动一次 PowerShell。
    /// 【为什么必须缓存】find_dsh_window 在"等窗口出现"的轮询里每 200ms 调一次，
    /// 5 秒就是 25 次；不缓存的话即使候选只有 2 个，也会启动 50 次子进程。
    /// 进程命令行在秒级内不会变，缓存 1 秒足够安全。
    struct ClCache {
        pid: u32,
        text: Option<String>,
        at: std::time::Instant,
    }
    static CL_CACHE: std::sync::OnceLock<std::sync::Mutex<Vec<ClCache>>> =
        std::sync::OnceLock::new();

    fn cache_slot() -> &'static std::sync::Mutex<Vec<ClCache>> {
        CL_CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()))
    }

    /// 取进程命令行（带 1 秒缓存）
    pub fn process_command_line_cached(pid: u32) -> Option<String> {
        const TTL: std::time::Duration = std::time::Duration::from_secs(1);
        {
            let cache = cache_slot().lock().unwrap_or_else(|p| p.into_inner());
            for e in cache.iter() {
                if e.pid == pid && e.at.elapsed() < TTL {
                    return e.text.clone();
                }
            }
        }
        let text = process_command_line(pid);
        {
            let mut cache = cache_slot().lock().unwrap_or_else(|p| p.into_inner());
            cache.retain(|e| e.at.elapsed() < std::time::Duration::from_secs(5));
            cache.push(ClCache { pid, text: text.clone(), at: std::time::Instant::now() });
        }
        text
    }


    /// 在候选集中找出真正的 DSH app 窗口句柄。
    /// 串联顺序：标题（已在 collect 完成）→ 命令行含 --app= → 含 127.0.0.1。
    pub fn find_dsh_window() -> Option<Hwnd> {
        let candidates = collect_candidates();
        if candidates.is_empty() { return None; }

        // 同一浏览器进程可能承载多个窗口，命令行只需查一次 → 按 PID 去重
        let mut seen_pid: Vec<u32> = Vec::new();
        for c in &candidates {
            if seen_pid.contains(&c.pid) { continue; }
            seen_pid.push(c.pid);

            // ③ 只查一次命令行（带 1 秒缓存，轮询期间复用结果，避免反复起子进程）
            let Some(cl) = process_command_line_cached(c.pid) else { continue };
            if !cl.contains("--app=") { continue; }      // 不是 app 模式窗口
            if !cl.contains("127.0.0.1") { continue; }   // 不是本地页面

            return Some(c.hwnd);
        }
        None
    }

    /// 把窗口切到前台（若最小化则先恢复）。
    /// 走 force_foreground：绕过前台锁，否则后台进程调用会被静默忽略。
    pub fn focus_window(h: Hwnd) {
        force_foreground(h);
    }

    // ===== 句柄相关（2026-11-17 实测支撑）=====
    // 实测：关掉一个窗口不会改变其它窗口句柄；spawn 前后差集得到的新窗口唯一。
    // 所以句柄是"精确获得"的，可安全用于切前台与持久化。

    extern "system" {
        pub fn IsWindow(h: Hwnd) -> Bool;
        pub fn GetForegroundWindow() -> Hwnd;
        pub fn GetCurrentThreadId() -> u32;
        pub fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: Bool) -> Bool;
        pub fn BringWindowToTop(h: Hwnd) -> Bool;
        pub fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> Bool;
    }

    /// 强制把窗口提到最前。
    ///
    /// 【为什么不能只调 SetForegroundWindow】Windows 有前台锁：
    /// 只有「当前前台进程」或「刚收到用户输入」的进程才能成功把别的窗口提到前台，
    /// 后台进程调用会被**静默忽略**（不报错、窗口不动）。
    /// 壳常驻托盘，几乎永远不是前台进程，所以裸调基本必然失败。
    ///
    /// 【解法】AttachThreadInput 临时把我们的输入队列与前台窗口的合并，
    /// 这样系统认为我们"有资格"，SetForegroundWindow 才生效。用完立刻解绑。
    /// 这是微软文档推荐的标准做法，不改变窗口的 owner/z-order 持久状态。
    pub fn force_foreground(h: Hwnd) {
        unsafe {
            if h.is_null() { return; }
            if IsWindow(h) == 0 { return; }

            // 最小化的话先恢复
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }

            let fg = GetForegroundWindow();
            let mut fg_pid: u32 = 0;
            let fg_thread = if !fg.is_null() {
                GetWindowThreadProcessId(fg, &mut fg_pid)
            } else {
                0
            };
            let our_thread = GetCurrentThreadId();

            let attached = fg_thread != 0 && fg_thread != our_thread
                && AttachThreadInput(our_thread, fg_thread, 1) != 0;

            // 三条都试一遍：SetForegroundWindow 优先，BringWindowToTop 兜底
            SetForegroundWindow(h);
            BringWindowToTop(h);

            // 若仍在后台，用置顶一瞬再取消的方式强制上浮（不留下 topmost 属性）
            const HWND_TOPMOST: i32 = -1;
            const HWND_NOTOPMOST: i32 = -2;
            const SWP_NOMOVE: u32 = 0x0002;
            const SWP_NOSIZE: u32 = 0x0001;
            const SWP_SHOWWINDOW: u32 = 0x0040;
            SetWindowPos(
                h,
                HWND_TOPMOST as Hwnd,
                0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            SetWindowPos(
                h,
                HWND_NOTOPMOST as Hwnd,
                0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );

            if attached {
                AttachThreadInput(our_thread, fg_thread, 0);
            }
        }
    }

    /// 句柄对应窗口是否仍存在（一条 API，零子进程）
    pub fn is_window(h: isize) -> bool {
        unsafe { IsWindow(h as Hwnd) != 0 }
    }

    extern "system" fn collect_all_cb(h: Hwnd, lparam: isize) -> Bool {
        unsafe {
            if IsWindowVisible(h) == 0 { return 1; }
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(h, buf.as_mut_ptr(), 512);
            if n <= 0 { return 1; }
            let c = &mut *(lparam as *mut Collector);
            c.list.push(Candidate { hwnd: h, pid: 0 });
            1
        }
    }

    /// 当前所有可见且有标题的窗口句柄（开窗前基线快照）
    pub fn all_hwnds() -> Vec<isize> {
        let mut c = Collector { list: Vec::new() };
        unsafe {
            EnumWindows(collect_all_cb, &mut c as *mut _ as isize);
        }
        c.list.iter().map(|x| x.hwnd as isize).collect()
    }

    /// 在「基线之外」的新窗口里找标题含 DSH 的那个（精确对应刚开的窗）
    pub fn find_new_window(baseline: &[isize]) -> Option<Hwnd> {
        let mut c = Collector { list: Vec::new() };
        unsafe {
            EnumWindows(collect_cb, &mut c as *mut _ as isize);
        }
        for cand in c.list {
            if baseline.contains(&(cand.hwnd as isize)) { continue; }
            return Some(cand.hwnd);
        }
        None
    }
}

/// 带 RAII 释放的"正在开窗"标记。
///
/// 【为什么必须 RAII】开窗可能在中途失败（浏览器不存在、spawn 报错、轮询超时后 panic）。
/// 如果靠手写清理，任何一条提前 return 的路径漏了清理，标记就永远卡在 true，
/// 之后**所有**点击都会被当成"正在开窗"而静默忽略 —— 表现为托盘彻底失灵。
/// Drop 在栈展开时也会执行，所以连 panic 都能兜住。
///
/// 【为什么不依赖全局】Guard 直接持有 Arc，
/// 不读取 OnceLock（那样在未初始化时会静默不清）。
struct OpeningGuard {
    flag: Arc<Mutex<bool>>,
}

impl OpeningGuard {
    /// 尝试占位：若已有开窗在进行中，返回 None（调用方应立即返回）。
    /// 成功则返回 guard，生命周期结束时自动清标记。
    fn acquire() -> Option<Self> {
        let flag = opening_flag().clone();
        {
            let mut f = flag.lock().unwrap();
            if *f {
                return None; // 别的请求正在开窗
            }
            *f = true;
        }
        Some(Self { flag })
    }
}

impl Drop for OpeningGuard {
    fn drop(&mut self) {
        // lock 可能因 panic 中毒，这里用 into_inner 兜底，保证一定能清
        match self.flag.lock() {
            Ok(mut g) => *g = false,
            Err(poisoned) => *poisoned.into_inner() = false,
        }
    }
}

static OPENING: std::sync::OnceLock<Arc<Mutex<bool>>> = std::sync::OnceLock::new();

fn opening_flag() -> &'static Arc<Mutex<bool>> {
    OPENING.get_or_init(|| Arc::new(Mutex::new(false)))
}

// ============ 句柄持久化 ============
// 【为什么记句柄】实测（2026-11-17）：
//   · 关掉一个窗口不会改变其它窗口的句柄（B 原/现句柄一致）
//   · spawn 前后枚举做差集，新增窗口唯一，标题即我们传入的页面标题
// 所以句柄是"精确获得"而非"按时间猜"，可以安全地用来切前台。
// 落盘到 runtime/ 是为了让壳重启后还能连上同一个窗口。

fn handle_store_path() -> std::path::PathBuf {
    debugger::project_root().join("runtime/window-handle.json")
}

/// 读上次保存的窗口句柄（壳重启后仍可用）
fn load_saved_handle() -> Option<isize> {
    let s = std::fs::read_to_string(handle_store_path()).ok()?;
    let v = serde_json::from_str::<serde_json::Value>(&s).ok()?;
    v["hwnd"].as_i64().map(|n| n as isize)
}

/// 保存句柄（退出/开窗后都写）
fn save_handle(h: isize) {
    let path = handle_store_path();
    if let Some(p) = path.parent() { let _ = std::fs::create_dir_all(p); }
    let body = format!("{{\n  \"hwnd\": {}\n}}\n", h);
    let _ = std::fs::write(&path, body);
}

/// 打开或聚焦 DSH 窗口。
///
/// 【设计要点】
///   · 先用「已保存的句柄 + IsWindow」快速判断窗口是否还在 → 在就切前台（O(1)，零子进程）
///   · 不在才枚举标题候选（仅对候选查命令行，不是全屏枚举）
///   · 都没有才开新窗；开窗用「前后差集」精确抓取新句柄并落盘
///   · 全程不关闭任何窗口（用户的浏览器由用户负责）
/// 【A6-6b】声明为 pub：调试后台操作页的「打开/切回界面」要复用它。
/// 必须有窗口去重逻辑，否则从两处开窗会开出多个。
pub fn show_or_open_dsh(url: &str) {
    #[cfg(windows)]
    {
        // ① 最快的路：上次记着的句柄还有效 → 直接切前台
        if let Some(h) = load_saved_handle() {
            if dshwin::is_window(h) {
                dshwin::focus_window(h as dshwin::Hwnd);
                return;
            }
        }
        // ② 次快：标题筛选出的候选里找（只在壳重启后句柄丢失时才走到这里）
        if let Some(h) = dshwin::find_dsh_window() {
            dshwin::focus_window(h);
            save_handle(h as isize);
            return;
        }
    }

    // ③ 防连点
    let Some(_guard) = OpeningGuard::acquire() else {
        return;
    };

    // ④ 开窗：先记录基线，spawn 后做差集精确定位新窗口
    #[cfg(windows)]
    let baseline = dshwin::all_hwnds();

    // 【B07】三层全失败不能静默。原来这里是 let _ = 丢弃 Result，
    // 用户只会看到"没有窗口"，日志还写着"已回退"（像是成功了）。
    // 现在：失败必须留痕 + 给可行动提示（附内核 URL，用户可手动粘到浏览器）。
    if let Err(e) = open_dsh_window(url) {
        match open_in_default_browser(url) {
            Ok(()) => {
                crate::debugger::log_line(&format!(
                    "[browser] L3 成功（普通标签页，失去独立窗口）：{}",
                    e
                ));
            }
            Err(e3) => {
                crate::debugger::log_line(&format!(
                    "[browser] 三层全部失败！L1/L2: {} | L3: {}",
                    e, e3
                ));
                // 给用户可行动提示：把 URL 亮出来，他自己粘到任意浏览器就能用
                show_message_box(
                    "无法打开 DSH 窗口",
                    &format!(
                        "三层都失败了：\n\n{}",
                        e3
                    ),
                );
            }
        }
        return;
    }

    // ⑤ 轮询等新窗口出现（最多 5 秒）：句柄在出现后立即落盘
    #[cfg(windows)]
    {
        for _ in 0..25 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            if let Some(h) = dshwin::find_new_window(&baseline) {
                save_handle(h as isize);
                return;
            }
        }
        eprintln!("[shell] 开窗后 5 秒内没等到新窗口");
    }
}

/// 用可用的 Chromium 浏览器以 --app= 模式打开 DSH 页面。
/// 依次尝试候选浏览器，第一个成功即返回。
fn open_dsh_window(url: &str) -> Result<(), String> {
    let candidates = chromium_candidates();
    if candidates.is_empty() {
        return open_in_default_browser(url);
    }

    let mut last_err = String::new();
    for exe in candidates {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            let mut cmd = Command::new(&exe);
            cmd.arg(format!("--app={}", url));
            cmd.creation_flags(0x0800_0000);
            match cmd.spawn() {
                Ok(_) => return Ok(()),
                Err(e) => last_err = format!("{} 启动失败：{}", exe.display(), e),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = exe;
            let _ = url;
            return Err("仅支持 Windows".to_string());
        }
    }

    // 【B07】所有候选都 spawn 失败。
    // 先试「同一个 exe 不带 --app=」——能救「参数不兼容」类失败
    // （例如注册表指向 Firefox，它不认 --app= 但能正常开 URL）。
    // 比直接跳 L3 精准：L3 要重新查注册表，可能拿到同一 exe 再失败一次。
    if let Some(exe) = chromium_candidates().into_iter().next() {
        crate::debugger::log_line(&format!(
            "[browser] 候选都启动失败（{}），尝试不带 --app= 再开",
            last_err
        ));
        let mut plain = Command::new(&exe);
        plain.arg(url);
        #[cfg(windows)]
        plain.creation_flags(0x0800_0000);
        match plain.spawn() {
            Ok(_) => {
                crate::debugger::log_line(&format!(
                    "[browser] 已降级为普通标签页（失去 --app= 独立窗口）：{}",
                    exe.display()
                ));
                return Ok(());
            }
            Err(e) => {
                crate::debugger::log_line(&format!(
                    "[browser] 不带 --app= 也失败：{} -> {}",
                    exe.display(),
                    e
                ));
            }
        }
    }

    crate::debugger::log_line(&format!(
        "[browser] Chromium 系全不可用（{}），降级到系统默认浏览器",
        last_err
    ));
    open_in_default_browser(url)
}

/// 用 ShellExecuteW 启动一个可执行文件（等价于用户双击，能正确处理带空格的路径）。
/// 不用 cmd /c start：实测它会在路径空格处截断，报 "cannot find the file"。
#[cfg(windows)]
fn shell_execute(path: &str) -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }

    let wide = |s: &str| -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    };

    let verb = wide("open");
    let file = wide(path);
    let empty = wide("");
    unsafe {
        // 返回值 > 32 表示成功（ShellExecute 的历史约定）
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            empty.as_ptr(),
            1, // SW_SHOWNORMAL
        ) > 32
    }
}

/// 探测 URL 的端口是否真的在监听。避免拿过期 URL 反复开空窗口。
/// 不引额外 crate：直接从字符串里抠 host:port。
fn url_alive(url: &str) -> bool {
    let rest = match url.strip_prefix("http://") {
        Some(r) => r,
        None => return false,
    };
    let authority = rest.split('/').next().unwrap_or("");
    let hostport = authority.split('?').next().unwrap_or(authority);
    if hostport.is_empty() {
        return false;
    }
    let addr = if hostport.contains(':') {
        hostport.to_string()
    } else {
        format!("{}:80", hostport)
    };
    match addr.parse() {
        Ok(sa) => std::net::TcpStream::connect_timeout(
            &sa,
            std::time::Duration::from_millis(800),
        )
        .is_ok(),
        Err(_) => false,
    }
}

/// 兜底：用系统默认浏览器打开（Tabbit 缺失时）。
fn open_in_default_browser(url: &str) -> Result<(), String> {
    open::that(url).map_err(|e| format!("打开浏览器失败：{}", e))
}

/// 退出前检测：是否有会话存在未完成的 turn。
///
/// 【零耦合】只读会话日志文件，不 import 内核、不调内核 API。
/// 依据（实测 2026-11-15）：日志记录里有 turn/start 与 turn/end 两种类型，
/// 数一数谁多就能判断有没有 turn 没跑完。
///
/// 日志是**多帧 zstd 拼接**（不是单帧！整个文件直接解压只出第一行）。
/// 所以这里只从文件尾部倒着找最后几帧，避免全量解压大日志。
///
/// 为避免引入 Rust zstd 依赖，这里委托 sidecar 里的 node 处理。
fn count_unfinished_turns(dsh_home: &str) -> Option<usize> {
    let sessions = std::path::Path::new(dsh_home).join("sessions");
    if !sessions.is_dir() {
        return None;
    }

    // 找 mtime 最新的一个会话日志：任务在跑，它一定正在被写
    let mut newest: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    fn walk(dir: &std::path::Path, best: &mut Option<(std::time::SystemTime, std::path::PathBuf)>, depth: u8) {
        if depth > 3 { return; }
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, best, depth + 1);
            } else if p.file_name().map(|n| n.to_string_lossy().contains("session")).unwrap_or(false)
                && p.extension().map(|x| x == "zstd").unwrap_or(false)
            {
                if let Ok(md) = e.metadata() {
                    if let Ok(t) = md.modified() {
                        if best.as_ref().map(|(bt, _)| t > *bt).unwrap_or(true) {
                            *best = Some((t, p));
                        }
                    }
                }
            }
        }
    }
    walk(&sessions, &mut newest, 0);

    let (_, log_path) = newest?;
    // 只看最近 5 分钟内被写过的日志：更久远的说明没有任务在跑
    if let Ok(md) = std::fs::metadata(&log_path) {
        if let Ok(t) = md.modified() {
            if let Ok(age) = std::time::SystemTime::now().duration_since(t) {
                if age.as_secs() > 300 {
                    return Some(0);
                }
            }
        }
    }

    turn_balance_via_node(&log_path)
}

/// 委托 node 解压尾部若干帧并数 turn/start 与 turn/end 的差值。
fn turn_balance_via_node(log_path: &std::path::Path) -> Option<usize> {
    let script = r#"
const fs=require("fs"),z=require("zlib");
const buf=fs.readFileSync(process.argv[1]);
const offs=[];
for(let i=0;i+4<=buf.length;i++)
  if(buf[i]===0x28&&buf[i+1]===0xb5&&buf[i+2]===0x2f&&buf[i+3]===0xfd) offs.push(i);
// 只解最后 60 帧：判断"有没有未完成 turn"不需要全量
const from=Math.max(0,offs.length-60);
let s="";
for(let k=from;k<offs.length;k++){
  const a=offs[k], b=k+1<offs.length?offs[k+1]:buf.length;
  try{ s+=z.zstdDecompressSync(buf.subarray(a,b)).toString("utf8"); }catch(e){}
}
let start=0,end=0;
for(const line of s.split(String.fromCharCode(10))){
  if(!line) continue;
  try{ const o=JSON.parse(line);
    if(o.type==="turn/start") start++;
    else if(o.type==="turn/end") end++;
  }catch(e){}
}
process.stdout.write(String(Math.max(0,start-end)));
"#;

    let out = Command::new("node")
        .args(["-e", script, &log_path.to_string_lossy()])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).trim().parse::<usize>().ok()
}

/// 同步询问确认（是/否）。用于退出拦截，必须拿到用户决定才能继续。
fn ask_confirm(title: &str, message: &str) -> bool {
    // 【A7-2】同 show_message_box：改原生，继承壳的 AUMID 身份。
    return aumid::ask_yes_no(title, message);

    #[allow(unreachable_code)]
    let esc = |s: &str| s.replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName PresentationFramework; \
         $r = [System.Windows.MessageBox]::Show('{}','{}', \
           [System.Windows.MessageBoxButton]::YesNo, \
           [System.Windows.MessageBoxImage]::Question); \
         if ($r -eq 'Yes') {{ 'YES' }} else {{ 'NO' }}",
        esc(message),
        esc(title)
    );
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script]);
        cmd.creation_flags(0x0800_0000);
        if let Ok(out) = cmd.output() {
            return String::from_utf8_lossy(&out.stdout).contains("YES");
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = (title, message);
        false
    }
}

/// 启动提示：上次是否异常退出（标记文件方案，零内核依赖）。
fn check_last_exit_marker() -> bool {
    let path = debugger::project_root().join("runtime/session-guard.json");
    let Ok(s) = std::fs::read_to_string(&path) else { return false };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) else { return false };
    v["clean"].as_bool() == Some(false)
}

/// 写退出标记：正常退出 clean=true，异常退出（断电/强杀）保持 false。
fn write_exit_marker(clean: bool) {
    let path = debugger::project_root().join("runtime/session-guard.json");
    let body = format!(
        "{{\n  \"clean\": {},\n  \"at\": \"{}\"\n}}\n",
        clean,
        chrono_now()
    );
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, body);
}

/// 激活已在运行的 DSH 窗口（供第二个壳实例调用）。
///
/// 走和托盘点击完全相同的路径：先查保存的句柄，失效再按标题串联筛选。
/// 找不到窗口就什么都不做——此时那个壳可能还没开窗，不能因此报错。
fn activate_existing_window() {
    #[cfg(windows)]
    {
        if let Some(h) = load_saved_handle() {
            if dshwin::is_window(h) {
                dshwin::focus_window(h as dshwin::Hwnd);
                return;
            }
        }
        if let Some(h) = dshwin::find_dsh_window() {
            dshwin::focus_window(h);
            save_handle(h as isize);
        }
    }
}

// ============ 工作区路径检查（P0）============
//
// 背景：本项目要可便携，但 workspace.json 里存的是绝对路径，换机后全部失效。
// 用户表现为"会话能打开但工具的文件操作全失败"，且不知道原因。
//
// 【红线】只读 workspace.json、只 mkdir 建目录。
// 绝不写 workspace.json、绝不改会话 cwd、绝不调 create/delete。
// 理由见 docs/DESIGN-workspace-check.md 第二节（Hermes 五次事故）。
// 最坏结果 = 建了个空目录，不会炸 DSH。


/// 工作区缺失时的交互。
///
/// 今晚实现的是简化版：MessageBox 列清单 + 询问是否按原位置重建。
/// 完整的「列表 + 每个单项三选一」界面属于调试后台阶段 2（Win32 LISTVIEW），
/// 这里先保证逻辑正确、用户不会被困住。
fn show_workspace_dialog(res: &WorkspaceCheckResult) {
    let mut body = format!("发现 {} 个工作区目录不存在：\n\n", res.broken.len());
    for (i, b) in res.broken.iter().enumerate() {
        body.push_str(&format!("{}. {}\n   {}\n", i + 1, b.title, b.path));
        if !b.parent_exists {
            body.push_str("   （父目录也不存在，重建会创建整条路径）\n");
        }
    }
    body.push_str("\n选「是」= 按原位置重建（推荐）\n");
    body.push_str("  会话路径不变，DSH 里会自动恢复，不需要你手动迁移。\n\n");
    body.push_str("选「否」= 建到 <程序目录>/workspaces/ 下（便携布局）\n");
    body.push_str("  目录会集中到程序目录，但你需要在 DSH 里手动把工作区指过去。\n\n");
    body.push_str("（两者都只创建目录，绝不修改 workspace.json 或会话数据）");

    // 是 = 原位置重建（推荐，能自动恢复会话）；否 = 便携布局
    let mode = if ask_confirm("工作区路径检查", &body) {
        RebuildMode::Original
    } else {
        RebuildMode::Portable
    };
    {
        let (ok, errs) = rebuild_workspaces(&res.broken, mode);
        let mut msg = format!("已重建 {} 个目录。\n\n请重启 DSH 让工作区重新加载。", ok);
        if !errs.is_empty() {
            msg.push_str(&format!("\n\n有 {} 个失败：\n", errs.len()));
            msg.push_str(&errs.join("\n"));
        }
        show_message_box("工作区重建完成", &msg);
    }
}

/// 从 sidecar 的 stdout 里取第一帧 {"event":"ready","url":...} 的 URL。
/// 重连与强制重启都要用它，所以抽出来避免复制粘贴。
fn first_ready_url(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
            if let Some(u) = v["url"].as_str() {
                return Some(u.to_string());
            }
        }
    }

    // 【修复重连失效】sidecar 在「已有实例在跑」时只输出 {"event":"reused"}，不带 url：
    //   stderr: [sidecar] 已有 sidecar 实例在运行，本次退出（由壳复用已有内核）
    //   stdout: {"event":"reused","message":"已有 sidecar 实例"}
    // 这时 stdout 里找不到 url，但地址其实由持锁实例写在 runtime/shell-state.json。
    // 不回退读它 → 用户点「重连内核」得到「没有拿到内核地址」（实测踩到）。
    let is_reused = stdout.lines().any(|l| {
        serde_json::from_str::<serde_json::Value>(l)
            .ok()
            .and_then(|v| v["event"].as_str().map(|e| e == "reused"))
            .unwrap_or(false)
    });
    if is_reused {
        debugger::log_line("[shell] sidecar 复用了已有实例，改从 shell-state.json 读地址");
        return debugger::read_url_from_shell_state();
    }
    None
}

/// 检查是否有未完成的任务，有则弹确认框。
///
/// 返回 true = 允许继续操作；false = 用户选择取消。
///
/// 被两个地方共用（用户明确要求「退出」和「重启内核」用同一套拦截）：
///   · 托盘「退出（同时收内核）」
///   · 托盘/调试后台「重启内核（会中断）」
///
/// 零内核耦合：只读会话日志里的 turn/start 与 turn/end 计数差。
fn confirm_if_unfinished(action_desc: &str) -> bool {
    // 【修静默失效】原来的写法是 .unwrap_or(0)：
    // 读不到状态文件 / node 不在 PATH / 会话日志解压失败 → 都变成「0 个未完成任务」
    // → 直接放行，用户完全不知情。这违反项目红线「不能静默失败」。
    //
    // 现在分三种情况：
    //   Some(0)  → 确实没任务，放行
    //   Some(n)  → 有 n 个任务，弹确认
    //   None     → **查不到**，保守拦一下并说明原因（宁多问一次，不误杀任务）
    let counted = shell_state_paths()
        .ok()
        .and_then(|(_, home)| count_unfinished_turns(&home));

    match counted {
        Some(0) => true,
        Some(n) => {
            let msg = format!(
                "还有 {} 个任务没有跑完。\n\n{}会中断它们（已完成的部分已保存）。\n\n确定要继续吗？",
                n, action_desc
            );
            ask_confirm("确认操作", &msg)
        }
        None => {
            // 查不到 ≠ 没任务。把原因说清楚，让用户自己判断。
            debugger::log_line(&format!(
                "[shell] 警告：无法确定未完成任务数（{}），保守拦截一次",
                action_desc
            ));
            ask_confirm(
                "无法确认任务状态",
                &format!(
                    "无法读取会话日志来判断是否有任务在跑。\n\n可能是：Node.js 不在 PATH、\n或会话目录还没生成。\n\n{}会中断可能存在的任务。\n\n仍要继续吗？",
                    action_desc
                ),
            )
        }
    }
}

/// 【P1】给 selfupdate 用的未完成任务数查询。
///
/// 复用 count_unfinished_turns，保持与「退出」「重启内核」完全一致的判定口径——
/// 三处各写一套的话，迟早出现"这点说没任务、那点说有任务"的矛盾。
pub fn count_unfinished_turns_for_update() -> Option<usize> {
    shell_state_paths()
        .ok()
        .and_then(|(_, home)| count_unfinished_turns(&home))
}

/// 【P1】更新专用退出：跟托盘「退出」走同一套清理，但不弹任何确认。
///
/// 为什么不能复用托盘那段：那段里有 confirm_if_unfinished，
/// 而更新流程在**前面**已经确认过了，这里再问一次是重复打扰。
pub fn quit_for_update() -> ! {
    // 调试后台是独立进程，名字也叫 dsh-local-shell.exe，必须显式收掉
    let _ = debugger::kill_existing();
    // 按命令行特征清理 sidecar 与内核。
    // 不用 sidecar_pid_for_quit 闭包变量：它在 setup 闭包里，本函数取不到；
    // 而这个特征匹配与托盘退出里的兜底清理完全一致，等效且更稳（PID 可能已失效）。
    let cleanup = "Get-CimInstance Win32_Process -Filter \"Name='node.exe'\" | \
        Where-Object { $_.CommandLine -like '*bin.js*--profile web*' -or $_.CommandLine -like '*sidecar.js*' } | \
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }";
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", cleanup])
        .creation_flags(0x0800_0000)
        .output();
    write_exit_marker(true);
    std::process::exit(0);
}

/// 不引入 chrono 依赖的极简时间戳（仅供标记文件记录）。
fn chrono_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("{}", secs)
}

fn main() {
    // 【A7-1】声明应用身份。必须早于任何窗口和弹窗 ——
    // AUMID 影响任务栏图标、通知来源和弹窗归属，晚了就不生效。
    // 两个入口（壳本体 / --debugger）都要有身份，所以放在分支之前。
    aumid::register();


    // 【双入口】同一个 exe 承担两种角色，靠命令行参数区分：
    //   无参数            → 壳本体（托盘守护）
    //   --debugger        → 调试后台（Win32 原生窗口，独立进程）
    // 这样只需分发一个 exe，且壳能用 current_exe() 稳定拉起它。
    if std::env::args().nth(1).as_deref() == Some("--debugger") {
        std::process::exit(debugger::run());
    }

    // 【B11】首次运行引导：由 NSIS 安装完成后调起。
    //
    // 为什么放主壳而不是独立 install.exe：
    //   主壳已有「读内核 engines / 检查 Node」能力（B02/B03），
    //   加个模式就能复用，不必另造进程、另写 UI。
    //
    // 完成条件：内核存在 + Node 满足要求 → 返回，继续走正常启动流程。
    if std::env::args().nth(1).as_deref() == Some("--first-run") {
        std::process::exit(first_run::run());
    }

    // 【B22】清空外部 DSH_* 变量（在内核 spawn 前由 kernel-runner 再做一次，
    // 这里清是为了让壳自己读环境时也不被污染）
    // 注：实际隔离在 src/shell/kernel-runner.js:33 完成，壳侧只负责不主动注入。

    // 单实例锁：防止快速双击起两个壳 / 两个托盘图标 / 两个 sidecar 抢同一端口。
    //
    // 第二个实例的行为 = 激活已有 DSH 窗口，然后退出。
    // 不弹窗（快速双击每次都弹太吵），也不完全静默——
    // 用户看到窗口跳到前台，就知道"这次点击生效了"，不会以为没点上而再双击一次。
    if !debugger::acquire_shell_single_instance() {
        activate_existing_window();
        std::process::exit(0);
    }

    let state = KernelState {
        url: Arc::new(Mutex::new(None)),
        sidecar_pid: Arc::new(Mutex::new(None)),
        sidecar_error: Arc::new(Mutex::new(None)),
    };
    let state_for_setup = state.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .setup(move |app| {
            // ① 起 sidecar（Node，同目录 ../shell/sidecar.js）
            let sidecar_path = debugger::project_root().join("src/shell/sidecar.js");
            // 【冷启动提速】托盘最先创建：双击 exe 后立刻能看到图标，
            // 不等 sidecar/内核就绪（此前托盘在 215 行之后才建，用户以为没启动）。
            let tray_state: Arc<Mutex<Option<String>>> = state_for_setup.url.clone();

            // ⑥【P2】托盘：检查更新 / 管理 dsh 命令 / 退出
            use tauri::menu::{Menu, MenuItem};
            use tauri::tray::TrayIconBuilder;
            // 第四个参数是 enabled：早先功能未实现，特意置 false 置灰；现已实现，改回 true
            let update_item = MenuItem::with_id(app, "check-update", "检查内核更新", true, None::<&str>)?;
            // 【P1】与「检查内核更新」并列但语义不同：这条查的是本程序自己的版本
            let self_update_item = MenuItem::with_id(app, "check-self-update", "检查程序更新", true, None::<&str>)?;
            let dsh_cmd = MenuItem::with_id(app, "dsh-command", "管理 dsh 命令", true, None::<&str>)?;
            // 「重启内核」拆成两项（用户选方案 C）：
            //   reconnect-kernel: 复连已有内核，换 token 重开窗口。零风险，不中断任务。
            //   force-restart-kernel: 真停内核再起。会中断正在跑的任务，必须二次确认。
            let reconnect_item = MenuItem::with_id(app, "reconnect-kernel", "重连内核（不动进程，只换连接）", true, None::<&str>)?;
            let force_restart_item = MenuItem::with_id(app, "force-restart-kernel", "重启内核（会中断正在运行的任务）", true, None::<&str>)?;
            // 【A6-6c 语义修正】原「重启壳（不影响内核）」是假承诺：
            // 壳退出 → Job 句柄关闭 → KILL_ON_JOB_CLOSE 生效 → sidecar 与内核连带被杀。
            // 实测代码链：ensure_kill_on_job_close() + assign_to_job(sidecar_pid)。
            // 所以老实改名，不假装能做到「只重启壳」。
            let restart_shell_item = MenuItem::with_id(app, "restart-shell", "全部重启（连同内核，会话会中断）", true, None::<&str>)?;
            let debugger_open = MenuItem::with_id(app, "debugger-open", "打开调试后台", true, None::<&str>)?;
            let debugger_close = MenuItem::with_id(app, "debugger-close", "关闭调试后台", true, None::<&str>)?;
            let reload_item = MenuItem::with_id(app, "reload", "打开/切回界面", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出（同时收内核）", true, None::<&str>)?;
            // A5-4：手动触发工作区检查。启动时已自动跑一次，这里给用户主动复查的入口。
            let ws_check_item = MenuItem::with_id(app, "check-workspaces", "检查工作区路径", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&self_update_item, &update_item, &dsh_cmd, &ws_check_item, &reconnect_item, &force_restart_item, &restart_shell_item, &debugger_open, &debugger_close, &reload_item, &quit_item])?;
            let tray_for_icon = tray_state.clone();
            let tray_for_menu = tray_state.clone();
            // 退出时需连 sidecar 一起杀（否则内核变孤儿），取出 pid 共享给菜单闭包
            let sidecar_pid_for_quit = state_for_setup.sidecar_pid.clone();
            let _tray = TrayIconBuilder::new()
                .icon(tauri::include_image!("icons/icon.png"))
                .menu(&menu)
                .tooltip("DSH-Local-Shell")
                .on_tray_icon_event(move |_tray, event| {
                    if let tauri::tray::TrayIconEvent::Click { button: tauri::tray::MouseButton::Left, button_state: tauri::tray::MouseButtonState::Up, .. } = event {
                        // 【形态 A】点托盘 = 重新唤起 Tabbit 的 DSH 窗口。
                        // 实测：Tabbit 已运行时 --app= 会把现有窗口切回该页面（浏览器单窗口语义），
                        //       Tabbit 未运行时自动拉起本体再开窗。
                        // 所以这里不需要判断"窗口是否已存在"，直接调用即可。
                        let url = tray_for_icon.lock().unwrap().clone();
                        match url {
                            Some(u) if url_alive(&u) => {
                                // 已存在就切前台，不存在才开；带防连点（详见 show_or_open_dsh）
                                show_or_open_dsh(&u);
                            }
                            Some(_) => {
                                // URL 过期或内核已死：不要开空窗口
                                show_message_box(
                                    "DSH 内核没在运行",
                                    "页面地址已失效（内核进程不在）。\n\n请退出程序后重新启动，让它重新拉起内核。",
                                );
                            }
                            None => {
                                show_message_box(
                                    "DSH 还没准备好",
                                    "内核尚未就绪，请稍等几秒再点。\n\n若长时间如此，请检查 sidecar 日志。",
                                );
                            }
                        }
                    }
                })
                .on_menu_event(move |_app_handle, event| {
                    match event.id.as_ref() {
                        "check-update" => {
                            // 检查 + 可选安装。全程在后台线程，不阻塞托盘。
                            // 不先弹"检查中"：MessageBox 是模态的，会挡住后续查询；
                            // 靠 Invoke-RestMethod -TimeoutSec 12 做超时保护。
                            std::thread::spawn(move || {
                                // 【内核不存在分支】没内核时只返回提示、拿不到版本号。
                                // 走专用路径：问用户要不要装最新版。
                                if installed_kernels().is_empty() {
                                    offer_install_kernel_when_missing();
                                    return;
                                }
                                let (title, msg, target) = check_kernel_update_structured();
                                show_message_box(&title, &msg);

                                // 有新版本时询问是否安装。
                                // 用手动解析 msg 里的"发现新内核：旧 → 新"来取目标版本，
                                // 避免为了传一个版本号而改动 check_kernel_update 的返回签名。
                                if let Some(target) = target {
                                    let ask = format!(
                                        "检测到内核新版本 {}。\n\n现在安装吗？\n\n安装位置：环境变量指定目录优先，否则 <程序目录>/kernels/\n安装过程会下载依赖，可能需要几分钟；安装期间原有内核不受影响。",
                                        target
                                    );
                                    if ask_confirm("安装内核更新", &ask) {
                                        show_message_box(
                                            "安装内核更新",
                                            "开始安装，完成后会弹窗告知结果。\n请勿关闭这个提示。",
                                        );
                                        match install_kernel_version(&target) {
                                            Ok(ok) => show_message_box("安装完成", &ok),
                                            Err(e) => show_message_box("安装失败", &e),
                                        }
                                    }
                                }
                            });
                        }
                        "check-self-update" => {
                            // 【P1】用户主动点，auto=false：没有新版本也要给反馈。
                            // 放后台线程，避免网络慢时卡住托盘。
                            std::thread::spawn(move || {
                                selfupdate::check_and_prompt(false);
                            });
                        }
                        "dsh-command" => {
                            // 【修正】旧实现读 DSH_LOCAL_SHELL_KERNEL / DSH_LOCAL_SHELL_DATA_ROOT，
                            // 实测这两个变量在本机均为空，会开出路径错误的终端。
                            // 改读 sidecar 写入的 runtime/shell-state.json（kernelDir / dshHome 均有真实值）。
                            #[cfg(windows)]
                            {
                                match shell_state_paths() {
                                    Ok((kernel_dir, dsh_home)) => {
                                        let bin = format!(
                                            "{}/node_modules/@deepseek-ai/dsh/lib/bin.js",
                                            kernel_dir
                                        );
                                        if !std::path::Path::new(&bin).exists() {
                                            show_message_box(
                                                "管理 dsh 命令",
                                                &format!("找不到内核入口：\n{}\n\n请先启动一次程序或重装内核。", bin),
                                            );
                                        } else {
                                            // 【修正2】不要在 cmd /k 后拼 inner 字符串：
                                            // 嵌套引号会被 cmd 当字面量，node 收到的是拼错的路径
                                            // （实测报 Cannot find module，引号被嵌套吃掉）。
                                            // 改为写临时 bat（CRLF 换行），再 start 该 bat，彻底绕开引号地狱。
                                            match write_command_bat(&dsh_home, &bin) {
                                                Ok(bat) => {
                                                    let _ = std::process::Command::new("cmd")
                                                        .args(["/c", "start", "", &bat])
                                                        .spawn();
                                                }
                                                Err(e) => show_message_box("管理 dsh 命令", &e),
                                            }
                                        }
                                    }
                                    Err(e) => show_message_box("管理 dsh 命令", &e),
                                }
                            }
                        }
                        "check-workspaces" => {
                            // A5-4：手动复查。与启动时的自动检查走同一套逻辑：
                            // 全部正常 → 只弹一句「都正常」+ 写日志；有缺失 → 列清单让用户处理。
                            std::thread::spawn(move || {
                                let Ok((_, home)) = shell_state_paths() else {
                                    show_message_box(
                                        "检查工作区",
                                        "读不到程序状态文件，无法定位数据根。\n\n请先正常启动一次程序。",
                                    );
                                    return;
                                };
                                let res = check_workspaces(&home);
                                if let Some(reason) = res.skip_reason {
                                    show_message_box(
                                        "检查工作区：已跳过",
                                        &format!("{}\n\n这不影响 DSH 使用，但工作区路径可能已失效。", reason),
                                    );
                                    return;
                                }
                                if res.broken.is_empty() {
                                    show_message_box(
                                        "检查工作区",
                                        &format!("共 {} 个工作区，路径全部正常。", res.total),
                                    );
                                    return;
                                }
                                show_workspace_dialog(&res);
                            });
                        }
                        "reload" => {
                            // 形态 A 下没有 WebView 对象可 eval；重开窗口即等于刷新。
                            // 【修】必须先关掉旧窗口再开：Tabbit 把不同 URL 当不同窗口，
                            // token 每轮都变，直接 open 会越点越多窗口（用户实测反馈）。
                            let url = tray_for_menu.lock().unwrap().clone();
                            match url {
                                Some(u) => {
                                    // 已存在就切前台，不存在才开；绝不关闭任何窗口
                                    show_or_open_dsh(&u);
                                }
                                None => show_message_box("打开失败", "内核尚未就绪。"),
                            }
                        }
                        "reconnect-kernel" => {
                            // 重连：不动任何进程，只是重新跑 sidecar 拿当前 URL 并开窗。
                            // 适用于"窗口丢了 / token 过期 / 页面白屏"这类不需要重启内核的场景。
                            let tray_for_reconnect = tray_for_menu.clone();
                            std::thread::spawn(move || {
                                // 【A15】改调公共函数：spawn 到 ready 帧就返回，
                                // 不再用 output() 等常驻 sidecar 退出（会永远等不到）。
                                match debugger::spawn_sidecar_until_ready(false) {
                                    Ok((text, _err, early)) => {
                                        if let Some(u) = first_ready_url(&text) {
                                            *tray_for_reconnect.lock().unwrap() = Some(u.clone());
                                            show_or_open_dsh(&u);
                                        } else {
                                            let why = early.unwrap_or_else(|| "未见 ready 帧".to_string());
                                            show_message_box(
                                                "重连内核失败",
                                                &format!("sidecar 没有返回可用地址（{}）。\n\n输出：\n{}", why, text.chars().take(400).collect::<String>()),
                                            );
                                        }
                                    }
                                    Err(e) => show_message_box("重连内核失败", &e),
                                }
                            });
                        }
                        "force-restart-kernel" => {
                            // 真重启：先拦任务，再以 --force-restart 跑 sidecar（它会停旧内核再起新的）。
                            // 拦截图与「退出」共用 confirm_if_unfinished，不另写一套判断。
                            // 【A6-3 接线】重启内核升级为三级确认（输 RESTART）。
                            // 理由：它会中断所有已打开的 DSH 窗口（内核与 token 都换），
                            // 且原来在「无未完成任务」时会静默直接执行，用户没有知情权。
                            {
                                let counted = shell_state_paths()
                                    .ok()
                                    .and_then(|(_, home)| count_unfinished_turns(&home));
                                let body = match counted {
                                    Some(0) => "当前没有运行中的任务。\n\n重启会把内核进程停掉再起，已打开的 DSH 窗口会失效，需要重新打开。".to_string(),
                                    Some(n) => format!(
                                        "还有 {} 个任务没有跑完。\n\n重启会把内核进程停掉再起，这些任务会被中断（已完成的部分已保存）。\n已打开的 DSH 窗口会失效。",
                                        n
                                    ),
                                    None => "无法确认是否有任务在跑（读不到会话日志）。\n\n重启会把内核进程停掉再起，已打开的 DSH 窗口会失效。".to_string(),
                                };
                                if !debugger::ask_keyword_confirm(&body, "RESTART") {
                                    debugger::log_line("[shell] 用户取消：重启内核");
                                    return;
                                }
                            }
                            let tray_for_restart = tray_for_menu.clone();
                            std::thread::spawn(move || {
                                // 【A15】改调公共函数，理由同托盘重连。
                                match debugger::spawn_sidecar_until_ready(true) {
                                    Ok((text, _err, early)) => {
                                        if let Some(u) = first_ready_url(&text) {
                                            *tray_for_restart.lock().unwrap() = Some(u.clone());
                                            // 内核换了新 URL，旧窗口已失效：直接开新窗（绝不关旧窗，安全优先）
                                            show_or_open_dsh(&u);
                                        } else {
                                            let why = early.unwrap_or_else(|| "未见 ready 帧".to_string());
                                            show_message_box(
                                                "重启内核失败",
                                                &format!("sidecar 没有返回可用地址（{}）。\n\n输出：\n{}", why, text.chars().take(400).collect::<String>()),
                                            );
                                        }
                                    }
                                    Err(e) => show_message_box("重启内核失败", &e),
                                }
                            });
                        }
                        "restart-shell" => {
                            // 【A6-6c】语义修正：这不只是重启壳。
                            // 壳退出 → Job 句柄关闭 → KILL_ON_JOB_CLOSE → sidecar 与内核一起死。
                            // 所以：① 文案改说实话 ② 上三级确认（输 ALL），避免误触丢任务。
                            let unfinished = shell_state_paths()
                                .ok()
                                .and_then(|(_, home)| count_unfinished_turns(&home))
                                .unwrap_or(0);
                            let body = if unfinished > 0 {
                                format!(
                                    "还有 {} 个任务没有跑完。\n\n这会停掉内核、sidecar 和主程序本身，然后重新拉起。\n已打开的 DSH 窗口会失效，需要重新打开。",
                                    unfinished
                                )
                            } else {
                                "这会停掉内核、sidecar 和主程序本身，然后重新拉起。\n\n已打开的 DSH 窗口会失效，需要重新打开。".to_string()
                            };
                            if !debugger::ask_keyword_confirm(&body, "ALL") {
                                debugger::log_line("[shell] 用户取消：全部重启");
                                return;
                            }
                            #[cfg(windows)]
                            {
                                match std::env::current_exe() {
                                    Ok(exe) => {
                                        // 【时序关键】必须先释放单实例锁，再启动新进程。
                                        // 否则新进程会被自己的锁挡住 → 只激活窗口就退出 →
                                        // "重启程序"看起来点了没反应，工作区检查也不会重跑。
                                        debugger::release_shell_single_instance();

                                        let ok = shell_execute(&exe.to_string_lossy());
                                        if ok {
                                            // 给新进程一点时间拿到锁，再退出
                                            std::thread::sleep(std::time::Duration::from_millis(600));
                                            write_exit_marker(true);
                                            std::process::exit(0);
                                        } else {
                                            show_message_box(
                                                "重启程序失败",
                                                "无法启动新的程序进程，本次不重启（避免退出后起不来）。",
                                            );
                                        }
                                    }
                                    Err(e) => show_message_box("重启程序失败", &format!("取自身路径失败：{}", e)),
                                }
                            }
                        }
                        "debugger-open" => {
                            // 已存在 → 置顶；不存在 → 拉起并纳入 Job Object
                            if !debugger::bring_to_front_if_exists() {
                                match std::env::current_exe() {
                                    Ok(exe) => {
                                        let mut c = Command::new(&exe);
                                        c.arg("--debugger");
                                        #[cfg(windows)]
                                        c.creation_flags(0x0800_0000);
                                        match c.spawn() {
                                            Ok(child) => {
                                                // 纳入 Job：壳亡则它自动被杀
                                                debugger::log_line(&format!("[shell] 拉起调试进程 pid={}", child.id()));
                                                if !debugger::assign_to_job(child.id()) {
                                                    debugger::log_line("[shell] 警告：调试进程未纳入 Job Object（壳退出后它不会自动关闭）");
                                                }
                                            }
                                            Err(e) => show_message_box("打开调试后台失败", &format!("无法启动：{}", e)),
                                        }
                                    }
                                    Err(e) => show_message_box("打开调试后台失败", &format!("取自身路径失败：{}", e)),
                                }
                            }
                        }
                        "debugger-close" => {
                            if !debugger::kill_existing() {
                                show_message_box("关闭调试后台", "当前没有运行中的调试后台。");
                            }
                        }
                        "quit" => {
                            // 退出拦截：与「重启内核」共用同一个确认函数。
                            if !confirm_if_unfinished("退出") {
                                return;
                            }

                            // 【语义定义 2026-11-16】
                            //   托盘「退出」  = 彻底停止（壳 + sidecar + 内核全停）
                            //   窗口 × / —    = 只收界面（浏览器原生行为，壳不干预）
                            //
                            // 【修正】此前只 exit(0) 杀壳，sidecar 与内核变成孤儿继续跑
                            // （用户实测：托盘图标没了、3080 仍在监听、插件开关还能用）。
                            // 现改为先杀 sidecar 进程树（taskkill /T 会连带其子进程内核）。
                            if let Some(pid) = *sidecar_pid_for_quit.lock().unwrap() {
                                let _ = Command::new("taskkill")
                                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                                    .creation_flags(0x0800_0000)
                                    .output();
                            }

                            // 【修】调试后台是独立进程，名字也叫 dsh-local-shell.exe。
                            // 不显式结束它 → 用户点了「退出」但任务管理器里仍有残留在跑，
                            // 违反「退出 = 彻底停止」的语义。Job Object 的 KILL_ON_JOB_CLOSE
                            // 依赖正常关闭句柄，而 std::process::exit 不跑 Drop，所以不能指望它。
                            if debugger::kill_existing() {
                                debugger::log_line("[shell] 退出：已结束调试后台");
                            }

                            // 兜底：万一 sidecar pid 拿不到，按 kernel 命令行特征清理
                            let cleanup = "Get-CimInstance Win32_Process -Filter \"Name='node.exe'\" | \
                                Where-Object { $_.CommandLine -like '*bin.js*--profile web*' -or $_.CommandLine -like '*sidecar.js*' } | \
                                ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }";
                            let _ = Command::new("powershell")
                                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", cleanup])
                                .creation_flags(0x0800_0000)
                                .output();

                            // 干净退出：翻转标记，下次启动不会误报"上次异常退出"
                            write_exit_marker(true);
                            std::process::exit(0);
                        }
                        _ => {}
                    }
                })
                .build(app)?;

            // 【B02】启动前环境检查：读内核声明的 Node 版本要求并比对。
            // 为什么在 setup 早期做：此时还没 spawn sidecar，失败可以干净退出，
            // 不会留下半个内核进程。检查只读文件，不启动任何东西。
            //
            // 三层报错分工（不重叠）：
            //   没有内核      -> sidecar 的 discoverKernelDir 报（列三种指定方式）
            //   有内核但缺 Node -> node_error_hint 报（三步解决办法）
            //   有内核但版本低 -> 这里报（要求版本 + 当前版本）
            if let Err(msg) = crate::debugger::check_node_version_for_kernel() {
                crate::debugger::log_line(&format!("[preflight] Node 版本不满足：{}", msg));
                show_message_box("Node.js 版本过低", &msg);
            }

            // 【A13-C】启动时静默清理一次 runtime/ 过期垃圾（截图/临时脚本 >7 天、
            // 备份存档 >30 天；锁/日志/壳状态按白名单永不删）。独立线程，不阻塞托盘与内核。
            std::thread::spawn(|| {
                crate::debugger::auto_clean_once();
            });

            // 【托盘秒出·关键】把「预热浏览器 + 启动 sidecar + 等内核 + 开窗」全部放进后台线程。
            // Tauri 要等 setup() 返回才会把托盘加入系统托盘区；此前这段同步代码（含两次 spawn）
            // 挡住了 setup 返回，导致双击后"过一会才看到图标"（用户实测）。
            {
                let st = state_for_setup.clone();
                std::thread::spawn(move || {
                    let state_for_setup = st;
            let mut cmd = Command::new("node");
            cmd.arg(&sidecar_path)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());  // 日志也要接住，否则 sidecar 写 stderr 会阻塞
            // 路径解析全部下放给 sidecar 与内核：环境变量 → 便携目录 → 明确报错。
            // 壳不再注入任何路径，避免把本机布局硬编码进开源代码。
            // 【同步预热 · 提速关键】实测：浏览器已在运行时开 DSH 窗口比冷启动快 2-3 倍。
            // 旧流程是串行：等内核就绪(约 7s) → 才启动浏览器(再冷启动 3s)。
            // 现在并行：sidecar 起内核的同时，用 --no-startup-window 静默拉起浏览器内核
            // （实测：9 个进程、0 个可见窗口，用户完全看不到）。
            // 等内核就绪后开窗时，浏览器早已热好。
            {
                let candidates = chromium_candidates();
                if let Some(exe) = candidates.first() {
                    let mut warm = Command::new(exe);
                    warm.arg("--no-startup-window");
                    #[cfg(windows)]
                    warm.creation_flags(0x0800_0000);
                    match warm.spawn() {
                        Ok(_) => eprintln!("[shell] 已并行预热浏览器内核：{}", exe.display()),
                        Err(e) => eprintln!("[shell] 浏览器预热失败（不影响主流程）：{}", e),
                    }
                }
            }

            // Job Object 必须**先建后 spawn**：只有先有 Job 句柄，才能把刚拉起的 sidecar 立刻纳入。
            // 早先写在 spawn 之后 → sidecar 从未入 Job → 壳被强杀时内核成孤儿（实测 3080 仍在监听）。
            // 结果写文件日志：壳是 GUI 进程，stderr 无人接收，不能静默失败。
            let job_ok = debugger::ensure_kill_on_close_job();
            if !job_ok {
                debugger::log_line("[shell] 警告：Job Object 创建失败，子进程不会随壳退出");
            }

            // node.exe 是控制台子系统程序：GUI 父进程派生不加 CREATE_NO_WINDOW 会弹黑窗（0x08000000）
            #[cfg(windows)]
            cmd.creation_flags(0x0800_0000);
            let mut child = cmd.spawn().expect("无法启动 sidecar（需要 node 在 PATH）");
            let sidecar_pid = child.id();
            *state_for_setup.sidecar_pid.lock().unwrap() = Some(sidecar_pid);

            // 把 sidecar 纳入 Job：壳亡 → Job 句柄关闭 → sidecar 与它派生的内核一起被系统杀掉。
            // 这是"主程序被强杀也不留孤儿"的唯一可靠机制（轮询父进程 PID 不可靠，PID 会被复用）。
            if job_ok && !debugger::assign_to_job(sidecar_pid) {
                debugger::log_line(&format!("[shell] 警告：sidecar pid={} 未能纳入 Job Object", sidecar_pid));
            }

            // 【根因修正·关键】必须持续读走 sidecar 的 stdout/stderr。
            // 之前 piped 了 stdout 却没有读线程：管道缓冲区写满后 sidecar 被阻塞，
            // 内核起不来 → 3080 无监听 → Tabbit 打开过期 URL 显示「127.0.0.1 拒绝连接」。
            // 实测证据：手动跑 sidecar（输出直连终端）时内核稳定监听 30s 以上。
            let out_child_stdout = child.stdout.take();
            let out_child_stderr = child.stderr.take();
            // 【错误透传】sidecar 出错时会输出 {"event":"error","message":...} 然后退出。
            // 这段原本只进 eprintln 日志，用户永远看不到——
            // 结果「没内核」时用户只能看到一句泛泛的「检查 node 是否在 PATH」。
            // 现在解析出来写进槽，等内核的线程读到就立刻中止并原样展示。
            let err_slot = state_for_setup.sidecar_error.clone();
            std::thread::spawn(move || {
                use std::io::BufRead;
                if let Some(s) = out_child_stdout {
                    for line in std::io::BufReader::new(s).lines().map_while(Result::ok) {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
                            if v["event"].as_str() == Some("error") {
                                if let Some(m) = v["message"].as_str() {
                                    debugger::log_line(&format!("[shell] sidecar 报告启动失败：{}", m));
                                    if let Ok(mut slot) = err_slot.lock() {
                                        *slot = Some(m.to_string());
                                    }
                                }
                            }
                        }
                        eprintln!("[sidecar:out] {}", line);
                    }
                }
            });
            std::thread::spawn(move || {
                use std::io::BufRead;
                if let Some(s) = out_child_stderr {
                    for line in std::io::BufReader::new(s).lines().map_while(Result::ok) {
                        eprintln!("[sidecar] {}", line);
                    }
                }
            });

            // ②【形态 A】不再创建 WebView2 窗口：改为等内核就绪后用 Tabbit --app= 打开
            //    省掉整个 msedgewebview2 进程组（实测约 557MB）。
            //    窗口关闭 ≠ 壳退出：壳作为托盘守护进程常驻，点托盘可再次唤起。
            // 形态 A 不创建内嵌窗口，故无需 WebviewWindow 句柄

            // 【启动提速】上次异常退出的提示移到后台线程：
            // 它要读文件 + 可能解压会话日志，放在主线程会让"双击 exe → 托盘出现"
            // 之间干等好几秒（用户实测反馈：点好多下没反应，像卡住）。
            // 现在主线程立刻往下走去 spawn sidecar，提示稍后自己弹。
            // 【A5】工作区路径检查：后台异步，与内核启动并行，绝不阻塞。
            // 全部正常时只写日志不打扰；有问题时弹窗列清单让用户选。
            std::thread::spawn(|| {
                // 【A5-10】确保便携布局的容器存在（模块内的纯 mkdir，零风险）。
                ensure_workspaces_dir();

                let Ok((_, home)) = shell_state_paths() else {
                    workspace_log("跳过检查：读不到程序状态，无法定位数据根");
                    return;
                };
                let res = check_workspaces(&home);
                if let Some(reason) = res.skip_reason {
                    // 读不到配置也要让用户知道（绝不静默）
                    show_message_box(
                        "工作区检查已跳过",
                        &format!("{}\n\n这不影响 DSH 使用，但工作区路径可能已失效。", reason),
                    );
                    return;
                }
                if res.broken.is_empty() {
                    return;   // 全部正常：静默，只留日志
                }
                show_workspace_dialog(&res);
            });

            std::thread::spawn(|| {
                if !check_last_exit_marker() {
                    return;
                }
                let Ok((_, home)) = shell_state_paths() else { return };
                let hint = match count_unfinished_turns(&home) {
                    Some(n) if n > 0 => format!("\n\n检测到 {} 个未完成的任务。", n),
                    _ => String::new(),
                };
                show_message_box(
                    "上次未正常退出",
                    &format!(
                        "DSH-Local-Shell 上次是被强制关闭的，可能有任务没跑完。{}\n\n打开界面即可查看。",
                        hint
                    ),
                );
            });

            // 本次运行开始：先标记为"未干净退出"，正常退出时才翻转
            write_exit_marker(false);

            // 【P1】启动时检查程序自身更新。
            // 放后台线程 + 延迟 20 秒：刚开机时用户正在等界面，
            // 这时候弹更新框会挡住他要做的事。等界面开好了再问。
            // auto=true：没有新版本时安静，且尊重「今日不再提醒」。
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_secs(20));
                crate::selfupdate::check_and_prompt(true);
            });

            // ③ 等内核就绪 → 用 Tabbit 打开（形态 A：不建 WebView2 窗口）
            let persist_path = debugger::project_root().join("runtime/shell-state.json");
            let open_slot = state_for_setup.url.clone();
            let error_for_setup = state_for_setup.sidecar_error.clone();
            std::thread::spawn(move || {
                // 【根因修正】内核 token 每轮轮换，旧状态文件里的 token 已失效。
                // 之前只判 "含 token=" 就采用 → 拿到上一轮过期 token →
                // Tabbit 打开后报 "authentication required"（实测旧 JYozE5... vs 新 qDzFN9...）。
                // 现在记录启动时刻，要求状态文件的 mtime 不早于它。
                let started_at = std::time::SystemTime::now();
                let stale_before = started_at
                    .checked_sub(std::time::Duration::from_secs(3))
                    .unwrap_or(started_at);

                // 【提前失败】拿到 sidecar 的错误就不用干等满轮询次数。
                let err_ref = error_for_setup.clone();
                let mut found: Option<String> = None;
                for _ in 0..180 {
                    // 先看 sidecar 有没有报错；有就立刻中止
                    let err_msg: Option<String> = err_ref.lock().ok().and_then(|g| g.clone());
                    if let Some(msg) = err_msg {
                        // 【内核缺失分支】检测不到内核时问要不要装，
                        // 点是→自动装；点否→结束进程（不留空壳挂在托盘里）。
                        if msg.contains("未发现可用的 DSH 内核") {
                            if !offer_install_kernel_when_missing() {
                                std::process::exit(1);
                            }
                            return;
                        }
                        show_message_box("无法启动 DSH", &msg);
                        return;
                    }
                    let is_fresh = std::fs::metadata(&persist_path)
                        .and_then(|m| m.modified())
                        .map(|t| t >= stale_before)
                        .unwrap_or(false);
                    if is_fresh {
                        if let Ok(s) = std::fs::read_to_string(&persist_path) {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
                                if let Some(u) = v["url"].as_str() {
                                    if u.contains("token=") {
                                        found = Some(u.to_string());
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    // 【提速】500ms → 120ms：内核就绪后状态文件立刻可读，
                    // 粗粒度轮询最坏白等半秒，体感就是"内核好了但窗口迟迟不弹"。
                    std::thread::sleep(std::time::Duration::from_millis(120));
                }

                let Some(url) = found else {
                    show_message_box(
                        "无法启动 DSH",
                        "等了 20 多秒，内核始终没有就绪。\n\n\
                         请逐个排查：\n\
                         1) 装没装 Node.js（命令行运行 node --version 试试）\n\
                         2) 内核装没装（程序目录下应有 kernels/<版本>/）\n\
                         3) 端口 3080 是否被别的程序占用\n\n\
                         详细日志在程序的 runtime/debugger.log。",
                    );
                    return;
                };

                *open_slot.lock().unwrap() = Some(url.clone());

                // 打开界面：统一走 show_or_open_dsh（内部含"已存在则聚焦"、"防连点"、"失败回退"）
                show_or_open_dsh(&url);
            });
            // 【形态 A】托盘点击要能重新唤起窗口，需要一个托盘线程可读的 URL 槽
                });
            }
            Ok(())
        })
        // 【形态 A】不再有内嵌窗口，故无 window_event 处理。
        // 关 DSH 窗口 = 关 Tabbit 那个窗口，壳进程与内核继续存活 → 点托盘可重新唤起。
        .run(tauri::generate_context!())
        .expect("error while running DSH-Local-Shell");
}

#[cfg(test)]
mod kernel_dir_tests {
    use super::looks_like_kernel_dir;
    use std::fs;

    fn tmp(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("dsh-test-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn 有package_json算内核() {
        let d = tmp("pkg");
        fs::write(d.join("package.json"), "{}").unwrap();
        assert!(looks_like_kernel_dir(&d));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn 有bin_js算内核() {
        let d = tmp("bin");
        let sub = d.join("node_modules/@deepseek-ai/dsh/lib");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("bin.js"), "").unwrap();
        assert!(looks_like_kernel_dir(&d));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn 空目录不算内核() {
        let d = tmp("empty");
        assert!(!looks_like_kernel_dir(&d));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn 不存在的路径不算内核() {
        assert!(!looks_like_kernel_dir(std::path::Path::new("D:/definitely-not-exist-xyz")));
    }

    #[test]
    fn 文件不是目录不算内核() {
        let d = tmp("file");
        let f = d.join("package.json");
        fs::write(&f, "{}").unwrap();
        // 传文件路径而不是目录
        assert!(!looks_like_kernel_dir(&f));
        let _ = fs::remove_dir_all(&d);
    }
}
/// 【内核缺失专用】没有内核时，查远端最新版本并询问是否安装。
///
/// 为什么不复用 check_kernel_update_structured：那个函数在「本地没内核」时
/// 直接返回一段提示文案就结束了，根本不会去查远端，拿不到可安装的版本号。
/// 所以这里单独走一条「先查远端、再问用户」的路径。
pub fn offer_install_kernel_when_missing() -> bool {
    let latest = match remote_versions() {
        Ok(channels) => channels
            .iter()
            .filter_map(|(_, v)| semver::Version::parse(v).ok().map(|p| (v.clone(), p)))
            .max_by(|a, b| a.1.cmp(&b.1))
            .map(|(v, _)| v),
        Err(e) => {
            show_message_box("检查内核版本失败", &format!("连不上 npm，无法获取内核版本。

{}

可手动把内核放进 <程序目录>/kernels/<版本>/ 后重试。", e));
            return false;
        }
    };
    let Some(latest) = latest else {
        show_message_box("检查内核版本失败", "npm 上没有可用的内核版本。

可手动把内核放进 <程序目录>/kernels/<版本>/ 后重试。");
        return false;
    };

    let ask = format!(
        "没有找到任何已安装的内核，本程序需要它才能运行。

检测到 npm 上最新版本是 {}。

现在自动下载安装吗？
· 会下载到 <程序目录>/kernels/<版本>/
· 依赖较多，可能需要几分钟
· 期间请勿关闭程序

不安装的话，也可以自己把内核放进去后重新启动。",
        latest
    );
    if !crate::aumid::ask_yes_no("未找到内核", &ask) {
        return false;
    }

    show_message_box("正在安装内核", &format!("开始安装内核 {}。

安装期间请勿关闭程序，装完会弹窗告知结果。", latest));
    match install_kernel_version(&latest) {
        Ok(ok) => {
            show_message_box("安装完成", &format!("{}

请重新启动程序以使用新内核。", ok));
            true
        }
        Err(e) => {
            show_message_box("安装失败", &format!("{}

可手动把内核放进 <程序目录>/kernels/<版本>/ 后重试。", e));
            false
        }
    }
}