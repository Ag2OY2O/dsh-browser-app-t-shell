'use strict';
/**
 * health-watch —— 内核「卡死但不退出」的取证器
 *
 * 【为什么存在】
 *   内核只在进程崩溃退出时留下痕迹。卡死但不退出（会话空转、端口不通、
 *   服务 pending）时**完全静默**，程序这边只看到"窗口还在但点不动"。
 *   本模块补的就是这个盲区：定期探活，异常时落现场快照。
 *
 * 【借鉴】
 *   逻辑移植自本机计划任务 dsh-health-sampler.mjs（v2）。它的 v1→v2 教训：
 *     · v1 每 tick 用 PowerShell 查进程，单次 1788ms，采样本体成了负担
 *     · v2 改 Node 原生 http 探活（10ms，快 180 倍），进程指标只在异常时查
 *     · 间隔 15s → 60s（异常检测不需要 15 秒粒度）
 *   本模块照搬 v2 的三条结论。
 *
 * 【设计约束】
 *   1. 只读：不重启、不杀进程、不改任何状态。取证器不是修理工。
 *   2. 异常才取证：平时只探活，不产生任何文件写入。
 *   3. 连续失败才判定：单次失败可能是瞬时抖动，连续 3 次才落快照。
 *   4. 日志按天滚动 + 保留 14 天，不无限膨胀。
 */
const fs = require("node:fs");
const path = require("node:path");
const http = require("node:http");
const { execFile } = require("node:child_process");

const INTERVAL_MS = 60 * 1000;      // 60 秒（v1 的 15 秒是浪费）
const FAIL_THRESHOLD = 3;           // 连续 3 次失败才判定异常
const LOG_RETENTION_DAYS = 14;
const MAX_LOG_BYTES = 2 * 1024 * 1024;

/**
 * 启动健康监视。
 * @param {object} opts
 * @param {string} opts.url        内核地址（含 token）
 * @param {string} opts.runtimeDir runtime 目录（日志与取证落这里）
 * @param {(m:string)=>void} [opts.log]
 * @returns {{ stop: () => void }}
 */
function startHealthWatch({ url, runtimeDir, log = () => {}, intervalMs = INTERVAL_MS, failThreshold = FAIL_THRESHOLD, notifyEvery = 10 }) {
  const logFile = path.join(runtimeDir, "health.log");
  const forensicsDir = path.join(runtimeDir, "forensics");
  let consecutiveFails = 0;
  let timer = null;
  let stopped = false;

  // 【A14-1】时间戳用 [unix秒]，与 runtime/debugger.log 保持同一格式。
  // 原因：调试后台的日志页按 "[<unix秒>]" 解析并过滤「本次启动之前」的记录；
  // 若这里用可读时间格式，解析失败 → 全部保留 → 过滤对 health.log 失效。
  function stamp() {
    return String(Math.floor(Date.now() / 1000));
  }

  /** 人类可读时间，仅供取证文件用（日志行用 unix 秒） */
  function readable() {
    return new Date().toISOString().replace("T", " ").slice(0, 19);
  }

  function writeLog(line) {
    try {
      fs.mkdirSync(runtimeDir, { recursive: true });
      fs.appendFileSync(logFile, "[" + stamp() + "] " + line + "\n", "utf8");
      trimLog();
    } catch {}
  }

  function trimLog() {
    try {
      const st = fs.statSync(logFile);
      if (st.size <= MAX_LOG_BYTES) return;
      const raw = fs.readFileSync(logFile, "utf8");
      const keep = raw.slice(-Math.floor(MAX_LOG_BYTES / 2));
      fs.writeFileSync(logFile, keep, "utf8");
    } catch {}
  }

  /** 清理超过保留期的取证文件 */
  function pruneForensics() {
    try {
      const cutoff = Date.now() - LOG_RETENTION_DAYS * 86400000;
      for (const name of fs.readdirSync(forensicsDir)) {
        const p = path.join(forensicsDir, name);
        try {
          if (fs.statSync(p).mtimeMs < cutoff) fs.unlinkSync(p);
        } catch {}
      }
    } catch {}
  }

  /** 探活：只看状态码，不读 body（HTTP 墙） */
  function probe() {
    return new Promise(resolve => {
      const req = http.get(url, { timeout: 3000 }, res => {
        res.resume();
        resolve({ ok: res.statusCode !== undefined && res.statusCode < 500, code: res.statusCode });
      });
      req.on("timeout", () => { req.destroy(); resolve({ ok: false, code: "timeout" }); });
      req.on("error", e => resolve({ ok: false, code: e.code || "error" }));
    });
  }

  /** 异常取证：只在判定异常时调用，用 tasklist 而非 PowerShell（322ms vs 1788ms） */
  function captureForensics(reason) {
    try {
      fs.mkdirSync(forensicsDir, { recursive: true });
      pruneForensics();
      const name = "forensics-" + new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19) + ".txt";
      const file = path.join(forensicsDir, name);
      const lines = [];
      lines.push("=== 内核健康异常取证 ===");
      lines.push("时间: " + readable());
      lines.push("原因: " + reason);
      lines.push("地址: " + url.replace(/token=[^&]+/, "token=***"));
      lines.push("");

      // 用 PowerShell 输出 UTF-8，避免 tasklist 的 GBK 中文表头在取证文件里变乱码
      const psCmd = "Get-Process node -ErrorAction SilentlyContinue | " +
        "Select-Object Id,ProcessName,@{n='MB';e={[math]::Round($_.WorkingSet64/1MB,1)}},StartTime | " +
        "Format-Table -AutoSize | Out-String -Width 200";
      execFile("powershell.exe", ["-NoProfile", "-Command", psCmd], { timeout: 8000, encoding: "utf8" }, (err, stdout) => {
        if (!err && stdout) {
          lines.push("--- node 进程 ---");
          lines.push(stdout.trim());
          lines.push("");
        }
        try {
          fs.writeFileSync(file, lines.join("\n"), "utf8");
          writeLog("已落取证: " + name);
          log("[health] 异常取证已写入 " + name);
        } catch {}
      });
    } catch (e) {
      writeLog("取证失败: " + (e && e.message));
    }
  }

  async function tick() {
    if (stopped) return;
    const r = await probe();
    if (r.ok) {
      if (consecutiveFails > 0) {
        writeLog("恢复正常（此前连续失败 " + consecutiveFails + " 次）");
        log("[health] 内核恢复正常");
      }
      consecutiveFails = 0;
    } else {
      consecutiveFails++;
      // 达到阈值后不再逐次刷日志，避免长时间卡死时把日志写爆
      if (consecutiveFails <= failThreshold) {
        writeLog("探活失败 " + consecutiveFails + "/" + failThreshold + " code=" + r.code);
      }
      // 只在恰好达到阈值时取证一次；之后持续失败不重复落文件
      if (consecutiveFails === failThreshold) {
        captureForensics("连续 " + failThreshold + " 次探活失败，最后 code=" + r.code);
      }
      // 【A14-3】阈值之后每 notifyEvery 次补一行，让人看得出「卡了多久」。
      // 为什么不是每次都写：持续卡死时每分钟一行会把日志写爆。
      if (consecutiveFails > failThreshold && (consecutiveFails - failThreshold) % notifyEvery === 0) {
        const mins = Math.round(((consecutiveFails - failThreshold) * intervalMs) / 60000);
        writeLog("仍异常，已持续约 " + mins + " 分钟（累计失败 " + consecutiveFails + " 次）");
      }
    }
  }

  writeLog("健康监视启动，间隔 " + (intervalMs / 1000) + "s，阈值 " + failThreshold + " 次");
  timer = setInterval(tick, intervalMs);
  if (timer.unref) timer.unref();   // 不阻止进程退出

  return {
    stop() {
      stopped = true;
      if (timer) clearInterval(timer);
      writeLog("健康监视停止");
    }
  };
}

/**
 * 【A14-2】单次探活：供调试后台「立即体检」按钮调用。
 * 不启动定时器、不落取证文件，只回报当前状态。
 * @param {string} url 内核地址
 * @returns {Promise<{ok:boolean, code:number|string, ms:number}>}
 */
function probeOnce(url) {
  const http = require("node:http");
  const t0 = Date.now();
  return new Promise(resolve => {
    const req = http.get(url, { timeout: 3000 }, res => {
      res.resume();
      resolve({ ok: res.statusCode !== undefined && res.statusCode < 500, code: res.statusCode, ms: Date.now() - t0 });
    });
    req.on("timeout", () => { req.destroy(); resolve({ ok: false, code: "timeout", ms: Date.now() - t0 }); });
    req.on("error", e => resolve({ ok: false, code: e.code || "error", ms: Date.now() - t0 }));
  });
}

module.exports = { startHealthWatch, probeOnce };

// CLI 入口：node health-watch.js --probe <url>  → 输出一行 JSON
if (require.main === module) {
  const argv = process.argv.slice(2);
  const pi = argv.indexOf("--probe");
  if (pi >= 0 && argv[pi + 1]) {
    probeOnce(argv[pi + 1]).then(r => {
      console.log(JSON.stringify(r));
      process.exit(r.ok ? 0 : 1);
    });
  } else {
    console.error("用法: node health-watch.js --probe <url>");
    process.exit(2);
  }
}
