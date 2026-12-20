//! 工作区路径检查（L1 程序侧的只读诊断模块）
//!
//! 【红线】只读 workspace.json、只 mkdir 建目录。
//! 绝不写 workspace.json、绝不改会话 cwd、绝不调 create/delete。
//! 理由见 docs/DESIGN-workspace-check.md 第二节（Hermes 五次事故：
//! 改 workspace.json 漏字段 → ZodError → workspace 插件拒绝加载 → 5 个服务级联 pending → 用户被困在空状态）。
//! 最坏结果 = 建了个空目录，不会炸 DSH。
//!
//! 本模块被 main.rs（启动时异步检查、托盘菜单）和 debugger.rs（列表界面）共用。

use crate::debugger;

/// 一个失效的工作区条目
#[derive(Clone)]
pub struct BrokenWorkspace {
    pub title: String,
    pub path: String,
    /// 父目录是否存在（false 表示重建会创建整条路径）
    pub parent_exists: bool,
}

/// 一个会话目录的统计（按工作区归组）
#[derive(Clone)]
pub struct SessionGroup {
    /// 工作区标题；未匹配到已登记工作区时为 "(未分组)"
    pub title: String,
    /// 该目录下的会话数
    pub sessions: usize,
    /// 会话文件缺失/损坏的数量
    pub corrupt: usize,
    /// 对应工作区路径（未分组时为空）
    pub path: String,
    /// 工作区路径是否还存在
    pub path_ok: bool,
    /// 是否已登记到 workspace.json
    pub registered: bool,
}

/// 工作区检查结果
pub struct WorkspaceCheckResult {
    /// 读不到配置时的原因（有值 = 检查被跳过）
    pub skip_reason: Option<String>,
    /// 【多目录扫描】本次扫的是哪个数据根（界面显示"扫描来源"用）
    pub scanned_home: String,
    /// 【只读锁】该数据根是否允许写操作。
    /// 只有项目自己的 data/ 为 true；扫 ~/.dsh 或用户自选目录一律 false，
    /// 此时所有写操作按钮必须锁死（绝不写别人的数据）。
    pub writable: bool,
    /// 所有工作区总数
    pub total: usize,
    /// 路径失效的条目
    pub broken: Vec<BrokenWorkspace>,
    /// 位于项目目录之外的工作区（便携性检查，仅提示不代做）
    pub outside_project: Vec<(String, String)>,
    /// 【会话统计】按工作区归组的会话数
    pub session_groups: Vec<SessionGroup>,
    /// 会话总数
    pub session_total: usize,
    /// 未分组会话数
    pub session_orphan: usize,
    /// 损坏会话数
    pub session_corrupt: usize,
    /// 会话归属异常（只读诊断：未登记 / 错位 / 双主）
    pub owner_issues: Vec<OwnerIssue>,
}

/// 一条会话归属异常（诊断用，只读）
#[derive(Clone, Copy)]
pub enum OwnerIssueKind {
    /// 未登记：sessionIds 里没有它，但 cwd 有明确归属
    Unregistered,
    /// 登记错位：登记在某个工作区，但 cwd 属于另一个
    Misattributed,
    /// 双主：同一个 session 被登记在多个工作区
    Dual,
}

pub struct OwnerIssue {
    /// 异常类型（枚举，避免字符串拼错）
    pub kind: OwnerIssueKind,
    pub session: String,
    /// 会话 header 里的 cwd
    pub cwd: String,
    /// 当前登记在哪个工作区的 id（未登记为空）
    pub in_workspace: String,
    /// 按 cwd 算应该属于哪个工作区的 id（无归属为空）
    pub should_be: String,
    /// 应该归属的工作区标题
    pub title: String,
}

/// 重建方式
#[derive(Clone, Copy, PartialEq)]
pub enum RebuildMode {
    /// 原位置重建：会话 cwd 不变，DSH 里自动恢复
    Original,
    /// 建到 <程序目录>/workspaces/ 下：便携布局，但会话需用户自行迁移
    Portable,
}

/// 极简时间戳（秒），只用于日志行首
fn now_secs() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let s = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("{}", s)
}

/// 写工作区检查日志（用户明确要求：失败/跳过/提示都必须留痕，绝不静默）
pub fn workspace_log(msg: &str) {
    let dir = debugger::project_root().join("runtime");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("workspace-check.log");
    let line = format!("[{}] {}\n", now_secs(), msg);
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }

    // 【自动清理】与 debugger.log 同样策略：超过 2MB 只留末尾 512KB。
    // 每次启动都写几行，长期运行会无限增长。
    debugger::trim_log_if_needed(&path, 2 * 1024 * 1024, 512 * 1024);
}

/// 【内核对齐】复刻内核 `projectKey(cwd)` 的编码规则。
///
/// 来源：`dsh-session-persistence-jsonl/lib/index.js` 的 `projectKey()`。
///
/// 规则：`/` `\\` `:` 压成单个 `-`（连续分隔符只留一个）；
/// 其余字符里 `[A-Za-z0-9._-]` 原样保留，其他一律 `~XXXX`（大写十六进制补 4 位）。
/// 最后套 `--<内容>--`，去掉开头的 `-`，截断到 251 字符（空则 `root`）。
///
/// **为什么不能反向解码**：分隔符和原生的 `-` 编码后分不出来（有损），
/// 所以只能把 workspace.json 里的 path 正向编码成 key，再和目录名比对。
fn project_key(cwd: &str) -> String {
    let mut readable = String::new();
    let mut separator_run = false;
    for ch in cwd.chars() {
        if ch == '/' || ch == '\\' || ch == ':' {
            if !separator_run {
                readable.push('-');
            }
            separator_run = true;
        } else if ch != '~' && (ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' || ch == '-') {
            readable.push(ch);
            separator_run = false;
        } else {
            // 内核按 UTF-16 code unit 编码；非 BMP 字符会拆成两个 ~XXXX
            let mut buf = [0u16; 2];
            for unit in ch.encode_utf16(&mut buf) {
                readable.push_str(&format!("~{:04X}", unit));
            }
            separator_run = false;
        }
    }
    let trimmed = readable.trim_start_matches('-');
    let body = if trimmed.is_empty() { "root" } else { trimmed };
    let sliced: String = body.chars().take(251).collect();
    format!("--{}--", sliced)
}

/// 扫描会话目录，按工作区归组统计。只读，绝不修改。
///
/// 目录布局：`<dsh_home>/sessions/<projectKey(cwd)>/<session-id>/session*.zstd`
fn scan_sessions(
    dsh_home: &std::path::Path,
    key_to_ws: &std::collections::HashMap<String, (String, String)>,
) -> (Vec<SessionGroup>, usize, usize, usize) {
    let sdir = dsh_home.join("sessions");
    let mut groups: Vec<SessionGroup> = Vec::new();
    let mut total = 0usize;
    let mut orphan = 0usize;
    let mut corrupt = 0usize;

    let Ok(rd) = std::fs::read_dir(&sdir) else {
        return (groups, 0, 0, 0);
    };

    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_dir() {
            continue;
        }
        let dir_name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();

        // 数这个目录下的会话及其损坏情况
        let mut sess = 0usize;
        let mut bad = 0usize;
        if let Ok(sub) = std::fs::read_dir(&p) {
            for s in sub.flatten() {
                let sp = s.path();
                if !sp.is_dir() {
                    continue;
                }
                sess += 1;
                let has = sp.join("session.v4.jsonl.zstd").exists()
                    || sp.join("session.jsonl.zstd").exists();
                if !has {
                    bad += 1;
                }
            }
        }

        total += sess;
        corrupt += bad;

        let (title, path, registered, path_ok) = match key_to_ws.get(&dir_name) {
            Some((t, wp)) => {
                let ok = std::path::Path::new(wp).exists();
                (t.clone(), wp.clone(), true, ok)
            }
            None => {
                orphan += sess;
                ("(未分组)".to_string(), String::new(), false, false)
            }
        };

        groups.push(SessionGroup { title, sessions: sess, corrupt: bad, path, path_ok, registered });
    }

    // 会话多的排前面，未分组的沉底
    groups.sort_by(|a, b| {
        b.registered.cmp(&a.registered)
            .then(b.sessions.cmp(&a.sessions))
    });
    (groups, total, orphan, corrupt)
}

/// 执行工作区路径检查。只读 + 只判断，不做任何修改。
pub fn check_workspaces(dsh_home: &str) -> WorkspaceCheckResult {
    check_workspaces_ex(dsh_home, None)
}

/// 带写权限标记的版本。
///
/// writable 传 None 时自动判断：只有「项目自己的 data/」算可写，
/// 其他目录（~/.dsh、用户自选）一律只读，避免误写别人的数据。
pub fn check_workspaces_ex(dsh_home: &str, writable: Option<bool>) -> WorkspaceCheckResult {
    let root_for_check = debugger::project_root();
    let home_path = std::path::Path::new(dsh_home);
    let auto_writable = home_path.starts_with(&root_for_check);
    let mut res = WorkspaceCheckResult {
        skip_reason: None,
        scanned_home: dsh_home.to_string(),
        writable: writable.unwrap_or(auto_writable),
        total: 0,
        broken: Vec::new(),
        outside_project: Vec::new(),
        session_groups: Vec::new(),
        session_total: 0,
        session_orphan: 0,
        session_corrupt: 0,
        owner_issues: Vec::new(),
    };
    let cfg = std::path::Path::new(dsh_home).join("storages/workspace.json");

    let text = match std::fs::read_to_string(&cfg) {
        Ok(t) => t,
        Err(e) => {
            let reason = format!("无法读取 {}（{}）", cfg.display(), e);
            workspace_log(&format!("跳过检查：{}", reason));
            res.skip_reason = Some(reason);
            return res;
        }
    };
    let json: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            let reason = format!("workspace.json 不是合法 JSON（{}）", e);
            workspace_log(&format!("跳过检查：{}", reason));
            res.skip_reason = Some(reason);
            return res;
        }
    };

    // 结构：tables.workspaces.<id>.{path,title}
    let Some(tbl) = json.pointer("/tables/workspaces").and_then(|v| v.as_object()) else {
        let reason = "workspace.json 缺少 tables.workspaces 字段（版本可能不匹配）".to_string();
        workspace_log(&format!("跳过检查：{}", reason));
        res.skip_reason = Some(reason);
        return res;
    };

    let root = debugger::project_root();
    let mut key_to_ws: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    for (_id, w) in tbl {
        res.total += 1;
        let Some(p) = w.get("path").and_then(|v| v.as_str()) else {
            // 条目本身缺 path：也算异常，但不能猜，记日志后跳过这一条
            let title = w.get("title").and_then(|v| v.as_str()).unwrap_or("(无标题)");
            workspace_log(&format!("工作区「{}」缺少 path 字段，已跳过", title));
            continue;
        };
        if p.trim().is_empty() {
            continue;
        }

        let title = w.get("title").and_then(|v| v.as_str()).unwrap_or("(无标题)").to_string();

        // 建立「目录名 -> 工作区」映射，供会话扫描归组
        key_to_ws.insert(project_key(p), (title.clone(), p.to_string()));

        // 便携性检查：记录落在项目目录之外的工作区。只记录，绝不代做迁移
        // （改 workspace.json 的 path 与改会话 cwd 都是红线，且 DSH 没有改 path 的 API）。
        if !std::path::Path::new(p).starts_with(&root) {
            res.outside_project.push((title.clone(), p.to_string()));
        }

        if std::path::Path::new(p).exists() {
            continue;
        }

        let parent_exists = std::path::Path::new(p)
            .parent()
            .map(|d| d.exists())
            .unwrap_or(false);
        res.broken.push(BrokenWorkspace { title, path: p.to_string(), parent_exists });
    }

    if res.broken.is_empty() {
        workspace_log(&format!("检查完成：{} 个工作区，路径全部正常", res.total));
    } else {
        workspace_log(&format!("检查完成：{} 个工作区，{} 个路径不存在", res.total, res.broken.len()));
        for b in &res.broken {
            workspace_log(&format!("  缺失：{} → {}（父目录{}）", b.title, b.path,
                if b.parent_exists { "存在" } else { "也不存在" }));
        }
    }

    // 便携性提示：只写日志，不弹窗（工作区在项目外不是错误，每次弹就是骚扰）。
    if !res.outside_project.is_empty() {
        workspace_log(&format!("便携性提示：{} 个工作区在项目目录外", res.outside_project.len()));
        for (t, p) in &res.outside_project {
            workspace_log(&format!("  项目外：{} → {}", t, p));
        }
        workspace_log("  说明：这些工作区不随项目一起搬走。若要便携，需在 DSH 里新建工作区");
        workspace_log("  指向 <程序目录>/workspaces/ 下，原有会话不会自动跟过去。");
    }

    // 【会话扫描】只读统计 sessions/ 下的会话，按工作区归组
    let (groups, s_total, s_orphan, s_corrupt) = scan_sessions(home_path, &key_to_ws);
    res.session_groups = groups;
    res.session_total = s_total;
    res.session_orphan = s_orphan;
    res.session_corrupt = s_corrupt;
    workspace_log(&format!(
        "会话扫描：{} 个会话（未分组 {}，损坏 {}）",
        s_total, s_orphan, s_corrupt
    ));

    // 【归属诊断】read-only：会话 header cwd 与 workspace.json 的 sessionIds 对照。
    // 只诊断不修（修是显式动作，见 ws-guard 三关自检那套）。
    res.owner_issues = audit_session_owners(dsh_home);

    res
}

/// 会话归属诊断（只读）：调用 tools/audit-session-owners.js 检查 session ↔ workspace 对应。
///
/// 【为什么走 node】会话 header 在多帧 zstd 里；项目不引入 Rust zstd 依赖，
/// 与 count_unfinished_turns 一样委托 node 读（见 main.rs）。
/// 【绝不写盘】只读 workspace.json + 会话 header；修复是另一个显式动作。
fn audit_session_owners(dsh_home: &str) -> Vec<OwnerIssue> {
    let script = debugger::project_root().join("tools/audit-session-owners.js");
    if !script.exists() {
        workspace_log(&format!("归属诊断跳过：找不到 {}", script.display()));
        return Vec::new();
    }
    let out = match std::process::Command::new("node")
        .arg(&script)
        .args(["--root", dsh_home, "--json"])
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            workspace_log(&format!("归属诊断跳过：无法运行 node（{}）", e));
            return Vec::new();
        }
    };
    if !out.status.success() {
        workspace_log(&format!(
            "归属诊断跳过：脚本退出码 {:?}（{}）",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).chars().take(200).collect::<String>()
        ));
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let Some(start) = text.find('{') else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text[start..]) else {
        workspace_log("归属诊断跳过：脚本输出不是合法 JSON");
        return Vec::new();
    };
    let mut issues = Vec::new();
    let mut collect = |arr: &serde_json::Value, kind: OwnerIssueKind| {
        if let Some(list) = arr.as_array() {
            for it in list {
                issues.push(OwnerIssue {
                    kind,
                    session: it.get("session").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    cwd: it.get("cwd").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    in_workspace: {
                        // Dual 条目来自 JS 的 { session, workspaces: [id...] }，没有 inWorkspace；
                        // 把多工作区 id 用逗号拼进来，诊断不丢信息。
                        if let Some(ws) = it.get("workspaces").and_then(|x| x.as_array()) {
                            ws.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(",")
                        } else {
                            it.get("inWorkspace").and_then(|x| x.as_str()).unwrap_or("").to_string()
                        }
                    },
                    should_be: it.get("shouldBe").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    title: it.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                });
            }
        }
    };
    collect(&v["unregistered"], OwnerIssueKind::Unregistered);
    collect(&v["misattributed"], OwnerIssueKind::Misattributed);
    collect(&v["dualOwned"], OwnerIssueKind::Dual);
    if !issues.is_empty() {
        workspace_log(&format!(
            "归属诊断：{} 条异常（未登记/错位/双主）",
            issues.len()
        ));
    }
    issues
}

/// 重建工作区目录（只 mkdir，绝不碰任何数据文件）。返回 (成功数, 失败描述列表)。
pub fn rebuild_workspaces(items: &[BrokenWorkspace], mode: RebuildMode) -> (usize, Vec<String>) {
    let mut ok = 0usize;
    let mut errs: Vec<String> = Vec::new();

    for b in items {
        let target = match mode {
            RebuildMode::Original => std::path::PathBuf::from(&b.path),
            RebuildMode::Portable => debugger::project_root().join("workspaces").join(&b.title),
        };

        // create_dir_all 等价于 mkdir -p：父目录不存在时一并创建
        match std::fs::create_dir_all(&target) {
            Ok(()) => {
                ok += 1;
                workspace_log(&format!("已创建目录：{}", target.display()));
            }
            Err(e) => {
                let msg = format!("{} → {} 失败：{}", b.title, target.display(), e);
                workspace_log(&format!("创建失败：{}", msg));
                errs.push(msg);
            }
        }
    }
    (ok, errs)
}

/// 确保便携布局的容器目录存在（A5-10）。纯 mkdir，零风险。
pub fn ensure_workspaces_dir() {
    let ws_dir = debugger::project_root().join("workspaces");
    if !ws_dir.is_dir() {
        match std::fs::create_dir_all(&ws_dir) {
            Ok(()) => workspace_log(&format!("已创建便携工作区容器：{}", ws_dir.display())),
            Err(e) => workspace_log(&format!("创建 workspaces/ 失败：{}", e)),
        }
    }
}
#[cfg(test)]
mod project_key_tests {
    use super::project_key;

    #[test]
    fn ASCII路径() {
        assert_eq!(project_key("D:\\Resources"), "--D-Resources--");
    }

    #[test]
    fn 家目录() {
        // 末尾的 \ 也变成 -，内核只清开头不清结尾 → "--C-Users-alice---"
        assert_eq!(project_key("C:\\Users\\alice-"), "--C-Users-alice---");
    }

    #[test]
    fn 中文按UTF16编码() {
        // 「通用」= U+901A U+7528 -> ~901A~7528
        assert_eq!(project_key("D:\\通用Workspace"), "--D-~901A~7528Workspace--");
    }

    #[test]
    fn 连续分隔符只留一个() {
        assert_eq!(project_key("C:\\Users\\alice"), "--C-Users-alice--");
    }

    #[test]
    fn 空格转义() {
        // 空格 U+0020 -> ~0020
        assert_eq!(project_key("D:\\DSH R"), "--D-DSH~0020R--");
    }

    #[test]
    fn 空路径返回root() {
        assert_eq!(project_key(""), "--root--");
    }
}