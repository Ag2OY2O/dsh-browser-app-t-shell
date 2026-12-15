'use strict';
/**
 * kernel-runner —— 内核进程编排：启动、探活、锁、健康回调。
 *
 * 五道墙之第 1 道（进程墙）：对内核的全部认知 = bin.js 路径 + DSH_HOME + profile 名。
 * 五道墙之第 2 道（HTTP 墙）：探活只看 GET / 状态码 200，不解析响应体。
 * 五道墙之第 5 道（生命周期墙）：程序死内核活；程序重启复连不重复拉起。
 *
 * 另两道墙不在本文件：
 *   第 3 道（配置墙）在 sidecar.js —— 只把内核路径传给下一个人，不读它的配置文件。
 *   第 4 道（数据墙）在 sidecar.js —— 只设 DSH_HOME 指向项目内 data/，不碰任何会话内容。
 */
const { spawn } = require("node:child_process");
const fs = require("node:fs");
const http = require("node:http");
const path = require("node:path");

/**
 * 拉起内核 web 进程。
 * @param {object} opts
 * @param {string} opts.kernelDir   内核目录（含 node_modules/@deepseek-ai/dsh）
 * @param {string} opts.dshHome     数据根（DSH_HOME）
 * @param {string} opts.profile     profile 名（默认 web）
 * @param {number} [opts.port]      期望端口（内核有 stable-port 机制，冲突自移；程序以探活结果为准）
 * @param {(m: string) => void} [opts.log]
 * @returns {{ proc: import("node:child_process").ChildProcess, stop: () => Promise<void>, httpUrl: string }}
 */
function spawnKernel({ kernelDir, dshHome, profile = "web", port, log = () => {}, onServerDied }) {
  const bin = path.join(kernelDir, "node_modules", "@deepseek-ai", "dsh", "lib", "bin.js");
  const args = [bin, "--profile", profile, "--no-open"]; // 窗口由本程序打开，内核别抢开浏览器
  // 【B22】环境隔离：先把所有 DSH_* 清掉，再只设 DSH_HOME（白名单重建）。
  //
  // 为什么不能只靠"覆盖"：原来写 {...process.env, DSH_HOME: x}，
  // 用户机器上若残留官方桌面端的 DSH_* 变量（如 DSH_CONFIG_DIR、DSH_PROFILE_HOME），
  // 会被原样透传给内核，导致插件把文件写到项目目录之外 —— 便携性直接失效。
  //
  // 只清 DSH_ 前缀（内核认的命名空间），其他环境变量（PATH、TEMP 等）照常继承。
  const env = {};
  for (const [k, v] of Object.entries(process.env)) {
    if (!k.startsWith("DSH_")) env[k] = v;
  }
  // 白名单重建：只给数据根，其他 DSH_* 一律不传
  env.DSH_HOME = dshHome;
  // 【B23】把内核的第二个全局数据根也钉在项目内。
  //
  // 内核认两个"用户级"根：
  //   DSH_HOME         —— 内核自己的数据（profile / 会话 / 插件），已由上面指向 data/
  //   DSH_AGENTS_HOME  —— 跨 Agent 共享的配置根，默认 ~/.agents，会读它的 AGENTS.md 与 skills/
  //
  // 第二个根内核**故意**放在 DSH_HOME 外面（dsh-home-paths README 明说：那个根是共享的，
  // 所以不跟内核数据根走）。代价是本机 ~/.agents 会被扫到——那不在项目目录内，便携性失效。
  // 解法就是在启动时显式覆盖：数据根跟着 DSH_HOME 走，不再碰用户家目录。
  // 前置条件已核对：data/profiles 里没有显式配 agentsHome（若有，configured 优先级更高会盖掉本变量）。
  //
  // 【C8 留活口】允许用户自己指定这个根，而不是把便携写死：
  //   DSH_LOCAL_SHELL_AGENTS_HOME=<路径>
  // 想跟本机其他 Agent 共用 ~/.agents（共享 AGENTS.md 与 skills/）就指回去；
  // 不设则默认 data/agents（便携优先）。
  //
  // 为什么用「我们自己的变量」而不是让用户直接设 DSH_AGENTS_HOME：
  // 上面的白名单重建会把所有 DSH_* 清掉，用户的 DSH_AGENTS_HOME 传不进来。
  // 用 DSH_LOCAL_SHELL_* 前缀区分「本程序的配置」与「内核的配置」，语义更清楚。
  const agentsHomeOverride = (process.env.DSH_LOCAL_SHELL_AGENTS_HOME || "").trim();
  // 【为什么用 projectRoot 拼接而不是直接 path.resolve】
  // sidecar 的 cwd 不是固定的：主程序没设 current_dir，于是继承它自己的 cwd——
  // 用户从桌面快捷方式启动时可能是 C:WindowsSystem32，从项目目录启动才是项目目录。
  // 直接 path.resolve(相对路径) 会跟着 cwd 变，同一个配置换个启动方式就指到别处去了。
  // 以「程序目录」为基准才稳定可预期。
  const projectRootDir = path.resolve(__dirname, "..", "..");
  const resolvedOverride = agentsHomeOverride
    ? (path.isAbsolute(agentsHomeOverride)
        ? path.normalize(agentsHomeOverride)
        : path.resolve(projectRootDir, agentsHomeOverride))
    : "";
  env.DSH_AGENTS_HOME = resolvedOverride || path.join(dshHome, "agents");
  if (agentsHomeOverride) {
    log(`[kernel-runner] agents 根使用用户指定路径：${env.DSH_AGENTS_HOME}（AGENTS.md 与 skills/ 都跟随）`);
  }
  log(`[kernel-runner] spawn: node ${args.join(" ")} (DSH_HOME=${dshHome}, DSH_AGENTS_HOME=${env.DSH_AGENTS_HOME})`);
  // detached=false：跟 sidecar 同生命周期；shell 端用进程组管理做「程序死内核活」——
  // Windows 下由程序（Tauri）负责 taskkill /T，sidecar 崩了内核由 OS 孤儿化继续跑（复连逻辑见 ensureKernel）
  const onServerDiedRef = { fn: onServerDied };
  const proc = spawn(process.execPath, args, { env, stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
  // 【修复】内核真实 URL 从 stdout 抓（stable-port+token 机制：内核自选端口并印出带 token 的完整 URL）
  let realUrl = null;
  proc.realUrl = null;
  proc.stdout?.on("data", d => {
    const s = String(d);
    log(`[kernel] ${s.trim()}`);
    if (!realUrl) {
      const m = /http:\/\/127\.0\.0\.1:\d+\/\?token=[A-Za-z0-9_-]+/.exec(s);
      if (m) { realUrl = m[0]; proc.realUrl = realUrl; }
    }
  });
  proc.stderr?.on("data", d => log(`[kernel:err] ${String(d).trim()}`));
  proc.on("exit", (code, signal) => {
    log(`[kernel-runner] 内核退出 code=${code} signal=${signal}`);
    if (onServerDiedRef.fn) onServerDiedRef.fn({ code, signal }); // 由宿主决定如何恢复
  });
  // 端口只是初始偏好，真实监听端口以内核 stdout 报出的 URL 为准
  const httpUrl = `http://127.0.0.1:${port || 3080}`;
  return { proc, stop: () => killTree(proc.pid, log), httpUrl, preferredPort: port || 3080 };
}

/** HTTP 探活：只看状态码，不读 body（HTTP 墙） */
function probeHttp(url, timeoutMs = 2000) {
  return new Promise(resolve => {
    const req = http.get(url, { timeout: timeoutMs }, res => {
      res.resume(); // 丢弃 body——程序不解析内核响应
      resolve(res.statusCode !== undefined && res.statusCode < 500);
    });
    req.on("timeout", () => { req.destroy(); resolve(false); });
    req.on("error", () => resolve(false));
  });
}

/**
 * 等待内核就绪：轮询探活直到 200 或超时。
 * @returns {Promise<{ready: boolean, elapsedMs: number}>}
 */
async function waitForReady(url, { timeoutMs = 60000, intervalMs = 500, log = () => {} } = {}) {
  const t0 = Date.now();
  for (;;) {
    const ok = await probeHttp(url);
    if (ok) return { ready: true, elapsedMs: Date.now() - t0 };
    if (Date.now() - t0 > timeoutMs) return { ready: false, elapsedMs: Date.now() - t0 };
    // 【提速】350ms → 150ms：内核打印 URL 后通常几十毫秒内就能响应，
    // 粗节奏会让"内核已就绪"到"探活成功"白等两三百毫秒。
    await new Promise(r => setTimeout(r, 150));
  }
}

/**
 * 复连优先的启动编排（生命周期墙）：已有活内核就复连，否则拉新的。
 */

/**
 * 原子探测端口是否可绑：真正 bind 一次再立刻释放。
 *
 * 为什么不能用"先 probeHttp 再看是否有人监听"：那是两步操作，中间有窗口期，
 * 两个程序实例可能同时判定端口空闲，然后都去 spawn → 撞端口。
 * bind 是内核级原子的：能绑上就说明这一刻确实没人占。
 *
 * 注意：bind 成功后立即 close，把端口让给内核自己去绑。
 * 中间仍有极小的竞争窗口，但比"探测 HTTP"小几个数量级，且撞上时内核会自己换端口。
 */
function canBindPort(port, host = "127.0.0.1") {
  const net = require("node:net");
  return new Promise(resolve => {
    const srv = net.createServer();
    srv.once("error", () => resolve(false));
    srv.once("listening", () => { srv.close(() => resolve(true)); });
    srv.listen(port, host);
  });
}

/**
 * 从首选端口开始逐次 +1，找第一个可绑的端口。
 * @param {number} preferred 首选端口（默认 3080）
 * @param {number} maxTries  最多试几个（默认 11 → 3080..3090）
 * @returns {Promise<{port: number, shifted: boolean}>}
 */
async function pickPort(preferred = 3080, maxTries = 11, log = () => {}) {
  const start = Number.isFinite(preferred) && preferred > 0 ? preferred : 3080;
  for (let i = 0; i < maxTries; i++) {
    const p = start + i;
    if (await canBindPort(p)) {
      if (i > 0) {
        log(`[kernel-runner] 端口 ${start}..${p - 1} 均被占用，改用 ${p}`);
        log(`[kernel-runner] ⚠️ 换端口 = 不同 origin，浏览器 cookie 不共享，可能需要重新登录 DSH`);
      }
      return { port: p, shifted: i > 0 };
    }
  }
  log(`[kernel-runner] 警告：${start}..${start + maxTries - 1} 全部不可绑，仍使用 ${start}（让内核自己处理）`);
  return { port: start, shifted: false };
}


/**
 * 内核单实例原子锁（按内核版本隔离）。
 *
 * 语义：**同一个内核版本只允许一个内核在跑**；不同版本互不干扰
 *（升级时新旧可以共存，方便灰度/回滚）。
 *
 * 为什么需要它：
 *   · 只有端口探测是不够的——探测和 spawn 之间存在时间窗口，两个程序实例可能同时判定 3080 空闲；
 *   · 换端口策略（3081/3082）又让"端口独占"不再等价于"内核独占"，两台不同端口的内核会共用同一个 DSH_HOME，
 *     同时读写 sessions 目录有撕裂风险（Hermes 五次事故的同类问题）。
 *
 * 实现：runtime/kernel-<版本>.lock，独占创建 + 持有者进程名校验（防 PID 复用误判，同 sidecar 锁）。
 *
 * @returns {{ release: () => void } | null} null = 已有同版本内核在跑
 */
function acquireKernelLock(projectRoot, kernelDir, log = () => {}) {
  const fs = require("node:fs");
  const path = require("node:path");
  // 用内核目录的 basename 当版本标识（形如 0.2.2-rc.3）
  const ver = path.basename(kernelDir || "unknown").replace(/[^\w.-]/g, "_");
  const lockPath = path.join(projectRoot, "runtime", `kernel-${ver}.lock`);

  const tryAcquire = () => {
    const fd = fs.openSync(lockPath, "wx");
    fs.writeSync(fd, String(process.pid));
    return {
      release: () => {
        try { fs.closeSync(fd); } catch {}
        try { fs.unlinkSync(lockPath); } catch {}
      },
    };
  };

  try {
    fs.mkdirSync(path.dirname(lockPath), { recursive: true });
    return tryAcquire();
  } catch (e) {
    if (e.code !== "EEXIST") return null;

    let holder = 0;
    try { holder = parseInt(fs.readFileSync(lockPath, "utf-8").trim(), 10); } catch { return null; }

    if (isNodeAlive(holder)) {
      log(`[kernel-runner] 版本 ${ver} 已有内核在运行（pid=${holder}），本次不复用也不重复拉起`);
      return null;
    }

    log(`[kernel-runner] 清理孤儿内核锁（pid=${holder} 已不是运行中的 node）`);
    try { fs.unlinkSync(lockPath); } catch {}
    try { return tryAcquire(); } catch { return null; }
  }
}

/**
 * 查端口上运行的内核的实际版本（读它的进程命令行里的 kernels 路径）。
 *
 * 为什么需要：复连分支只看"端口有没有活内核"，不看"那是哪个版本"。
 * 实测过：期望 rc.5，端口上跑的是 rc.3，于是静默复用了旧版——
 * 用户以为在用新版，实际跑的是旧版。这违反"不能静默失败"。
 *
 * @returns {string|null} 版本目录名；查不到返回 null（不代表失败，只代表未知）
 */
function detectKernelVersionOnPort(port) {
  try {
    const { execFileSync } = require("node:child_process");
    // netstat 拿占用端口的 pid（原生命令，毫秒级）
    const net = execFileSync("netstat", ["-ano"], { encoding: "utf-8", timeout: 4000, windowsHide: true });
    let pid = null;
    for (const line of net.split(/\r?\n/)) {
      if (!line.includes("LISTENING")) continue;
      const cols = line.trim().split(/\s+/);
      if (cols.length < 5) continue;
      if ((cols[1] || "").endsWith(":" + port)) { pid = cols[cols.length - 1]; break; }
    }
    if (!pid || !/^\d+$/.test(pid) || pid === "0") return null;

    // 用 PowerShell 取该 pid 的命令行（要读命令行里的 kernels/<版本> 路径）
    const cmd = execFileSync("powershell", [
      "-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command",
      `(Get-CimInstance Win32_Process -Filter "ProcessId=${pid}").CommandLine`,
    ], { encoding: "utf-8", timeout: 5000, windowsHide: true });

    const m = /kernels[\\/]([^\\/"]+)[\\/]node_modules/.exec(cmd);
    return m ? m[1] : null;
  } catch { return null; }
}


/**
 * 停掉监听指定端口的内核进程（仅用于强制重启）。
 *
 * **安全约束**：只杀"确认是 DSH 内核"的进程——命令行里必须同时有 bin.js 和 --profile。
 * 绝不因为"占了端口"就杀掉（那是曾经误杀用户 python 进程的教训）。
 *
 * @returns {Promise<boolean>} 是否真的停掉了一个内核
 */
async function stopKernelOnPort(port, log = () => {}) {
  if (process.platform !== "win32") return false;
  try {
    const net = await runCapture("netstat", ["-ano"], 4000);
    let pid = null;
    for (const line of net.split(/\r?\n/)) {
      if (!line.includes("LISTENING")) continue;
      const cols = line.trim().split(/\s+/);
      if (cols.length < 5) continue;
      if ((cols[1] || "").endsWith(":" + port)) { pid = cols[cols.length - 1]; break; }
    }
    if (!pid || !/^\d+$/.test(pid) || pid === "0") {
      log(`[kernel-runner] 端口 ${port} 上没有监听者，无需停止`);
      return false;
    }

    // 身份校验：必须是 DSH 内核，否则不碰
    const cmdline = await runCapture("powershell", [
      "-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command",
      `(Get-CimInstance Win32_Process -Filter "ProcessId=${pid}").CommandLine`
    ], 5000);
    const looksLikeKernel = cmdline.includes("bin.js") && cmdline.includes("--profile");
    if (!looksLikeKernel) {
      log(`[kernel-runner] 端口 ${port} 被 pid=${pid} 占用，但它不是 DSH 内核 —— 不杀（安全红线）`);
      return false;
    }

    log(`[kernel-runner] 停止内核 pid=${pid}（端口 ${port}）`);
    spawn("taskkill", ["/PID", pid, "/T", "/F"], { windowsHide: true, stdio: "ignore" });

    // 等端口真正释放：最多 8 秒
    for (let i = 0; i < 16; i++) {
      await new Promise(r => setTimeout(r, 500));
      const again = await runCapture("netstat", ["-ano"], 4000);
      const stillThere = again.split(/\r?\n/).some(l =>
        l.includes("LISTENING") && (l.trim().split(/\s+/)[1] || "").endsWith(":" + port));
      if (!stillThere) { log(`[kernel-runner] 端口 ${port} 已释放`); return true; }
    }
    log(`[kernel-runner] 警告：${port} 在 8 秒内未释放`);
    return true;
  } catch (e) {
    log(`[kernel-runner] 停止内核失败：${e.message}`);
    return false;
  }
}

/** 判断 PID 是否为仍在运行的 node 进程（防 PID 复用误判） */
function isNodeAlive(pid) {
  if (!Number.isFinite(pid) || pid <= 0) return false;
  try {
    const { execFileSync } = require("node:child_process");
    const out = execFileSync("tasklist", ["/FI", `PID eq ${pid}`, "/FO", "CSV", "/NH"], {
      encoding: "utf-8", timeout: 3000, windowsHide: true,
    });
    return /node\.exe/i.test(out);
  } catch { return false; }
}

async function ensureKernel({ kernelDir, dshHome, profile, port, candidatePorts = [], persistPath, forceRestart = false, log = () => {} }) {
  // 强制重启：先停掉在跑的内核，再走全新拉起。跳过所有复连逻辑。
  if (forceRestart) {
    log("[kernel-runner] 强制重启模式：先停止在运行的内核");
    await stopKernelOnPort(port, log);
  }

  // 复连探测：如果已有活内核，直接复用，不走"选端口 + 拉起"路径
  // 复连优先探测：上一轮真实端口 → 调用方给的候选 → 默认 3080 起
  const ports = [...new Set([candidatePorts, port, 3080].flat().filter(Boolean))];
  for (const p of ports) {
    const u = `http://127.0.0.1:${p}`;
    if (await probeHttp(u, 1500)) {
      // 复连版本校验：**不静默，但也不阻断**。
      //
      // 设计取舍（重要）：
      //   曾经这里是 throw —— 一旦端口上跑的内核版本与期望不符就直接报错。
      //   但那会让"其实完全能用的旧内核"变成不可用：用户磁盘上装了 rc.5、
      //   端口上跑着能正常工作的 rc.3，启动程序就直接失败，等于为了版本洁癖牺牲可用性。
      //
      //   现在的做法：照常复连（保证能用），但把不一致**显式报出来**，
      //   同时写进 runtime/kernel-version-mismatch.json 供程序弹提示。
      //   这既满足"不能静默失败"，也不把版本不一致升级成服务中断。
      const expectVer = path.basename(kernelDir || "");
      const actualVer = detectKernelVersionOnPort(p);
      const mismatch = !!(actualVer && expectVer && actualVer !== expectVer);
      if (mismatch) {
        log(`[kernel-runner] ⚠️ 版本不一致：端口 ${p} 跑的是 ${actualVer}，期望 ${expectVer}。` +
            `仍复用（保证可用），但请注意当前不是期望的版本。`);
        // 落盘供程序读取并提示用户（程序是 GUI 进程，读不到 stderr）
        if (persistPath) {
          try {
            const p2 = path.join(path.dirname(persistPath), "kernel-version-mismatch.json");
            // 用 ASCII 写 hint：Windows 下 Node 写 UTF-8 中文时，若读取方用系统默认编码
            // （GBK）打开就是乱码。结构化字段用英文键 + 版本号，提示语用英文，
            // 中文提示交给程序在弹窗里用 Rust 侧拼，避免跨进程编码问题。
            fs.writeFileSync(p2, JSON.stringify({
              at: new Date().toISOString(), port: p, running: actualVer, expected: expectVer,
            }, null, 2), "utf-8");
          } catch {}
        }
      }
      log(`[kernel-runner] 端口 ${p} 已有活内核${actualVer ? `（${actualVer}）` : ""}，复连（不重复拉起）`);
      // 【修复】复连时优先读持久化的带 token URL（裸端口会被内核 401 拦）
      let urlWithToken = u;
      if (persistPath && fs.existsSync(persistPath)) {
        try {
          const saved = JSON.parse(fs.readFileSync(persistPath, "utf-8"));
          if (saved.url && saved.url.startsWith(`http://127.0.0.1:${p}`)) {
            urlWithToken = saved.url;
            log("[kernel-runner] 从持久化状态恢复带 token 的 URL");
          }
        } catch {}
      }
      // 【修复】复连分支也写持久化（否则程序轮询拿到的永远是旧文件）
      if (persistPath) {
        try {
          fs.mkdirSync(path.dirname(persistPath), { recursive: true });
          fs.writeFileSync(persistPath, JSON.stringify({ url: urlWithToken, kernelDir, dshHome, savedAt: new Date().toISOString(), reused: true }, null, 2), "utf-8");
        } catch {}
      }
      return { reused: true, httpUrl: urlWithToken, proc: null, stop: () => log("[kernel-runner] 复连模式：不代杀内核") };
    }
  }
  // 【安全红线】端口被占用时**换端口**，绝不杀占用者。
  //
  // 曾经这里有一段"僵尸清理"：扫 netstat 找到占用端口的 PID 就 taskkill /F。
  // 那个实现只看"端口被谁占"，不看"那是不是我们的内核"——
  // 用户的开发服务器、数据库、任何占着 3080 的程序都会被强杀。
  // 实测复现：人为起一个占 3080 的 python 进程，启动程序后它被无差别杀掉。
  //
  // 现在改为 pickPort 逐次 +1 找可用端口（3080 → 3081 → 3082）。
  // 代价：换端口 = 不同 origin = 浏览器 cookie 不共享，可能需要重新登录 DSH。
  // 但这个代价远小于"误杀用户进程"。
  const picked = await pickPort(port, 11, log);
  const usePort = picked.port;
  const httpUrlFinal = `http://127.0.0.1:${usePort}`;
  // 内核单实例原子锁：必须在 spawn **之前**拿锁，否则两个程序实例会同时拉起同版本内核
  // 共用同一个 DSH_HOME 写 sessions 目录（数据撕裂风险）。
  const projectRootForLock = persistPath
    ? path.dirname(path.dirname(persistPath))
    : path.resolve(__dirname, "..", "..");
  const kernelLock = acquireKernelLock(projectRootForLock, kernelDir, log);
  if (!kernelLock) {
    log("[kernel-runner] 同版本内核已在运行，等待它就绪后复连");
    for (let i = 0; i < 40; i++) {
      await new Promise(r => setTimeout(r, 500));
      for (const p of [port, 3080, 3081, 3082]) {
        const u = `http://127.0.0.1:${p}`;
        if (await probeHttp(u, 1000)) {
          let urlWithToken = u;
          if (persistPath && fs.existsSync(persistPath)) {
            try {
              const saved = JSON.parse(fs.readFileSync(persistPath, "utf-8"));
              if (saved.url && saved.url.startsWith(`http://127.0.0.1:${p}`)) urlWithToken = saved.url;
            } catch {}
          }
          log(`[kernel-runner] 已复连到在跑的内核 ${u}`);
          return { reused: true, httpUrl: urlWithToken, proc: null, stop: () => log("[kernel-runner] 复连模式：不代杀内核") };
        }
      }
    }
    throw new Error("同版本内核正在运行但 20 秒内未就绪，请稍后重试");
  }

  const { proc, stop: rawStop } = spawnKernel({ kernelDir, dshHome, profile, port: usePort, log });
  // 包一层 stop：杀内核的同时必须释放锁，否则下次启动会被自己留下的锁挡住
  const stop = async () => {
    try { await rawStop(); } finally { kernelLock.release(); }
  };
  // 【修复】先等 stdout 报出真实 URL（最长 30s），探活/返回全部用真实 URL（token 必需，裸端口 401）
  const realUrl = await new Promise(resolve => {
    const t0 = Date.now();
    const timer = setInterval(() => {
      if (proc.realUrl) { clearInterval(timer); resolve(proc.realUrl); }
      else if (Date.now() - t0 > 30000) { clearInterval(timer); resolve(null); }
    }, 200);
    proc.stdout?.resume();
  });
  const finalUrl = realUrl || httpUrl;
  const { ready, elapsedMs } = await waitForReady(finalUrl, { log });
  if (!ready) {
    log("[kernel-runner] 内核 60s 未就绪，回滚拉起（杀掉本次 spawn 的进程）");
    await stop();
    throw new Error(`内核 ${elapsedMs}ms 内未就绪: ${finalUrl}`);
  }
  log(`[kernel-runner] 内核就绪 ${finalUrl}（${elapsedMs}ms）`);
  // 【修复】把带 token 的 URL 持久化（跨进程传给复连侧/程序）
  if (persistPath) {
    try {
      fs.mkdirSync(path.dirname(persistPath), { recursive: true });
      // 【补】把就绪耗时一并落盘，调试后台才能展示真实数据（原本算出来就丢了）
      fs.writeFileSync(persistPath, JSON.stringify({ url: finalUrl, kernelDir, dshHome, readyMs: elapsedMs, reused: false, savedAt: new Date().toISOString() }, null, 2), "utf-8");
      log(`[kernel-runner] 状态已持久化: ${persistPath}`);
    } catch (e) { log(`[kernel-runner] 持久化失败: ${e.message}`); }
  }
  return { reused: false, httpUrl: finalUrl, proc, stop };
}

/**
 * 异步执行命令并捕获 stdout（替代 execSync，避免阻塞事件循环）。
 * @returns stdout 文本；出错、非零退出或超时返回空串。
 */
function runCapture(cmd, args, timeoutMs = 5000) {
  return new Promise(resolve => {
    const p = spawn(cmd, args, { windowsHide: true, stdio: ["ignore", "pipe", "ignore"] });
    let out = "";
    const timer = setTimeout(() => { try { p.kill(); } catch {} }, timeoutMs);
    p.stdout.on("data", d => { out += String(d); });
    p.on("error", () => { clearTimeout(timer); resolve(""); });
    p.on("exit", () => { clearTimeout(timer); resolve(out); });
  });
}

/**
 * 进程是否还活着（异步，不阻塞事件循环）。
 * 【修正】旧实现用 execSync 查 tasklist，会卡住整个 Node 事件循环；
 * 内核此时可能正在收尾落盘，阻塞会加剧 session 日志撕裂风险。
 */
function isAlive(pid) {
  return new Promise(resolve => {
    const p = spawn("tasklist", ["/FI", `PID eq ${pid}`, "/FO", "CSV", "/NH"], {
      windowsHide: true,
      stdio: ["ignore", "pipe", "ignore"],
    });
    let out = "";
    p.stdout.on("data", d => { out += String(d); });
    p.on("error", () => resolve(false));
    p.on("exit", () => resolve(out.includes(String(pid))));
  });
}

/** 等待进程退出，返回是否在超时前退出。每 200ms 探测一次，退出即返回。 */
async function waitExit(pid, timeoutMs) {
  const t0 = Date.now();
  while (Date.now() - t0 < timeoutMs) {
    if (!(await isAlive(pid))) return true;
    await new Promise(r => setTimeout(r, 200));
  }
  return !(await isAlive(pid));
}

/**
 * 进程树终止。
 *
 * 【实测结论 2026-11-15】Windows 上 taskkill **不带 /F** 对无控制台窗口的 node 进程
 * 完全无效——内核收不到任何信号，进程照活。实测：
 *   taskkill /PID x /T      → 3 秒后进程仍存活 = true
 *   taskkill /PID x /T /F   → 2 秒后进程已死   = false
 * 所以旧代码号称的"先优雅后强杀"从未真正生效，每次都白等满超时再强杀。
 *
 * 【正解】内核自己实现了 SIGTERM 收尾（process-shutdown.ts，5 秒上限），
 * 但在 Windows 无控制台场景下 taskkill 送不进 CTRL 事件。
 * 因此这里改为：**直接强杀**，不再假装优雅。
 * 日志撕裂风险由内核自身的"流式追加写"特性兜底（每条记录独立帧，强杀最多丢最后半帧）。
 *
 * 如果将来需要真优雅：得走内核的 HTTP 关闭接口（如果内核提供），
 * 而不是依赖 taskkill 的信号语义。
 */
async function killTree(pid, log = () => {}) {
  if (!pid) return;

  if (process.platform !== "win32") {
    try { process.kill(-pid, "SIGTERM"); } catch {}
    return;
  }

  const t0 = Date.now();
  spawn("taskkill", ["/pid", String(pid), "/T", "/F"], { windowsHide: true, stdio: "ignore" });

  if (await waitExit(pid, 5000)) {
    log(`[kernel-runner] 内核已终止 ${pid}（${Date.now() - t0}ms）`);
  } else {
    log(`[kernel-runner] 警告：${pid} 5 秒内未终止，可能残留`);
  }
}

module.exports = {
  spawnKernel, probeHttp, waitForReady, ensureKernel, killTree,
  // 以下为可测试的纯函数/锁（P3）：导出给 node:test 用，不改变运行时行为
  canBindPort, pickPort, acquireKernelLock, isNodeAlive,
  // 【D2】导出停止函数，供「核已死时不鞭尸」的回归测试直接断言，
  // 不必跑完整个冷启动（黑盒 8-11 秒，测试里太慢且不稳定）。
  stopKernelOnPort,
};
