//! 首次运行引导（B11）。
//!
//! 由 NSIS 安装完成后调起：`dsh-local-shell.exe --first-run`。
//!
//! 职责（用户 2026-11-29 定）：
//!   1. 检查内核是否存在 → 没有就从 npm 拉最新版
//!   2. 读内核 engines.node → 决定要装哪个 Node
//!   3. 检查 Node 版本 → 不满足就提示（不自动装，避免静默改系统）
//!   4. 全部就绪 → 返回 0，让主流程继续
//!
//! 设计约束：
//!   - 幂等：已装则跳过，不重复下载
//!   - 可关闭：安装时弹窗允许用户跳过内核下载
//!   - 不静默：每一步失败都要给出可行动提示

use std::path::PathBuf;

/// 检查并准备运行环境。返回进程退出码。
pub fn run() -> i32 {
    let log = |m: &str| crate::debugger::log_line(&format!("[first-run] {}", m));

    log("首次运行引导开始");

    // 1) 检查内核
    let kernels_root = crate::debugger::project_root().join("kernels");
    let has_kernel = find_installed_kernel(&kernels_root).is_some();

    if has_kernel {
        log("已发现内核，跳过下载（幂等）");
    } else {
        log("未发现内核，准备从 npm 拉取最新稳定版");
        match crate::check_kernel_update() {
            (msg, latest) => {
                log(&format!("检查更新结果：{} / latest={}", msg, latest));
                if latest.is_empty() || latest == "unknown" {
                    crate::show_message_box(
                        "无法确定内核版本",
                        "无法从 npm 获取内核版本信息。\n\n\
                         请检查网络后重新运行安装程序，\n\
                         或手动安装 Node.js 后运行：\n\
                         npm install @deepseek-ai/dsh",
                    );
                    return 1;
                }
                match crate::install_kernel_version(&latest) {
                    Ok(path) => log(&format!("内核安装成功：{}", path)),
                    Err(e) => {
                        crate::show_message_box("内核安装失败", &e);
                        return 1;
                    }
                }
            }
        }
    }

    // 2) 检查 Node 版本（内核装好后才有 engines 可读）
    //    【不缓存】每次安装都重新检测：用户可能刚卸载/刚升级/换了机器。
    match crate::debugger::node_status_for_kernel() {
        crate::debugger::NodeStatus::Ok => log("Node 版本检查通过"),
        status => {
            let detail = match &status {
                crate::debugger::NodeStatus::Missing => {
                    "系统里没有找到 Node.js。".to_string()
                }
                crate::debugger::NodeStatus::TooOld { have, need } => {
                    format!("当前 Node 是 v{}.x，内核要求 v{}.x 或更高。", have, need)
                }
                _ => String::new(),
            };
            let ask = format!(
                "{}\n\n是否现在帮你下载并安装 Node.js？\n\n\
                 安装的是官方 Windows 安装包，会装到系统（其他程序也能用）。\n\
                 安装过程可能弹出 Windows 权限确认框，需要允许。",
                detail
            );
            if !crate::aumid::ask_yes_no("需要安装 Node.js", &ask) {
                // 用户拒绝：5 秒自动关闭，然后退出进程
                crate::aumid::message_box_timeout(
                    "已取消安装",
                    "既然不信任本安装程序代为安装，请自行到 https://nodejs.org/  \
                     下载安装对应版本的 Node.js，装好后重新运行本安装程序。\n\n\
                     本窗口将在 5 秒后自动关闭。",
                    5,
                );
                log("用户拒绝安装 Node，退出");
                return 1;
            }
            log("用户同意安装 Node，开始下载");
            match install_node_for_kernel() {
                Ok(v) => log(&format!("Node 安装完成：v{}", v)),
                Err(e) => {
                    crate::aumid::message_box_timeout(
                        "Node 安装失败",
                        &format!(
                            "{}\n\n可手动到 https://nodejs.org/ 安装后重新运行。\n\n\
                             本窗口将在 5 秒后自动关闭。",
                            e
                        ),
                        5,
                    );
                    log(&format!("Node 安装失败：{}", e));
                    return 1;
                }
            }
            // 装完再检一次，确认真的可用（不信任安装器的返回值）
            match crate::debugger::node_status_for_kernel() {
                crate::debugger::NodeStatus::Ok => log("复检通过：Node 可用"),
                _ => {
                    crate::aumid::message_box_timeout(
                        "Node 装好了但检测不到",
                        "安装程序已结束，但系统仍找不到满足要求的 Node。\n\n\
                         常见原因：\n\
                         · 安装时没勾选「加入 PATH」\n\
                         · 需要重启本程序让 PATH 生效\n\n\
                         本窗口将在 5 秒后自动关闭。",
                        5,
                    );
                    return 1;
                }
            }
        }
    }

    // 3) 写契约（B03）：记录当前装了什么，供 update.exe 判断版本
    let mut m = crate::manifest::Manifest::load();
    if let Some(kdir) = find_installed_kernel(&kernels_root) {
        if let Err(e) = m.update_kernel_from(&kdir) {
            log(&format!("更新契约里的内核信息失败：{}", e));
        }
    }
    // 程序版本从 Cargo 包版本取（编译期常量，不会错）
    m.program_version = env!("CARGO_PKG_VERSION").to_string();
    if m.release_tag == "unknown" {
        m.release_tag = format!("v{}", env!("CARGO_PKG_VERSION"));
    }
    match m.save() {
        Ok(p) => log(&format!("契约已写入：{}", p.display())),
        Err(e) => {
            // 写不了契约不阻塞启动，但必须留痕（不静默）
            log(&format!("写契约失败：{}", e));
        }
    }

    // 4) 完成
    crate::show_message_box(
        "安装完成",
        "DSH 运行环境已就绪，即将启动。\n\n之后可直接双击桌面快捷方式使用。",
    );
    log("首次运行引导完成");
    0
}

/// 在 kernels 目录下找一个合法内核（有 package.json 且是个目录）。
/// 只看存在性，不判版本——版本由壳启动时的 check_node_version_for_kernel 负责。
fn find_installed_kernel(kernels_root: &std::path::Path) -> Option<PathBuf> {
    let rd = std::fs::read_dir(kernels_root).ok()?;
    let mut found: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter(|p| !p.file_name().and_then(|s| s.to_str()).unwrap_or("").starts_with('.'))
        .filter(|p| p.join("node_modules/@deepseek-ai/dsh/package.json").is_file())
        .collect();
    found.sort();
    found.pop()
}

/// 下载并安装满足要求的 Node.js（官方 Windows MSI，静默装到系统）。
///
/// 返回装好后的主版本号字符串，供日志用。
///
/// 为什么选 LTS：内核要的是「够新的 Node」，官方 LTS 最稳。
/// 若 LTS 低于要求（极罕见），退回用满足要求的最新版。
fn install_node_for_kernel() -> Result<String, String> {
    let need = crate::debugger::required_node_major().ok_or("读不到内核要求的 Node 版本")?;

    // 1) 拉官方发布索引，挑版本
    let ps_index = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;\
         (Invoke-WebRequest -UseBasicParsing -Uri 'https://nodejs.org/dist/index.json' -TimeoutSec 60).Content"
    );
    let out = run_ps(&ps_index).map_err(|e| format!("拉取 Node 版本列表失败：{}", e))?;
    let list: serde_json::Value = serde_json::from_str(&out)
        .map_err(|e| format!("解析 Node 版本列表失败：{}", e))?;
    let arr = list.as_array().ok_or("Node 版本列表格式异常")?;

    // 2) 优先 LTS 且满足要求；否则任意满足要求的最新版
    let mut pick: Option<(String, u64, bool)> = None; // (version, major, is_lts)
    for item in arr {
        let Some(ver) = item["version"].as_str() else { continue };
        let Some(files) = item["files"].as_array() else { continue };
        // 必须有 win-x64-msi
        if !files.iter().any(|f| f.as_str() == Some("win-x64-msi")) { continue; }
        let major: u64 = ver.trim_start_matches('v')
            .split('.')
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        if major < need { continue; }
        let is_lts = item["lts"].as_str().is_some();
        // LTS 优先；同类型取最高版本（列表是按版本倒序的，先遇到的更新）
        let replace = match &pick {
            None => true,
            Some((_, _, cur_lts)) => is_lts && !cur_lts,
        };
        if replace {
            pick = Some((ver.to_string(), major, is_lts));
        }
    }
    let (version, major, is_lts) = pick.ok_or_else(|| {
        format!("找不到满足 v{}.x 要求的 Node 版本", need)
    })?;
    crate::debugger::log_line(&format!(
        "[first-run] 选定 Node {}（主版本 {}，LTS={}）",
        version, major, is_lts
    ));

    // 3) 下载 MSI 到临时目录
    let msi_name = format!("node-{}-x64.msi", version);
    let url = format!("https://nodejs.org/dist/{}/{}", version, msi_name);
    let tmp_dir = std::env::temp_dir().join("dsh-node-install");
    let _ = std::fs::create_dir_all(&tmp_dir);
    let msi_path = tmp_dir.join(&msi_name);
    // 【校验缓存】不只看文件大小——那可能装上一个版本残缺/同目录残留的 MSI。
    // 用官方 SHASUMS256.txt 里该文件的实际哈希核对，对得上才复用。
    // 拿不到哈希（网络问题）时保守起见重新下载。
    let expected_sha = fetch_expected_sha(&version, &msi_name);
    let need_download = match (&expected_sha, std::fs::metadata(&msi_path)) {
        (Some(want), Ok(_)) => match sha256_of(&msi_path) {
            Some(have) if have.eq_ignore_ascii_case(want) => {
                crate::debugger::log_line("[first-run] 缓存 MSI 哈希校验通过，复用");
                false
            }
            Some(_) => {
                crate::debugger::log_line("[first-run] 缓存 MSI 哈希不符，重新下载");
                true
            }
            None => true,
        },
        _ => true,
    };
    // 【安全】路径要拼进 PowerShell 单引号字符串，含单引号会破坏脚本。
    // 单引号字符串里转义单引号的方式是写两遍（''）。用变量统一处理。
    let safe_ps_path = msi_path.display().to_string().replace('\'', "''");
    let safe_url = url.replace('\'', "''");

    let result = (|| -> Result<String, String> {
        if need_download {
            crate::debugger::log_line(&format!("[first-run] 下载 {}", url));
            let ps_dl = format!(
                "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;\
                 Invoke-WebRequest -UseBasicParsing -Uri '{}' -OutFile '{}' -TimeoutSec 600;\
                 (Get-Item -LiteralPath '{}').Length",
                safe_url, safe_ps_path, safe_ps_path
            );
            run_ps(&ps_dl).map_err(|e| format!("下载失败：{}", e))?;
        }

        // 静默安装（/qn 无界面，/norestart 不自动重启）
        crate::debugger::log_line(&format!("[first-run] 安装 {}", msi_path.display()));
        let ps_install = format!(
            "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;\
             $p = Start-Process msiexec.exe -ArgumentList '/i','\"{}\"','/qn','/norestart' -Wait -PassThru;\
             $p.ExitCode",
            safe_ps_path
        );
        let code = run_ps(&ps_install).map_err(|e| format!("调用安装程序失败：{}", e))?;
        let code: i32 = code.trim().parse().unwrap_or(-1);
        // msiexec: 0=成功，3010=成功但需重启，1641=成功且已重启
        if code != 0 && code != 3010 && code != 1641 {
            return Err(format!("安装程序返回代码 {}（非 0 表示失败）", code));
        }
        Ok(version)
    })();

    // 【清理】无论成功失败都清临时文件，避免残留几十 MB 的 MSI。
    // 失败时若删不掉（可能仍被占用）也不影响主流程。
    let _ = std::fs::remove_file(&msi_path);
    let _ = std::fs::remove_dir(&tmp_dir);

    result
}

/// 跑一段 PowerShell 脚本，返回 stdout（已按 UTF-8 解码）。
/// 与 install_kernel_version 里同样的编码处理：不设 OutputEncoding 会得到 GBK 乱码。
fn run_ps(script: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;

    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = cmd.output().map_err(|e| format!("无法启动 PowerShell：{}", e))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        // PowerShell 的 Write-Error 会回显整段脚本，只取最后一行有用信息
        let key = stderr
            .lines()
            .rev()
            .map(|l| l.trim())
            .find(|l| {
                !l.is_empty()
                    && !l.starts_with('+')
                    && !l.starts_with("CategoryInfo")
                    && !l.starts_with("FullyQualifiedErrorId")
            })
            .unwrap_or("未知错误");
        return Err(format!("PowerShell 失败：{}", key));
    }
    Ok(stdout.trim().to_string())
}
/// 从官方 SHASUMS256.txt 取指定文件的 SHA256（大写比较用，这里统一小写返回）。
/// 拿不到返回 None（调用方据此决定是否重下）。
fn fetch_expected_sha(version: &str, filename: &str) -> Option<String> {
    let url = format!("https://nodejs.org/dist/{}/SHASUMS256.txt", version);
    let ps = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;\
         (Invoke-WebRequest -UseBasicParsing -Uri '{}' -TimeoutSec 30).Content",
        url
    );
    let text = run_ps(&ps).ok()?;
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(h), Some(name)) = (it.next(), it.next()) else { continue };
        // 官方格式是「哈希  文件名」，文件名前可能有两个空格，split_whitespace 已处理
        if name.trim_start_matches('*') == filename {
            return Some(h.to_string());
        }
    }
    None
}

/// 算文件的 SHA256（小写十六进制）。读不了返回 None。
fn sha256_of(path: &std::path::Path) -> Option<String> {
    // 用 PowerShell 算，避免引入 sha2 crate（这是本项目唯一需要哈希的地方）
    let safe = path.display().to_string().replace('\'', "''");
    let ps = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8;\
         (Get-FileHash -LiteralPath '{}' -Algorithm SHA256).Hash.ToLower()",
        safe
    );
    run_ps(&ps).ok().map(|s| s.trim().to_string())
}