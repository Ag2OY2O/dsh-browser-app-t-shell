//! 后台运维操作（P4 从 debugger.rs 拆出）。
//!
//! 【职责】三组不涉及窗口的运维动作：
//!   · 管理 dsh 命令（install / remove / status，调 vendor/command-manager.js）
//!   · 清理 runtime/ 过期垃圾（截图、临时脚本、备份存档）
//!   · 清理空会话（手动挡，不自动跑）
//!
//! 【为什么拆出来】这些全是通过 `node ` 跑外部脚本，
//! 与 Win32 窗口/控件操作毫无关系，留在 debugger 里只是历史包袱。
//! 它们共用的只有 `log_line` 和 `project_root` 两个工具函数。
//!
//! 【安全边界】清理操作一律先 dry-run 列出清单，
//! 锁文件 / 日志 / 运行状态按白名单永不删（见 run_clean_runtime 内的白名单）。


use crate::debugger::{log_line, project_root};
// ============ 【A6-8】管理 dsh 命令 ============

/// 调官方 command-manager.js 的 inspect，拿当前命令状态。
///
/// vendor 布局（方案 A）：
///   src/shell/vendor/command-manager.js
///   src/shell/vendor/runtime/cli/{bin/dsh.cmd, command-path.ps1}
/// 通过 DSH_MANAGED_ROOT 告诉脚本去哪里找 runtime/cli。
pub fn inspect_dsh_command() -> Result<crate::dshcmd::CmdState, String> {
    use std::process::Command;

    let root = project_root();
    let vendor = root.join("src/shell/vendor");
    let entry = vendor.join("command-manager.js");
    if !entry.exists() {
        return Err(format!("找不到脚本：{}\n\n请确认 src/shell/vendor/ 完整。", entry.display()));
    }

    let mut cmd = Command::new("node");
    cmd.arg(&entry).arg("inspect");
    cmd.env("DSH_MANAGED_ROOT", &vendor);
    cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let out = cmd.output().map_err(|e| crate::node_check::node_error_hint(&e))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    // 脚本输出是单行 JSON；但 node 可能先打警告到 stderr，stdout 里应只有 JSON
    let line = stdout
        .lines()
        .find(|l| l.trim_start().starts_with('{'))
        .ok_or_else(|| {
            format!(
                "脚本没有返回 JSON。\n退出码：{:?}\nstderr：\n{}",
                out.status.code(),
                stderr.chars().take(600).collect::<String>()
            )
        })?;

    let v: serde_json::Value =
        serde_json::from_str(line).map_err(|e| format!("JSON 解析失败：{}\n原文：{}", e, line))?;

    if v["ok"].as_bool() != Some(true) {
        return Err(format!(
            "脚本报告失败：{}",
            v["message"].as_str().unwrap_or("（无详细信息）")
        ));
    }

    let s = &v["state"];
    Ok(crate::dshcmd::CmdState {
        directory: s["directory"].as_str().unwrap_or("").to_string(),
        owned_directory: s["ownedDirectory"].as_str().unwrap_or("").to_string(),
        active_command: s["activeCommand"].as_str().unwrap_or("").to_string(),
        managed: s["managed"].as_bool().unwrap_or(false),
        available: s["available"].as_bool().unwrap_or(false),
        fingerprint: s["fingerprint"].as_str().unwrap_or("").to_string(),
    })
}


/// 死链检测结果。None = 没有死链（或根本没装过）。
#[derive(Debug, Clone)]
pub struct DeadLink {
    /// 注册表里记录的、当初安装时的目录（可能已经不存在）
    pub recorded_dir: String,
}

/// 【D1】检测「dsh 命令」是否变成死链。
///
/// 背景：点「管理 dsh 命令 → 安装」会把 <程序目录>/src/shell/vendor/runtime/cli/bin
/// 插到用户级 PATH 最前面，并在注册表记下所有权。整个文件夹拷到别的机器后，
/// 这个路径就指空了 —— PATH 里留着一条指向不存在目录的记录。
///
/// **判据（用户明确强调不要误报）**：
///   · 注册表 HKCU\Software\DeepSeekHarness\Command 的 Directory 值
///     **存在** → 才算「装过」，才做后续检查；
///   · 没这个值 → 什么都没装过 → 直接返回 None，静默跳过，绝不提示。
///   · 有这个值但目录不存在 → 死链。
///
/// 为什么不用 CmdState.managed 判断：managed 要求 symlink 与指纹都对得上，
/// 目录搬走时 symlink 自然失效，managed 会变 false，看起来像「没装过」——
/// 那正是最需要提醒的场景，用它判断会漏报。
pub fn check_dsh_command_deadlink() -> Option<DeadLink> {
    // 先拿到「当初装到哪」——这个值只有注册表里那份记录最可靠。
    let st = inspect_dsh_command().ok()?;
    if st.owned_directory.trim().is_empty() {
        // 没有所有权记录 = 从没装过。静默跳过（不检测、不提示）。
        return None;
    }
    // 有记录，看看它现在还在不在
    let dir = std::path::Path::new(&st.owned_directory);
    if dir.is_dir() {
        return None;
    }
    Some(DeadLink { recorded_dir: st.owned_directory.clone() })
}

/// 执行 command-manager 的 install / remove。
///
/// 与 inspect 共用同一套启动参数（node + DSH_MANAGED_ROOT），
/// 但这两个操作会**修改用户的 PATH**，所以调用前必须已经过二级确认。
pub fn run_manager_op(op: &str) -> Result<String, String> {
    use std::process::Command;

    if op != "install" && op != "remove" {
        return Err(format!("不支持的操作：{}", op));
    }

    let root = project_root();
    let vendor = root.join("src/shell/vendor");
    let entry = vendor.join("command-manager.js");
    if !entry.exists() {
        return Err(format!("找不到脚本：{}", entry.display()));
    }

    let mut cmd = Command::new("node");
    cmd.arg(&entry).arg(op);
    cmd.env("DSH_MANAGED_ROOT", &vendor);
    cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let out = cmd.output().map_err(|e| crate::node_check::node_error_hint(&e))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    let line = stdout
        .lines()
        .find(|l| l.trim_start().starts_with('{'))
        .ok_or_else(|| {
            format!(
                "脚本没有返回 JSON。\n退出码：{:?}\nstderr：\n{}",
                out.status.code(),
                stderr.chars().take(800).collect::<String>()
            )
        })?;

    let v: serde_json::Value =
        serde_json::from_str(line).map_err(|e| format!("JSON 解析失败：{}", e))?;

    if v["ok"].as_bool() != Some(true) {
        return Err(format!(
            "{}：{}",
            v["code"].as_str().unwrap_or("EIO"),
            v["message"].as_str().unwrap_or("（无详细信息）")
        ));
    }

    // 成功后回读一次状态，把最终结果说清楚
    let s = &v["state"];
    let managed = s["managed"].as_bool().unwrap_or(false);
    let available = s["available"].as_bool().unwrap_or(false);
    let active = s["activeCommand"].as_str().unwrap_or("");
    Ok(format!(
        "状态：{} / {}\n当前 dsh 指向：{}",
        if managed { "已登记" } else { "未登记" },
        if available { "可用" } else { "不可用" },
        if active.is_empty() { "（无）" } else { active }
    ))
}


/// 【A13】运行 tools/clean-runtime.js，返回 (项数, 可读报告)。
/// apply=false 只干跑列清单；apply=true 真删。
/// 逻辑全在脚本里（白名单 > 规则 + 只删明确匹配的四类），程序只负责调用与呈现。
pub fn run_clean_runtime(apply: bool) -> Result<(usize, String), String> {
    use std::process::Command;

    let root = project_root();
    let entry = root.join("tools/clean-runtime.js");
    if !entry.exists() {
        return Err(format!("找不到脚本：{}", entry.display()));
    }

    let mut cmd = Command::new("node");
    cmd.arg(&entry).arg("--json");
    if apply {
        cmd.arg("--apply");
    }
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let out = cmd.output().map_err(|e| crate::node_check::node_error_hint(&e))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    let line = stdout.lines().find(|l| l.trim_start().starts_with('{')).ok_or_else(|| {
        format!(
            "脚本没有返回 JSON。\n退出码：{:?}\nstderr：\n{}",
            out.status.code(),
            stderr.chars().take(500).collect::<String>()
        )
    })?;

    let v: serde_json::Value =
        serde_json::from_str(line).map_err(|e| format!("JSON 解析失败：{}", e))?;
    if v["ok"].as_bool() != Some(true) {
        return Err(v["error"].as_str().unwrap_or("未知错误").to_string());
    }

    let count = v["count"].as_u64().unwrap_or(0) as usize;
    let deleted = v["deleted"].as_u64().unwrap_or(0) as usize;
    let failed = v["failed"].as_u64().unwrap_or(0);
    let bytes = v["bytes"].as_u64().unwrap_or(0) as f64;
    let human = if bytes < 1024.0 {
        format!("{} B", bytes)
    } else if bytes < 1048576.0 {
        format!("{:.1} KB", bytes / 1024.0)
    } else {
        format!("{:.1} MB", bytes / 1048576.0)
    };

    // 按类别分组呈现（清单可能几十条，平铺看不清）
    let mut report = String::new();
    if let Some(items) = v["items"].as_array() {
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        for it in items {
            let label = it["label"].as_str().unwrap_or("其他").to_string();
            let name = it["name"].as_str().unwrap_or("?").to_string();
            let age = it["ageDays"].as_u64().unwrap_or(0);
            let row = format!("{}d  {}", age, name);
            match groups.iter_mut().find(|(l, _)| *l == label) {
                Some((_, list)) => list.push(row),
                None => groups.push((label, vec![row])),
            }
        }
        for (label, names) in groups {
            report.push_str(&format!("[{}] {} 项\n", label, names.len()));
            for n in names {
                report.push_str(&format!("    {}\n", n));
            }
        }
    }

    let head = if apply {
        format!("已清理 {} 项 / {}（失败 {}）\n\n", deleted, human, failed)
    } else {
        format!("待清理 {} 项 / {}\n\n", count, human)
    };
    Ok((if apply { deleted } else { count }, format!("{}{}", head, report)))
}

/// 【A13-C】程序启动时静默清理一次 runtime/ 过期垃圾。
/// 规则全在 tools/clean-runtime.js（白名单 > 规则）。
/// 失败只留痕、绝不影响启动——清理是附赠，不是启动前置条件。
pub fn auto_clean_once() {
    match run_clean_runtime(true) {
        Ok((0, _)) => log_line("[clean-runtime] 启动清理：无过期文件"),
        Ok((n, report)) => {
            log_line(&format!("[clean-runtime] 启动清理：已删 {} 项\n{}", n, report))
        }
        Err(e) => log_line(&format!("[clean-runtime] 启动清理跳过（不影响运行）：{}", e)),
    }
}

/// 【A12】调用 tools/prune-empty-sessions.js。
/// dry=true 只干跑列清单；dry=false 时 ids 必须非空（程序在用户确认后传入）。
/// 逻辑全在脚本里（双判据 + 五条安全约束），程序只负责调用与呈现。
pub fn run_prune_sessions(dry: bool, ids: &[String]) -> Result<serde_json::Value, String> {
    use std::process::Command;

    let entry = project_root().join("tools/prune-empty-sessions.js");
    if !entry.exists() {
        return Err(format!("找不到脚本：{}", entry.display()));
    }

    // 【审核修复】文档写着「dry=false 时 ids 必须非空」，但这里没强制。
    // 空 ids 会拼成 --ids ""，脚本只报笼统的「缺少 --ids」，用户看不出原因。
    if !dry && ids.is_empty() {
        return Err("执行删除时必须提供至少一个会话 id".to_string());
    }

    let mut cmd = Command::new("node");
    cmd.arg(&entry);
    if !dry {
        cmd.arg("--apply").arg("--ids").arg(ids.join(","));
    }
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let out = cmd.output().map_err(|e| crate::node_check::node_error_hint(&e))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    let line = stdout.lines().find(|l| l.trim_start().starts_with('{')).ok_or_else(|| {
        format!(
            "脚本没有返回 JSON。\n退出码：{:?}\nstderr：\n{}",
            out.status.code(),
            stderr.chars().take(500).collect::<String>()
        )
    })?;

    let v: serde_json::Value =
        serde_json::from_str(line).map_err(|e| format!("JSON 解析失败：{}", e))?;
    if v["ok"].as_bool() != Some(true) {
        return Err(v["error"].as_str().unwrap_or("未知错误").to_string());
    }
    Ok(v)
}

/// 【C3】调用 tools/migrate-sessions.js，把 DSH 数据目录迁移/合并进本项目 data/。
///
/// dry=true 只干跑（列计划，不动任何东西）；dry=false 真执行。
/// source 为 None 时脚本默认官方 ~/.dsh。
pub fn run_migrate(dry: bool, source: Option<&str>) -> Result<serde_json::Value, String> {
    use std::process::Command;

    let entry = project_root().join("tools/migrate-sessions.js");
    if !entry.exists() {
        return Err(format!("找不到脚本：{}", entry.display()));
    }

    let mut cmd = Command::new("node");
    cmd.arg(&entry);
    if !dry {
        cmd.arg("--apply");
    }
    if let Some(s) = source {
        if !s.trim().is_empty() {
            cmd.arg("--source").arg(s);
        }
    }
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let out = cmd.output().map_err(|e| crate::node_check::node_error_hint(&e))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    // 【修 critical】migrate-sessions.js 输出的是 pretty 多行 JSON（JSON.stringify(..., null, 2)），
    // 以前取「第一行以 { 开头」只会拿到单独一个 "{" 行 -> serde_json 永远 EOF 解析失败，
    // 整个 C3 迁移功能在程序里根本跑不通。改为从第一个 '{' 截到末尾（与 run_repair_sessions 一致）。
    let start = stdout.find('{').ok_or_else(|| {
        format!(
            "脚本没有返回 JSON。\n退出码：{:?}\nstderr：\n{}",
            out.status.code(),
            stderr.chars().take(500).collect::<String>()
        )
    })?;

    let v: serde_json::Value = serde_json::from_str(&stdout[start..]).map_err(|e| {
        format!(
            "JSON 解析失败：{}\n原文：{}",
            e,
            &stdout[start..].chars().take(300).collect::<String>()
        )
    })?;
    if v["ok"].as_bool() != Some(true) {
        return Err(v["error"].as_str().unwrap_or("未知错误").to_string());
    }
    Ok(v)
}

/// 【C4】调用 tools/repair-sessions.js，扫描/修复会话日志（seq 撞车、撕裂尾、retry 语义）。
///
/// dry=true 只扫描（列出问题）；dry=false 执行修复（脚本会先备份再写）。
pub fn run_repair_sessions(dry: bool) -> Result<serde_json::Value, String> {
    use std::process::Command;

    let entry = project_root().join("tools/repair-sessions.js");
    if !entry.exists() {
        return Err(format!("找不到脚本：{}", entry.display()));
    }

    let mut cmd = Command::new("node");
    cmd.arg(&entry);
    if !dry {
        cmd.arg("--apply");
    }
    cmd.arg("--json");
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let out = cmd.output().map_err(|e| crate::node_check::node_error_hint(&e))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    // --json 模式输出整段 JSON：取第一个 '{' 到末尾
    let start = stdout.find('{').ok_or_else(|| {
        format!(
            "脚本没有返回 JSON。\n退出码：{:?}\nstderr：\n{}",
            out.status.code(),
            stderr.chars().take(500).collect::<String>()
        )
    })?;
    let v: serde_json::Value = serde_json::from_str(&stdout[start..]).map_err(|e| {
        format!(
            "JSON 解析失败：{}\n原文：{}",
            e,
            &stdout[start..].chars().take(300).collect::<String>()
        )
    })?;
    if v["ok"].as_bool() != Some(true) {
        return Err(v["error"].as_str().unwrap_or("未知错误").to_string());
    }
    Ok(v)
}
