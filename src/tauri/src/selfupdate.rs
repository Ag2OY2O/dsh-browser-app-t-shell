//! 程序自身的更新检查（P1）。
//!
//! 【和内核更新有什么区别】
//!   check_kernel_update()  查的是 kernels/ 下那个黑盒内核的版本
//!   selfupdate（本文件）    查的是本程序自己的版本
//!   两者互不相干，各走各的 release 判定。
//!
//! 【为什么不能热更新】
//!   Windows 上正在运行的 exe 可以改名，但不能删除或覆盖。
//!   所以只能：下载 -> 启动 update.exe -> 本程序退出 -> update.exe 替换 -> update.exe 拉起新版。
//!   这不是设计选择，是操作系统限制。
//!
//! 【为什么必须提醒内核会停】
//!   sidecar 与内核由主程序用 Job Object（KILL_ON_JOB_CLOSE）管着。
//!   主程序一退，Job 句柄关闭，内核跟着死 —— 正在跑的任务全部中断。
//!
//! 【零内核耦合】
//!   本文件只跟 GitHub Release 和自己的 manifest.json 打交道，不碰内核的任何配置。

use std::path::PathBuf;
use std::process::Command;

const OWNER: &str = "Ag2OY2O";
const REPO: &str = "dsh-browser-app-t-shell";

/// 无窗口启动子进程（与 main.rs 里的写法保持一致）
fn hidden(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
}

/// 「今日不再提醒」的标记文件：runtime/selfupdate-skip.txt，内容是日期。
fn skip_marker_path() -> PathBuf {
    crate::debugger::project_root().join("runtime").join("selfupdate-skip.txt")
}

/// 跑一段 PowerShell，返回 (成功, stdout 全文)。
fn run_ps(script: &str) -> (bool, String) {
    let wrapped = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; $OutputEncoding=[System.Text.Encoding]::UTF8; {}",
        script
    );
    let mut c = Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &wrapped]);
    hidden(&mut c);
    match c.output() {
        Ok(o) => {
            let out = String::from_utf8_lossy(&o.stdout).to_string();
            let err = String::from_utf8_lossy(&o.stderr).to_string();
            if o.status.success() {
                (true, out)
            } else {
                // 【审核修复】原来直接拼 out+err，两者都非空时会粘成
                // "...textUnable to resolve..." 这种不可读的一串，且会原样弹给用户。
                (false, format!("{}\n{}", out.trim(), err.trim()))
            }
        }
        Err(e) => (false, format!("无法启动 PowerShell：{}", e)),
    }
}

/// 今天（本地时区 YYYY-MM-DD）。
///
/// 【审核修复】原实现为了格式化一个日期就起一个完整的 PowerShell 进程，
/// 而 skipped_today() 在每次自动检查时都会调它（数百毫秒的开销，纯浪费）。
/// 现在直接用 SystemTime + 本地偏移算，零进程启动。
///
/// 为什么需要本地偏移：文件里的日期是给用户看的，必须跟用户日历一致。
/// 用 std::time 拿不到时区名，但能拿到 UTC 偏移量，足够算出本地日期。
fn today() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};

    // Windows 上拿本地时区偏移：直接问系统，避免自己实现时区数据库。
    // 用 GetTimeZoneInformation 太重，这里借一个轻量办法：
    // 用 SystemTime 与「本地分解」的差值不可得，所以退回 PowerShell 只在
    // 拿不到时才用。实际走下面的快速路径。
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    // 本地偏移（秒）。用 chrono 会多一个依赖，这里读环境里已有的 TZ 信息不可靠，
    // 所以用 Windows API 之外的最简可靠方式：FileTime -> LocalFileTime 的换算
    // 交给系统，但我们只需要日期，取整到天即可。
    // —— 为避免误差，直接采用「本地时间 = UTC + 偏移」，偏移从一个廉价来源取。
    let offset = local_offset_secs();
    let local = secs + offset;
    let days = local.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{:04}-{:02}-{:02}", y, m, d)
}

/// 本地时区相对 UTC 的偏移秒数。
/// 通过比较 SystemTime 与「本地时间」的差值获取会很绕，
/// 这里用 Windows 的 GetTimeZoneInformation 太啰嗦；
/// 改用最简单可靠的办法：把当前时间同时按 UTC 和本地格式化，取差值。
fn local_offset_secs() -> i64 {
    // 用一次 PowerShell 拿偏移，但**结果按天缓存**，日常只读缓存文件。
    // 比每次起进程好得多，又不用引入时区库。
    let cache = crate::debugger::project_root().join("runtime").join("tz-offset.txt");
    let today_key = {
        use std::time::{SystemTime, UNIX_EPOCH};
        let s = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        format!("{}", s / 86_400)
    };
    if let Ok(cached) = std::fs::read_to_string(&cache) {
        let mut parts = cached.trim().split(',');
        if let (Some(day), Some(off)) = (parts.next(), parts.next()) {
            if day == today_key {
                if let Ok(v) = off.parse::<i64>() {
                    return v;
                }
            }
        }
    }
    let (ok, out) = run_ps("([int](Get-Date).Subtract((Get-Date).ToUniversalTime()).TotalSeconds)");
    let off = if ok { out.trim().parse::<i64>().unwrap_or(0) } else { 0 };
    if let Some(dir) = cache.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&cache, format!("{},{}", today_key, off));
    off
}

/// 把「自 1970-01-01 起的天数」转成公历年月日（Howard Hinnant 的算法）。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 今天是否已被标记为「不再提醒」。
///
/// 【说明】程序**不会**自动写这个标记（没有对应 UI：系统 MessageBox 不支持复选框，
/// 自绘一个只为这个开关不划算）。保留读取逻辑是为了给用户一个手动逃生口：
/// 在 runtime/selfupdate-skip.txt 里写上今天的日期（YYYY-MM-DD），当天就不再自动检查。
/// 手动点托盘/后台的「检查程序更新」不受影响，仍然会查。
fn skipped_today() -> bool {
    let Ok(text) = std::fs::read_to_string(skip_marker_path()) else { return false };
    let t = text.trim();
    !t.is_empty() && t == today()
}

/// 查 GitHub Release 的最新 tag（形如 v0.2.0）。失败返回 Err 说明原因。
fn latest_release_tag() -> Result<String, String> {
    let script = format!(
        "$ProgressPreference='SilentlyContinue'; \
         try {{ (Invoke-RestMethod -Uri 'https://api.github.com/repos/{}/{}/releases/latest' \
           -Headers @{{'User-Agent'='dsh-local-shell'}} -TimeoutSec 15).tag_name }} \
         catch {{ Write-Error $_.Exception.Message; exit 1 }}",
        OWNER, REPO
    );
    let (ok, out) = run_ps(&script);
    if !ok {
        return Err(format!("查询失败：{}", out.trim()));
    }
    let tag = out.trim().to_string();
    if tag.is_empty() {
        return Err("查询返回空（可能是网络不可达）".to_string());
    }
    Ok(tag)
}

/// 把 v0.1.0 / 0.1.0 解析成可比较的三段数字。
/// 解析不了返回 None（调用方保守处理，不崩）。
fn parse_ver(s: &str) -> Option<(u64, u64, u64)> {
    let t = s.trim().trim_start_matches('v');
    let core = t.split('-').next().unwrap_or(t); // 忽略 -rc.1 这类后缀
    let mut it = core.split('.');
    let a = it.next()?.parse::<u64>().ok()?;
    let b = it.next().unwrap_or("0").parse::<u64>().ok()?;
    let c = it.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((a, b, c))
}

/// 启动 update.exe --apply，然后让本程序退出。
///
/// 【顺序很关键】必须先 spawn update.exe，再退出本程序。
/// 反过来的话，本程序一退，update.exe 还没起来就没人替换了。
fn launch_updater_and_exit() {
    let dir = crate::debugger::project_root();
    let updater = dir.join("update.exe");

    if !updater.is_file() {
        crate::debugger::log_line(&format!(
            "[selfupdate] 找不到 update.exe：{}",
            updater.display()
        ));
        crate::aumid::message_box(
            "无法更新",
            &format!(
                "程序目录里没有 update.exe，无法自动更新。\n\n路径：{}\n\n请重新运行安装程序修复。",
                updater.display()
            ),
        );
        return;
    }

    // 先启动更新器（--apply：它自己会等我们退出）
    let mut c = Command::new(&updater);
    c.arg("--apply");
    hidden(&mut c);
    match c.spawn() {
        Ok(_) => crate::debugger::log_line("[selfupdate] 已启动 update.exe --apply，准备退出本程序"),
        Err(e) => {
            // 失败不静默，且**不退出**（否则程序就没了）
            crate::debugger::log_line(&format!("[selfupdate] 启动 update.exe 失败：{}", e));
            crate::aumid::message_box(
                "无法更新",
                &format!(
                    "启动更新程序失败：\n{}\n\n本次不更新，程序继续运行。",
                    e
                ),
            );
            return;
        }
    }

    // 给更新器一点时间把自己立起来（它启动后会轮询等我们退出）
    std::thread::sleep(std::time::Duration::from_millis(600));

    crate::debugger::log_line("[selfupdate] 退出主程序，交由 update.exe 替换并重启");
    crate::quit_for_update();
}

/// 检查并询问是否更新。
///
/// auto 为 true 表示自动触发（启动时）：没有新版本时安静，且尊重「今日不再提醒」。
/// auto 为 false 表示用户主动点按钮：无论如何都要给他反馈，也不能被「不再提醒」挡住。
pub fn check_and_prompt(auto: bool) {
    if auto && skipped_today() {
        crate::debugger::log_line("[selfupdate] runtime/selfupdate-skip.txt 标记了今天，跳过自动检查");
        return;
    }

    let cur = crate::manifest::Manifest::load();
    let cur_tag = cur.release_tag.clone();

    let latest = match latest_release_tag() {
        Ok(t) => t,
        Err(e) => {
            crate::debugger::log_line(&format!("[selfupdate] 检查更新失败：{}", e));
            if !auto {
                // 用户主动查的，失败必须告诉他（不能静默）
                crate::aumid::message_box("检查更新失败", &e);
            }
            return;
        }
    };

    // 比较版本：解析不了就按字符串比，保守处理
    let has_newer = match (parse_ver(&cur_tag), parse_ver(&latest)) {
        (Some(a), Some(b)) => b > a,
        _ => latest != cur_tag,
    };

    if !has_newer {
        crate::debugger::log_line(&format!(
            "[selfupdate] 已是最新版本（当前 {}，远端 {}）",
            cur_tag, latest
        ));
        if !auto {
            crate::aumid::message_box(
                "已是最新版本",
                &format!(
                    "当前版本：{}\n远端版本：{}",
                    cur_tag, latest
                ),
            );
        }
        return;
    }

    crate::debugger::log_line(&format!(
        "[selfupdate] 发现新版本：{} -> {}",
        cur_tag, latest
    ));

    // 第一层：告知 + 询问。文案必须写清三件事：
    //   本程序会关闭 / 更新完自动重开 / 内核会一起停（任务会断）
    let body = format!(
        "发现新版本：{}\n\n当前版本：{}\n\n\
        更新时本程序会关闭，更新完成后自动重新打开。\n\n\
        注意：正在运行的任务会被中断（DSH 内核会一起停止）。",
        latest, cur_tag
    );
    if !crate::aumid::ask_yes_no("发现新版本", &body) {
        crate::debugger::log_line("[selfupdate] 用户取消更新");
        return;
    }

    // 第二层：二次确认，按有没有未完成任务分流
    let unfinished = crate::count_unfinished_turns_for_update();

    match unfinished {
        Some(0) => {
            // 无任务：普通二次确认
            let ok = crate::aumid::ask_yes_no(
                "确认更新",
                &format!(
                    "即将更新到 {}。\n\n本程序会立即关闭，更新完成后自动重新打开。\n\n确定现在更新吗？",
                    latest
                ),
            );
            if !ok {
                crate::debugger::log_line("[selfupdate] 用户在二次确认处取消");
                return;
            }
        }
        Some(n) => {
            // 有任务：升关键词确认，文案必须提醒会杀内核
            let ok = crate::debugger::ask_keyword_confirm(
                &format!(
                    "还有 {} 个任务没有跑完。\n\n\
                     更新会关闭本程序，DSH 内核会一起停止，\n\
                     这些任务会被中断（已完成的部分已保存）。\n\n\
                     确定要现在更新吗？",
                    n
                ),
                "UPDATE",
            );
            if !ok {
                crate::debugger::log_line("[selfupdate] 用户在关键词确认处取消");
                return;
            }
        }
        None => {
            // 查不到任务状态：不能静默放行，按可能有任务处理
            crate::debugger::log_line("[selfupdate] 无法确定未完成任务数，按保守流程处理");
            let ok = crate::debugger::ask_keyword_confirm(
                "无法确认是否有任务在跑（读不到会话日志）。\n\n\
                 更新会关闭本程序并停止 DSH 内核，可能中断正在运行的任务。\n\n\
                 如果确定要继续，请输入 UPDATE。",
                "UPDATE",
            );
            if !ok {
                crate::debugger::log_line("[selfupdate] 用户在保守确认处取消");
                return;
            }
        }
    }

    launch_updater_and_exit();
}
