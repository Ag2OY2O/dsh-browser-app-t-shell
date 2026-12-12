//! DSH 更新器（B11a）。
//!
//! 【为什么是独立 exe】
//!   主程序正在运行时，Windows 不允许替换它自己的 exe。
//!   所以必须由一个独立进程来替换主程序。
//!
//! 【为什么用 PowerShell 而不是 reqwest】
//!   本项目强依赖 Windows，PowerShell 必然存在。
//!   用 Invoke-WebRequest + Expand-Archive 零额外依赖，exe 保持 133KB；
//!   引 reqwest + zip 会让 exe 涨到 3-5MB 且编译慢。
//!
//! 【流程】
//!   [0] 自愈：清理上次留下的 update.exe.old
//!   [1] 读 manifest.json 拿当前版本
//!   [2] 查 GitHub Releases 拿目标版本，相同则退出（幂等）
//!   [3] 下载整包到临时目录
//!   [4] 解压
//!   [5] 自更新三步：旧 exe 改名 .old -> 新 exe 上岗 -> 失败回滚
//!   [6] 替换其余 exe
//!   [7] 写日志退出
//!
//! 【失败不静默】所有失败都写 runtime/update.log。

use std::path::{Path, PathBuf};
use std::process::Command;

const OWNER: &str = "Ag2OY2O";
const REPO: &str = "dsh-browser-app-t-shell";

/// 程序目录 = 本 exe 所在目录。
fn install_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 更新日志：runtime/update.log，格式 [unix秒] 消息。
fn log(msg: &str) {
    let dir = install_dir().join("runtime");
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("update.log");
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!("[{}] {}\n", ts, msg);
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = f.write_all(line.as_bytes());
    }
    eprint!("{}", line);
}

/// 跑一段 PowerShell，返回 (成功, 输出)。
/// 统一加 -NoProfile -NonInteractive -WindowStyle Hidden，避免弹窗和 profile 干扰。
fn ps(script: &str) -> (bool, String) {
    // 【编码】PowerShell 5.1 默认输出 GBK，Rust 按 UTF-8 读会乱码。
    // 解法：脚本开头强制设 OutputEncoding 为 UTF-8，并让 PowerShell 用 UTF-8 写 stdout。
    let wrapped = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; $OutputEncoding=[System.Text.Encoding]::UTF8; {}",
        script
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &wrapped]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    match cmd.output() {
        Ok(o) => {
            let out = String::from_utf8_lossy(&o.stdout).to_string();
            let err = String::from_utf8_lossy(&o.stderr).to_string();
            // 【只留关键信息】PowerShell 的 Write-Error 会把整段脚本回显出来，
            // 直接拼进日志会淹没真正的原因。这里只取最后一行非空内容。
            let combined = format!("{}{}", out, err);
            // 从后往前找第一个「有用」的行，找到即停（比 filter 整个迭代器再取末尾高效）
            let key = combined
                .lines()
                .rev()
                .map(|l| l.trim())
                .find(|l| {
                    !l.is_empty()
                        && !l.starts_with('+')
                        && !l.starts_with("CategoryInfo")
                        && !l.starts_with("FullyQualifiedErrorId")
                })
                .unwrap_or("")
                .to_string();
            (o.status.success(), key)
        }
        Err(e) => (false, format!("无法启动 PowerShell：{}", e)),
    }
}

/// [0] 自愈：清理上次更新留下的 update.exe.old。
fn self_heal() {
    let old = install_dir().join("update.exe.old");
    if !old.exists() {
        return;
    }
    match std::fs::remove_file(&old) {
        Ok(()) => log("自愈：已清理 update.exe.old"),
        Err(e) => log(&format!("自愈：清理 update.exe.old 失败（{}），下次启动重试", e)),
    }
}

/// 读 manifest.json 拿当前版本与 releaseTag。
fn read_manifest() -> Option<(String, String)> {
    let p = install_dir().join("manifest.json");
    let text = std::fs::read_to_string(&p).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let ver = v["program"]["version"].as_str()?.to_string();
    let tag = v["program"]["releaseTag"].as_str()?.to_string();
    Some((ver, tag))
}

/// [2] 查 GitHub Releases 的最新 tag。
/// 用 API 而不是 releases/latest —— 后者在私有仓库下匿名拿不到。
fn latest_release_tag() -> Result<String, String> {
    let url = format!("https://api.github.com/repos/{}/{}/releases/latest", OWNER, REPO);
    let script = format!(
        "$ProgressPreference='SilentlyContinue'; \
         try {{ (Invoke-RestMethod -Uri '{}' -Headers @{{'User-Agent'='dsh-updater'}}).tag_name }} \
         catch {{ Write-Error $_.Exception.Message; exit 1 }}",
        url
    );
    let (ok, out) = ps(&script);
    if !ok {
        return Err(format!("查询最新版本失败：{}", out.trim()));
    }
    let tag = out.trim().to_string();
    if tag.is_empty() {
        return Err("查询最新版本返回空".to_string());
    }
    Ok(tag)
}

/// [3] 下载整包 zip 到临时目录。
fn download_zip(tag: &str, dest: &PathBuf) -> Result<(), String> {
    // 资产名不猜：先查 API 拿真实名字（GitHub 会把空格转成点号）
    let api = format!("https://api.github.com/repos/{}/{}/releases/tags/{}", OWNER, REPO, tag);
    let script = format!(
        "$ProgressPreference='SilentlyContinue'; \
         try {{ \
           $r = Invoke-RestMethod -Uri '{}' -Headers @{{'User-Agent'='dsh-updater'}}; \
           ($r.assets | Where-Object {{ $_.name -like '*.zip' }} | Select-Object -First 1).name \
         }} catch {{ Write-Error $_.Exception.Message; exit 1 }}",
        api
    );
    let (ok, out) = ps(&script);
    if !ok {
        return Err(format!("查询资产名失败：{}", out.trim()));
    }
    let asset = out.trim().to_string();
    if asset.is_empty() {
        return Err(format!("Release {} 里没有 .zip 资产", tag));
    }
    log(&format!("资产名：{}", asset));

    let url = format!(
        "https://github.com/{}/{}/releases/download/{}/{}",
        OWNER, REPO, tag, asset
    );
    let dl = format!(
        "$ProgressPreference='SilentlyContinue'; \
         try {{ Invoke-WebRequest -Uri '{}' -OutFile '{}' -UseBasicParsing }} \
         catch {{ Write-Error $_.Exception.Message; exit 1 }}",
        url,
        dest.display()
    );
    let (ok, out) = ps(&dl);
    if !ok {
        return Err(format!("下载失败：{}", out.trim()));
    }
    let size = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    if size < 1024 * 1024 {
        return Err(format!("下载的文件过小（{} 字节），可能不是有效包", size));
    }
    // 【强制校验】下载后拉 SHA256SUMS 比对哈希。
    // 只查大小防不住伪造：GitHub 账号失陷时攻击者能换掉 zip。
    // 拿不到校验和就拒绝安装（宁可失败不可被投毒）。
    let expected = fetch_expected_zip_sha(tag)?;
    let actual = sha256_of_file(dest)?;
    if !actual.eq_ignore_ascii_case(&expected) {
        return Err(format!(
            "哈希校验失败：期望 {}，实际 {}。拒绝安装。",
            expected, actual
        ));
    }
    log("SHA256 校验通过");
    log(&format!("下载完成：{} 字节", size));
    Ok(())
}

/// [4] 解压到目标目录。
fn extract_zip(zip: &Path, dest: &Path) -> Result<(), String> {
    let script = format!(
        "try {{ Expand-Archive -Path '{}' -DestinationPath '{}' -Force }} \
         catch {{ Write-Error $_.Exception.Message; exit 1 }}",
        zip.display(),
        dest.display()
    );
    let (ok, out) = ps(&script);
    if !ok {
        return Err(format!("解压失败：{}", out.trim()));
    }
    Ok(())
}

/// [5][6] 替换安装目录里的 exe。
///
/// 【为什么分两步】
///   update.exe 自己正在运行，Windows 不允许覆盖它，但允许改名。
///   所以：旧 update.exe 改名 .old 腾位置 -> 新 update.exe 复制上岗。
///   其余 exe 没在运行，直接覆盖即可。
///
/// 【失败必须回滚】改名成功但上岗失败时，安装目录会没有 update.exe。
///   这时把 .old 改回去，恢复原状。回滚也失败则记严重日志。
fn replace_executables(extract_dir: &Path) -> Result<(), String> {
    let dir = install_dir();
    let self_exe = dir.join("update.exe");
    let self_old = dir.join("update.exe.old");
    let new_self = extract_dir.join("update.exe");

    // 前置校验：新 update.exe 必须存在且大小合理（防止解压出空占位）
    if !new_self.is_file() {
        return Err(format!("解压目录里没有 update.exe：{}", new_self.display()));
    }
    let new_size = std::fs::metadata(&new_self).map(|m| m.len()).unwrap_or(0);
    if new_size < 50 * 1024 {
        return Err(format!("新 update.exe 过小（{} 字节），拒绝替换", new_size));
    }

    // 步骤 1：旧 update.exe 改名 .old（腾位置）
    if self_exe.exists() {
        if self_old.exists() {
            // 上次残留，先清掉（此时它没在运行）
            let _ = std::fs::remove_file(&self_old);
        }
        std::fs::rename(&self_exe, &self_old)
            .map_err(|e| format!("改名 update.exe -> .old 失败：{}", e))?;
        log("已把旧 update.exe 改名为 update.exe.old");
    }

    // 步骤 2：新 update.exe 上岗
    if let Err(e) = std::fs::copy(&new_self, &self_exe) {
        // 回滚：把 .old 改回去
        let rollback = if self_old.exists() {
            std::fs::rename(&self_old, &self_exe).is_ok()
        } else {
            true
        };
        if rollback {
            log(&format!("复制新 update.exe 失败（{}），已回滚", e));
        } else {
            log(&format!(
                "【严重】复制新 update.exe 失败（{}），且回滚也失败！",
                e
            ));
            log("请手动把 update.exe.old 改名为 update.exe，或重新运行安装程序");
        }
        return Err(format!("复制新 update.exe 失败：{}", e));
    }
    log("新 update.exe 已上岗");

    // 步骤 3：其余 exe 直接覆盖（没在运行）
    let others = ["dsh-local-shell.exe", "install.exe", "uninstall.exe"];
    for name in others {
        let src = extract_dir.join(name);
        if !src.is_file() {
            log(&format!("跳过 {}：解压目录里没有", name));
            continue;
        }
        let dst = dir.join(name);
        match std::fs::copy(&src, &dst) {
            Ok(_) => log(&format!("已替换 {}", name)),
            Err(e) => {
                // 单个文件失败不中断整体，但必须记日志（不静默）
                log(&format!("替换 {} 失败：{}", name, e));
            }
        }
    }

    Ok(())
}

/// 进程是否还活着（按 pid 查 tasklist）。
fn is_process_alive(pid: u32) -> bool {
    let (ok, out) = ps(&format!(
        "try {{ Get-Process -Id {} -ErrorAction Stop | Out-Null; 'YES' }} catch {{ 'NO' }}",
        pid
    ));
    ok && out.trim().contains("YES")
}

/// 自动重启失败时给用户一个可见提示。
///
/// 【为什么需要】update.exe 是隐藏启动的（CREATE_NO_WINDOW），
/// 失败只写 update.log 用户永远看不到，只会发现"程序没了"。
/// 这里弹一个系统 MessageBox，至少告诉他手动去开哪个文件。
fn notify_user_restart_failed(reason: &str) {
    let exe = install_dir().join("dsh-local-shell.exe");
    // 单引号转义：PowerShell 里两个单引号表示一个
    let msg = format!(
        "更新已完成，但自动重新打开失败：{}\n\n请手动运行：\n{}",
        reason,
        exe.display()
    )
    .replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName PresentationFramework; \
         [System.Windows.MessageBox]::Show('{}','更新提示') | Out-Null",
        msg
    );
    let _ = ps(&script);
}

/// 【等待主程序退出】轮询同名进程，直到它消失或超时。
///
/// 为什么不用 Wait-Process：它按 PID 等；但主程序重启后 PID 会变，
/// 而这里要等的是"当前这个正在运行的主程序进程"。
/// 用 tasklist 按映像名轮询最稳：不依赖 PID，也不会误等新起的进程
/// （新进程由 update.exe 自己启动，在等待结束之后）。
fn wait_for_main_exit(timeout_secs: u64) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    loop {
        let script = "try { $p = Get-Process -Name 'dsh-local-shell' -ErrorAction Stop; if ($p) { 'RUNNING' } } catch { 'GONE' }";
        let (ok, out) = ps(script);
        // 【审核修复】原来把 ps 失败（重定向后 out 是错误信息）当成"还在跑"，
        // 于是一路轮询到 120 秒超时才放弃。现在：只要不是明确 RUNNING 就认为已退出。
        if ok && out.trim() == "GONE" {
            return true;
        }
        if !ok || !out.contains("RUNNING") {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            log(&format!("等待主程序退出超时（{} 秒）", timeout_secs));
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

/// 【重启主程序】更新完成后把新版本拉起来。
///
/// 用 detached 方式启动：update.exe 自己马上就要退出，
/// 不能让它成为主程序的父进程（否则主程序可能跟着被清理）。
fn restart_main() -> Result<(), String> {
    let exe = install_dir().join("dsh-local-shell.exe");
    if !exe.is_file() {
        return Err(format!("主程序不存在：{}", exe.display()));
    }
    let mut cmd = Command::new(&exe);
    // 不传 --first-run：那是安装后首次配置用的，每次更新都跑会烦人
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS(0x8) | CREATE_NEW_PROCESS_GROUP(0x200)
        cmd.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    match cmd.spawn() {
        Ok(child) => {
            // 【审核修复】spawn 成功只代表进程创建了，新 exe 仍可能立刻失败
            // （缺 DLL、文件损坏等）。这里等一小会儿看它是否还活着。
            let pid = child.id();
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let alive = is_process_alive(pid);
            if alive {
                log(&format!("已启动新版本主程序（pid={}）", pid));
                Ok(())
            } else {
                Err(format!("新版本启动后立即退出（pid={}），可能是文件损坏或缺依赖", pid))
            }
        }
        Err(e) => Err(format!("启动主程序失败：{}", e)),
    }
}

/// 【审核修复 2026-12-10】--apply 模式下的统一失败出口。
///
/// 为什么需要它：主程序点「更新」后**已经退出**了（wait_for_main_exit 返回 true 才走到这），
/// 之后无论 manifest 读失败、查版本失败、下载失败、解压失败、替换失败，
/// 原来的写法都是直接 std::process::exit(1) —— 用户看到的是程序无声无息消失，
/// 没有窗口、没有对话框、没有任何提示（因为 update.exe 是隐藏启动的）。
///
/// 这里统一兜底：失败时把旧版本重新拉起来（旧 exe 此时仍是完好的，
/// 替换失败会回滚），至少让用户回到可用状态，而不是对着空桌面发呆。
fn fail_and_exit(msg: &str, apply_mode: bool) -> ! {
    log(msg);
    if apply_mode {
        log("更新失败，尝试拉起原版本以免程序消失");
        match restart_main() {
            Ok(()) => log("已恢复原版本"),
            Err(e) => {
                log(&format!("【需要手动处理】无法拉起原版本：{}", e));
                log("请手动运行程序目录下的 dsh-local-shell.exe，或重新运行安装程序");
            }
        }
    }
    std::process::exit(1);
}

fn main() {
    // 【测试入口】--test-replace <解压目录>
    // 只跑替换逻辑，不联网。用于验证自更新三步与回滚。
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--test-replace" {
        let ext = PathBuf::from(&args[2]);
        log("=== 测试模式：只跑替换逻辑 ===");
        match replace_executables(&ext) {
            Ok(()) => {
                log("替换成功");
                std::process::exit(0);
            }
            Err(e) => {
                log(&format!("替换失败：{}", e));
                std::process::exit(1);
            }
        }
    }

    // 【--apply：主程序点「更新」后走的正式入口】
    // 与裸跑的区别：先等主程序退出，替换完再把它拉起来。
    // 裸跑（不带参数）保留给"程序没开的时候手动更新"。
    let apply_mode = args.iter().any(|a| a == "--apply");
    if apply_mode {
        log("=== dsh-updater 启动（--apply 模式：等主程序退出 → 替换 → 重启）===");
        // 主程序退出前 update.exe 就起来了，这里等它走。
        // 超时 120 秒：主程序要收 Job（杀内核）+ 关窗口，正常几秒内完成。
        if !wait_for_main_exit(120) {
            // 主程序还在跑，不重启（它本来就在），只记日志退出
            log("主程序仍在运行，放弃本次更新（避免替换失败留下半截状态）");
            std::process::exit(1);
        }
        log("主程序已退出，开始更新");
    } else {
        log("=== dsh-updater 启动 ===");
    }

    self_heal();

    let (cur_ver, cur_tag) = match read_manifest() {
        Some(v) => v,
        None => {
            fail_and_exit(
                "读不到 manifest.json，无法判断当前版本。请重新运行安装程序，或手动下载最新版",
                apply_mode,
            );
        }
    };
    log(&format!("当前版本：{}（{}）", cur_ver, cur_tag));

    // [2] 查最新版本
    let latest = match latest_release_tag() {
        Ok(t) => t,
        Err(e) => fail_and_exit(&e, apply_mode),
    };
    log(&format!("最新版本：{}", latest));

    if latest == cur_tag {
        log("已是最新版本，无需更新（幂等退出）");
        // 【审核修复】--apply 模式下主程序已经退出了。
        // 若走到这里（例如另一个更新器刚装完、manifest 已是最新），
        // 用户点了"更新"却得到一个关着的程序。所以要把它拉回来。
        if apply_mode {
            log("仍在 --apply 模式，把程序重新拉起来");
            match restart_main() {
                Ok(()) => log("已重新启动"),
                Err(e) => {
                    log(&format!("【需要手动处理】自动重启失败：{}", e));
                    notify_user_restart_failed(&e);
                }
            }
        }
        std::process::exit(0);
    }

    // [3][4] 下载并解压到临时目录
    let tmp = std::env::temp_dir().join(format!("dsh-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    if let Err(e) = std::fs::create_dir_all(&tmp) {
        fail_and_exit(&format!("无法创建临时目录：{}", e), apply_mode);
    }
    let zip = tmp.join("update.zip");

    if let Err(e) = download_zip(&latest, &zip) {
        let _ = std::fs::remove_dir_all(&tmp);
        fail_and_exit(&e, apply_mode);
    }

    let extract_dir = tmp.join("extracted");
    if let Err(e) = extract_zip(&zip, &extract_dir) {
        let _ = std::fs::remove_dir_all(&tmp);
        fail_and_exit(&e, apply_mode);
    }
    log(&format!("解压完成：{}", extract_dir.display()));

    // [5][6] 替换
    match replace_executables(&extract_dir) {
        Ok(()) => {
            // 【必须】把新版本写回 manifest，否则下次运行又判定"有更新"，无限重复
            let inst = install_dir();
            match write_manifest_version(&inst, &latest) {
                Ok(()) => log(&format!("manifest 已更新为 {}", latest)),
                Err(e) => log(&format!("警告：manifest 写回失败（{}），下次可能重复更新", e)),
            }
            log(&format!("更新完成：{} -> {}", cur_tag, latest));
            if apply_mode {
                // 更新完自动把程序拉起来（用户明确要求：更新完自动重开）
                match restart_main() {
                    Ok(()) => log("已自动重启，本次更新流程结束"),
                    Err(e) => log(&format!("【需要手动处理】自动重启失败：{}", e)),
                }
            } else {
                log("请重新启动程序以使用新版本");
            }
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            fail_and_exit(&format!("替换失败：{}", e), apply_mode);
        }
    }

    let _ = std::fs::remove_dir_all(&tmp);
    std::process::exit(0);
}
/// 更新完成后把 manifest.json 的版本号改掉。
///
/// 【为什么必须做】不写回的话下次运行 update.exe 还认为自己是旧版本，
/// 又下载又替换一遍——无限重复更新。实测更新完 manifest 仍是 0.0.9。
///
/// 失败不致命（日志记录后继续），但会导致下次重复更新，所以要尽量做成。
fn write_manifest_version(dir: &std::path::Path, tag: &str) -> Result<(), String> {
    let p = dir.join("manifest.json");
    let text = std::fs::read_to_string(&p).map_err(|e| format!("读不到 manifest.json：{}", e))?;
    let mut v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("manifest.json 不是合法 JSON：{}", e))?;

    // tag 形如 v0.1.0；版本号去掉前导 v
    let version = tag.trim_start_matches('v').to_string();
    v["program"]["version"] = serde_json::Value::String(version);
    v["program"]["releaseTag"] = serde_json::Value::String(tag.to_string());

    let out = serde_json::to_string_pretty(&v).map_err(|e| format!("序列化失败：{}", e))?;

    // 原子写：先写 .tmp 再改名，避免写一半把 manifest 弄坏
    let tmp = dir.join("manifest.json.tmp");
    std::fs::write(&tmp, out.as_bytes()).map_err(|e| format!("写临时文件失败：{}", e))?;
    std::fs::rename(&tmp, &p).map_err(|e| format!("改名失败：{}", e))?;
    Ok(())
}
/// 从 Release 的 SHA256SUMS 里取 .zip 的哈希（小写）。
/// 拿不到返回 Err —— 调用方据此拒绝安装，不降级。
fn fetch_expected_zip_sha(tag: &str) -> Result<String, String> {
    let api = format!("https://api.github.com/repos/{}/{}/releases/tags/{}", OWNER, REPO, tag);
    // 用 API 拿 assets 里的 SHA256SUMS 下载地址，再取内容
    let script = format!(
        "$ProgressPreference='SilentlyContinue'; \
         $r = Invoke-RestMethod -Uri '{}' -Headers @{{'User-Agent'='dsh-updater'}}; \
         $a = $r.assets | Where-Object {{ $_.name -eq 'SHA256SUMS' }} | Select-Object -First 1; \
         if (-not $a) {{ Write-Error 'Release 里没有 SHA256SUMS'; exit 1 }}; \
         $tmp = Join-Path $env:TEMP ('dsh-sums-' + [guid]::NewGuid().ToString('N') + '.txt'); \
         Invoke-WebRequest -Uri $a.browser_download_url -UseBasicParsing -OutFile $tmp; \
         $t = [IO.File]::ReadAllText($tmp); Remove-Item $tmp -Force -ErrorAction SilentlyContinue; $t",
        api
    );
    let (ok, out) = ps_full(&script);
    if !ok {
        return Err(format!("拿不到 SHA256SUMS：{}", out.trim()));
    }
    for line in out.lines() {
        let mut it = line.split_whitespace();
        let (Some(h), Some(name)) = (it.next(), it.next()) else { continue };
        // Windows 的换行是 \r\n，lines() 只去 \n，name 尾部会残留 \r
        if name.trim_end().ends_with(".zip") {
            return Ok(h.to_lowercase());
        }
    }
    Err("SHA256SUMS 里没找到 zip 的哈希".to_string())
}

/// 算文件的 SHA256（小写十六进制）。
/// 用 Rust 原生实现：不依赖 PowerShell，跨机器稳定。
fn sha256_of_file(path: &std::path::Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let data = std::fs::read(path).map_err(|e| format!("读文件失败：{}", e))?;
    let mut h = Sha256::new();
    h.update(&data);
    let digest = h.finalize();
    // sha2 0.11 的 finalize() 返回 Array，逐字节编成小写十六进制
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest.iter() {
        hex.push_str(&format!("{:02x}", b));
    }
    Ok(hex)
}
/// 跑 PowerShell 并返回**完整** stdout（不像 ps() 只取最后一行）。
/// 用于需要多行输出的场景，比如解析 SHA256SUMS。
fn ps_full(script: &str) -> (bool, String) {
    let wrapped = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; $OutputEncoding=[System.Text.Encoding]::UTF8; {}",
        script
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &wrapped]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    match cmd.output() {
        Ok(o) => {
            let out = String::from_utf8_lossy(&o.stdout).to_string();
            let err = String::from_utf8_lossy(&o.stderr).to_string();
            (o.status.success(), if o.status.success() { out } else { format!("{}{}", out, err) })
        }
        Err(e) => (false, format!("无法启动 PowerShell：{}", e)),
    }
}