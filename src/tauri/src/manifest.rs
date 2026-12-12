//! 发布契约（manifest.json）—— B03。
//!
//! 【为什么存在】
//!   install.exe 要装对版本的 Node，得知道内核要求；要知道内核要求，得先有内核。
//!   这是个循环依赖。解法：把「当前装了什么、要求什么」写进一个契约文件，
//!   安装器/更新器读它，而不是去猜。
//!
//! 【放在哪】
//!   程序目录/manifest.json（与 exe 同级）。
//!   读不到时回退到内置兜底值 —— 至少能报「未知版本」，不崩溃。
//!
//! 【谁写】
//!   - 打包时：写入 program.version / releaseTag / executables
//!   - 首次运行或更新内核后：写入 kernel.*
//!
//! 【谁读】
//!   - update.exe：判断是否需要更新、要替换哪些文件
//!   - 主程序：校验 Node 版本（已有 check_node_version_for_kernel 走内核 package.json，
//!     这里提供的是「上次装的是哪个内核」的记录）

use std::path::{Path, PathBuf};

/// 契约版本。结构变更时递增，旧版读取器可据此拒绝。
pub const CONTRACT_VERSION: u32 = 1;

/// 内置兜底：manifest.json 丢失时用。
/// 版本号写 "unknown" 而不是猜一个 —— 宁可说不知道，也不给错信息。
const FALLBACK_PROGRAM_VERSION: &str = "unknown";
const FALLBACK_RELEASE_TAG: &str = "unknown";

#[derive(Debug, Clone)]
pub struct Manifest {
    pub contract_version: u32,
    pub program_version: String,
    pub release_tag: String,
    pub kernel_package: String,
    pub kernel_version: String,
    pub kernel_engines_node: String,
    pub executables: Vec<String>,
    /// 是否来自真实文件（false = 用了内置兜底）
    pub from_file: bool,
}

impl Manifest {
    /// 内置兜底值。
    pub fn fallback() -> Self {
        Self {
            contract_version: CONTRACT_VERSION,
            program_version: FALLBACK_PROGRAM_VERSION.to_string(),
            release_tag: FALLBACK_RELEASE_TAG.to_string(),
            kernel_package: "@deepseek-ai/dsh".to_string(),
            kernel_version: String::new(),
            kernel_engines_node: String::new(),
            executables: vec![
                "dsh-local-shell.exe".to_string(),
                "install.exe".to_string(),
                "update.exe".to_string(),
                "uninstall.exe".to_string(),
            ],
            from_file: false,
        }
    }

    /// manifest.json 的路径（程序目录下）。
    pub fn path() -> PathBuf {
        crate::debugger::project_root().join("manifest.json")
    }

    /// 读取。文件不存在/格式错误/版本不兼容 → 返回兜底值并记日志（不静默）。
    pub fn load() -> Self {
        let p = Self::path();
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) => {
                crate::debugger::log_line(&format!(
                    "[manifest] 读不到 {}（{}），使用内置兜底值",
                    p.display(),
                    e
                ));
                return Self::fallback();
            }
        };
        let v: serde_json::Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                crate::debugger::log_line(&format!(
                    "[manifest] {} 不是合法 JSON（{}），使用内置兜底值",
                    p.display(),
                    e
                ));
                return Self::fallback();
            }
        };

        let cv = v["contractVersion"].as_u64().unwrap_or(0) as u32;
        if cv != CONTRACT_VERSION {
            crate::debugger::log_line(&format!(
                "[manifest] 契约版本不兼容（文件 {} / 期望 {}），使用内置兜底值",
                cv, CONTRACT_VERSION
            ));
            return Self::fallback();
        }

        let mut m = Self::fallback();
        m.from_file = true;
        m.contract_version = cv;
        if let Some(s) = v["program"]["version"].as_str() { m.program_version = s.to_string(); }
        if let Some(s) = v["program"]["releaseTag"].as_str() { m.release_tag = s.to_string(); }
        if let Some(s) = v["kernel"]["package"].as_str() { m.kernel_package = s.to_string(); }
        if let Some(s) = v["kernel"]["version"].as_str() { m.kernel_version = s.to_string(); }
        if let Some(s) = v["kernel"]["enginesNode"].as_str() { m.kernel_engines_node = s.to_string(); }
        if let Some(arr) = v["executables"].as_array() {
            let list: Vec<String> = arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect();
            if !list.is_empty() { m.executables = list; }
        }
        m
    }

    /// 序列化成 JSON 文本（供写入）。
    pub fn to_json(&self) -> String {
        // 注意：这里只加一次引号。之前 exes 加了一次、format! 里又加一次，
        // 结果写出 ""dsh-local-shell.exe"" 这种非法 JSON（实测踩到）。
        let exes: Vec<String> = self.executables.iter().map(|s| format!("\"{}\"", s)).collect();
        format!(
            concat!(
                "{{\n",
                "  \"contractVersion\": {},\n",
                "  \"program\": {{\n",
                "    \"version\": \"{}\",\n",
                "    \"releaseTag\": \"{}\"\n",
                "  }},\n",
                "  \"kernel\": {{\n",
                "    \"package\": \"{}\",\n",
                "    \"version\": \"{}\",\n",
                "    \"enginesNode\": \"{}\"\n",
                "  }},\n",
                "  \"executables\": [{}]\n",
                "}}\n"
            ),
            self.contract_version,
            self.program_version,
            self.release_tag,
            self.kernel_package,
            self.kernel_version,
            self.kernel_engines_node,
            exes.join(", ")
        )
    }

    /// 原子写入：先写临时文件再 rename，避免写一半断电留下坏文件。
    pub fn save(&self) -> Result<PathBuf, String> {
        let p = Self::path();
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, self.to_json())
            .map_err(|e| format!("写临时文件失败 {}：{}", tmp.display(), e))?;
        std::fs::rename(&tmp, &p).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("替换 manifest 失败 {}：{}", p.display(), e)
        })?;
        Ok(p)
    }

    /// 从内核目录读 engines.node 并更新本契约（首次运行/更新内核后调用）。
    pub fn update_kernel_from(&mut self, kernel_dir: &Path) -> Result<(), String> {
        let pkg = kernel_dir.join("node_modules/@deepseek-ai/dsh/package.json");
        let text = std::fs::read_to_string(&pkg)
            .map_err(|e| format!("读不到内核 package.json {}：{}", pkg.display(), e))?;
        let v: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| format!("内核 package.json 不是合法 JSON：{}", e))?;
        if let Some(s) = v["version"].as_str() { self.kernel_version = s.to_string(); }
        if let Some(s) = v["engines"]["node"].as_str() { self.kernel_engines_node = s.to_string(); }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 兜底值可用() {
        let m = Manifest::fallback();
        assert_eq!(m.contract_version, CONTRACT_VERSION);
        assert_eq!(m.program_version, "unknown");
        assert!(!m.from_file);
        assert_eq!(m.executables.len(), 4);
    }

    #[test]
    fn 序列化是合法JSON() {
        let m = Manifest::fallback();
        let json = m.to_json();
        let v: serde_json::Value = serde_json::from_str(&json).expect("必须是合法 JSON");
        assert_eq!(v["contractVersion"], CONTRACT_VERSION);
    }

    #[test]
    fn executables数组格式正确() {
        // 回归测试：曾经引号被加两次，写出 ""dsh-local-shell.exe"" 这种非法 JSON
        let m = Manifest::fallback();
        let v: serde_json::Value = serde_json::from_str(&m.to_json()).unwrap();
        let arr = v["executables"].as_array().expect("必须是数组");
        assert_eq!(arr.len(), 4);
        assert_eq!(arr[0].as_str(), Some("dsh-local-shell.exe"));
    }

    #[test]
    fn 序列化再解析能还原() {
        let mut m = Manifest::fallback();
        m.program_version = "1.2.3".to_string();
        m.release_tag = "v1.2.3".to_string();
        m.kernel_version = "0.2.2-rc.5".to_string();
        m.kernel_engines_node = ">=24.9.0".to_string();

        let v: serde_json::Value = serde_json::from_str(&m.to_json()).unwrap();
        assert_eq!(v["program"]["version"], "1.2.3");
        assert_eq!(v["program"]["releaseTag"], "v1.2.3");
        assert_eq!(v["kernel"]["version"], "0.2.2-rc.5");
        assert_eq!(v["kernel"]["enginesNode"], ">=24.9.0");
    }
}