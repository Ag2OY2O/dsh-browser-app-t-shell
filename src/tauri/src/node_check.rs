//! Node.js 运行环境检测（P4 从 debugger.rs 拆出）。
//!
//! 【职责】判断本机 Node 能否跑当前内核，不能则给出「用户照着能做」的提示。
//!
//! 【为什么不属于 debugger】这组逻辑与调试后台窗口毫无关系——
//! 首次运行引导（first_run）和启动预检都要用它，
//! 原先挂在 debugger 里纯粹是历史原因，导致 first_run 反向依赖 debugger 模块。
//!
//! 【零内核耦合】只读内核 package.json 的 `engines.node` 字段（这是内核自己公开的声明），
//! 不读任何其他内核配置。


use crate::debugger::{log_line, project_root};
/// 【B02】把 node 调用失败统一转成"用户能照着做"的提示。
///
/// 为什么要统一：原先 5 处各写各的，其中 4 处只有原始 OS 错误（如 "os error 2"），
/// 用户看不出该干什么。正确做法是告诉用户「重跑安装程序，它会引导装 Node」。
///
/// 责任边界：
///   首次运行引导（--first-run）负责询问并安装 Node（装到系统，通用组件）
///   程序启动时若仍缺 Node，只明确报错并指引用户重跑安装程序
pub fn node_error_hint(e: &std::io::Error) -> String {
    let kind = e.kind();
    if kind == std::io::ErrorKind::NotFound {
        "找不到 Node.js。\n\n         本项目需要 Node.js 运行内核与 sidecar，但当前系统 PATH 里没有 node。\n\n         解决办法（任选）：\n         1) 重新运行安装程序 —— 首次运行引导会询问并帮你安装 Node\n         2) 手动安装：https://nodejs.org/ （选 LTS，安装时勾选加入 PATH）\n         3) 若已装但不在 PATH：检查环境变量 PATH 是否包含 node.exe 所在目录\n\n         装好后重启本程序。"
            .to_string()
    } else {
        format!("无法启动 node：{}\n\n若反复失败，可重新运行安装程序做环境检查。", e)
    }
}

/// 【B02】读内核声明的 Node 版本要求，与当前 Node 版本比对。
///
/// 为什么运行时查而不是写死：内核 package.json 的 engines 字段随内核版本变，
/// 写死会让程序在内核升级后误判，必须运行时查。
///
/// 返回 Ok(()) = 满足或内核没声明；Err(提示) = 不满足，提示里写明要求/当前/怎么办。
/// 本函数不启动内核，只读文件，所以不会因 Node 缺失而卡死。
pub fn check_node_version_for_kernel() -> Result<(), String> {
    let Some(kdir) = locate_kernel_dir_for_check() else {
        // 没有内核时这条报错归 sidecar 的「未发现内核」负责，这里不重复
        return Ok(());
    };

    let pkg = kdir.join("node_modules/@deepseek-ai/dsh/package.json");
    let Ok(text) = std::fs::read_to_string(&pkg) else { return Ok(()) };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return Ok(()) };
    let Some(req) = v["engines"]["node"].as_str() else { return Ok(()) };

    let Ok(out) = std::process::Command::new("node").arg("--version").output() else {
        return Ok(()); // node 都拿不到 -> 交给调用方的 node_error_hint
    };
    let cur = String::from_utf8_lossy(&out.stdout).trim().trim_start_matches('v').to_string();

    // 粗粒度比对：只比主版本（engines 形如 ">=24.9.0"，范围式声明不适合精确 semver）
    //
    // 【审核修复】原实现取「第一个数字段」。遇到多范围声明会选错：
    //   "16 || 18" -> 取到 16，于是 Node 18 的用户被误报「版本过低」。
    // 多范围时改取各分支里的**最小**主版本：满足任一分支即合格，
    // 取最小才不会把合格的用户拦在门外。
    let need_major: Option<u64> = if req.contains("||") {
        req.split("||")
            .filter_map(|branch| {
                branch
                    .split(|c: char| !c.is_ascii_digit())
                    .find(|s| !s.is_empty())
                    .and_then(|s| s.parse::<u64>().ok())
            })
            .min()
    } else {
        req.split(|c: char| !c.is_ascii_digit())
            .find(|s| !s.is_empty())
            .and_then(|s| s.parse().ok())
    };
    let cur_major: Option<u64> = cur.split('.').next().and_then(|s| s.parse().ok());

    if let (Some(need), Some(have)) = (need_major, cur_major) {
        if have < need {
            return Err(format!(
                // 【审核修复】原来用续行符把源码缩进带进了文案，弹窗里会出现别扭缩进。
                concat!(
                    "当前内核要求 Node {}，但系统里是 v{}。\n\n",
                    "解决办法（任选）：\n",
                    "1) 重新运行安装程序 —— 首次运行引导会询问并帮你安装对应版本\n",
                    "2) 手动升级：https://nodejs.org/ （装 LTS 或更高）\n",
                    "3) 若装多版本：确认 PATH 指向的是新版 node\n\n",
                    "升级后重启本程序。"
                ),
                req, cur
            ));
        }
    }
    Ok(())
}

/// 按 kernel-locator 的优先级找一个内核目录（不启动内核，只返回路径）。
/// Node 环境检测的结构化结果（供安装流程决策）。
pub enum NodeStatus {
    /// 版本满足要求（或没有内核可查，视为通过）
    Ok,
    /// 完全找不到 node
    Missing,
    /// 版本过低：当前主版本、要求主版本
    TooOld { have: u64, need: u64 },
}

/// 从注册表读取最新的机器 + 用户 PATH，拼进当前进程。
///
/// 【为什么需要】刚用 MSI 装完 Node 时，安装程序只把 PATH 写进注册表，
/// 当前进程（以及它 spawn 的子进程）的那份 PATH 环境块**不会**跟着变。
/// 不刷新的话，装完立刻检测必然是「找不到 node」，成功路径会被误判成失败。
pub fn refresh_path_from_registry() {
    use std::os::windows::process::CommandExt;

    // 用 PowerShell 一次读两处（HKLM 系统级 + HKCU 用户级），避免引 registry crate
    let script = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;         $m=[Environment]::GetEnvironmentVariable('Path','Machine');         $u=[Environment]::GetEnvironmentVariable('Path','User');         \"$m;$u\"";
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
    cmd.creation_flags(0x0800_0000);
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let from_registry = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !from_registry.is_empty() {
                // 【审核修复 2026-12-11】原来是把 PATH **整体替换**成注册表值，有两个问题：
                //   1. 丢掉进程内已有的 PATH 条目（父进程/安装器注入的目录会失效）
                //   2. $m 或 $u 为空时，"$m;$u" 会产生开头/中间的空项，
                //      Windows 上空项意味着「当前工作目录」——等于把 cwd 塞进了 PATH，有注入风险
                // 现在改为：过滤空项后再与现有 PATH 合并（注册表值在前，保证新装的 Node 优先）。
                let registry_dirs: Vec<&str> = from_registry
                    .split(';')
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .collect();
                let existing = std::env::var("PATH").unwrap_or_default();
                let existing_dirs: Vec<&str> = existing
                    .split(';')
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .collect();

                // 去重：注册表里已有的就不再从旧 PATH 里重复添加
                let mut merged: Vec<String> = registry_dirs.iter().map(|s| s.to_string()).collect();
                for d in existing_dirs {
                    if !merged.iter().any(|m| m.eq_ignore_ascii_case(d)) {
                        merged.push(d.to_string());
                    }
                }
                let joined = merged.join(";");
                std::env::set_var("PATH", &joined);
                log_line(&format!(
                    "[node-check] 已从注册表刷新 PATH（注册表 {} 项 + 原有 {} 项，合并后 {} 字符）",
                    registry_dirs.len(),
                    merged.len() - registry_dirs.len(),
                    joined.len()
                ));
            }
        }
    }
}

/// 探测常见的 Node 安装位置（PATH 没刷新时的兜底）。
fn probe_node_install_location() -> Option<(u64, u64, u64)> {
    let candidates = [
        std::env::var("ProgramFiles").ok().map(|p| std::path::Path::new(&p).join("nodejs/node.exe")),
        std::env::var("ProgramW6432").ok().map(|p| std::path::Path::new(&p).join("nodejs/node.exe")),
        std::env::var("ProgramFiles(x86)").ok().map(|p| std::path::Path::new(&p).join("nodejs/node.exe")),
        std::env::var("LOCALAPPDATA").ok().map(|p| std::path::Path::new(&p).join("Programs/nodejs/node.exe")),
    ];
    for exe in candidates.into_iter().flatten() {
        if !exe.is_file() {
            continue;
        }
        let Ok(out) = std::process::Command::new(&exe).arg("--version").output() else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        let v = String::from_utf8_lossy(&out.stdout).trim().trim_start_matches('v').to_string();
        let mut it = v.split('.');
        let (Some(a), Some(b), Some(c)) = (it.next(), it.next(), it.next()) else { continue };
        if let (Ok(a), Ok(b), Ok(c)) = (a.parse(), b.parse(), c.parse()) {
            log_line(&format!("[node-check] 在 {} 找到 Node v{}", exe.display(), v));
            return Some((a, b, c));
        }
    }
    None
}

/// 检测 Node 是否满足内核要求。每次调用都重新读文件系统与 node 输出，
/// **不缓存**——用户可能刚装好/刚卸载，缓存会导致判断错误。
pub fn node_status_for_kernel() -> NodeStatus {
    let Some(kdir) = locate_kernel_dir_for_check() else {
        return NodeStatus::Ok; // 没内核时由「未发现内核」负责提示
    };
    let pkg = kdir.join("node_modules/@deepseek-ai/dsh/package.json");
    let need_major: Option<u64> = std::fs::read_to_string(&pkg)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["engines"]["node"].as_str().map(|s| s.to_string()))
        .and_then(|req| {
            req.split(|c: char| !c.is_ascii_digit())
                .find(|s| !s.is_empty())
                .and_then(|s| s.parse().ok())
        });

    // 先按当前 PATH 找；找不到再刷新注册表 PATH 重试；还不行就探测常见安装位置。
    // 三步是必要的：刚用 MSI 装完时当前进程的 PATH 是旧的，只有注册表里有新值。
    let have = match node_major_from_path() {
        Some(v) => Some(v),
        None => {
            refresh_path_from_registry();
            match node_major_from_path() {
                Some(v) => Some(v),
                None => probe_node_install_location().map(|(a, _, _)| a),
            }
        }
    };

    let Some(have) = have else {
        return NodeStatus::Missing;
    };

    match need_major {
        Some(need) if have < need => NodeStatus::TooOld { have, need },
        _ => NodeStatus::Ok,
    }
}

/// 从当前 PATH 找 node 并取主版本号。
fn node_major_from_path() -> Option<u64> {
    let out = std::process::Command::new("node").arg("--version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let cur = String::from_utf8_lossy(&out.stdout).trim().trim_start_matches('v').to_string();
    cur.split('.').next().and_then(|s| s.parse::<u64>().ok())
}

/// 内核要求的最低 Node 主版本号（给安装流程决定装哪个版本用）。
pub fn required_node_major() -> Option<u64> {
    let kdir = locate_kernel_dir_for_check()?;
    let pkg = kdir.join("node_modules/@deepseek-ai/dsh/package.json");
    let text = std::fs::read_to_string(&pkg).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let req = v["engines"]["node"].as_str()?;
    req.split(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())
        .and_then(|s| s.parse().ok())
}

fn locate_kernel_dir_for_check() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("DSH_LOCAL_SHELL_KERNEL") {
        let p = p.trim();
        if !p.is_empty() {
            let path = std::path::PathBuf::from(p);
            if path.is_dir() { return Some(path); }
        }
    }
    let kernels = project_root().join("kernels");
    if let Ok(rd) = std::fs::read_dir(&kernels) {
        let mut vs: Vec<std::path::PathBuf> = rd.flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .filter(|p| p.join("node_modules/@deepseek-ai/dsh/package.json").is_file())
            .collect();
        // 【审核修复 2026-12-10】原来用 vs.sort() 是**字典序**，有 bug：
        // "0.9.0" > "0.10.0"（逐字符比 '9' > '1'），于是会选中 0.9.0 当"最新"，
        // 进而去读错版本的 engines.node 要求（本该 >=24 的可能被判成 >=20）。
        // 改成 semver 感知排序；解析不了的回落到字典序，至少不会 panic。
        vs.sort_by(|a, b| {
            let an = a.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let bn = b.file_name().and_then(|n| n.to_str()).unwrap_or("");
            match (semver::Version::parse(an), semver::Version::parse(bn)) {
                (Ok(av), Ok(bv)) => av.cmp(&bv),
                _ => an.cmp(bn),
            }
        });
        if let Some(last) = vs.pop() { return Some(last); }
    }
    let p = project_root().join("runtime/shell-state.json");
    let text = std::fs::read_to_string(p).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let pb = std::path::PathBuf::from(v["kernelDir"].as_str()?);
    pb.is_dir().then_some(pb)
}