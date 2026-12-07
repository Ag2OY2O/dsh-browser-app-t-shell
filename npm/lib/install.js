"use strict";
/**
 * 下载并执行 GitHub Releases 里的安装程序。
 *
 * 版本来源：package.json 的 dshShell.releaseTag（发布脚本写入），
 * 不使用 releases/latest —— 那样拿到的是"最新"而非"我们认为的稳定版"。
 *
 * 【为什么不自己拼文件名】
 *   GitHub 上传资产时会把文件名里的空格转成点号：
 *     本地 "DSH Browser App Shell_0.1.0_x64-setup.exe"
 *     远端 "DSH.Browser.App.Shell_0.1.0_x64-setup.exe"
 *   自己拼容易拼错（实测踩过：拼成连字符版，404）。
 *   所以改为查 API 拿真实资产名，再拼下载地址。
 */
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const https = require("node:https");
const { spawn } = require("node:child_process");

const OWNER = "Ag2OY2O";
const REPO = "dsh-browser-app-t-shell";

function getJson(url, redirects) {
  redirects = redirects || 0;
  return new Promise((resolve, reject) => {
    if (redirects > 5) return reject(new Error("重定向次数过多"));
    const opts = {
      headers: {
        "User-Agent": "dsh-browser-app-t-shell-npm",
        Accept: "application/vnd.github+json",
      },
    };
    https
      .get(url, opts, (res) => {
        if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
          res.resume();
          return resolve(getJson(res.headers.location, redirects + 1));
        }
        if (res.statusCode !== 200) {
          res.resume();
          return reject(new Error("查询失败 HTTP " + res.statusCode + "：" + url));
        }
        let body = "";
        res.setEncoding("utf8");
        res.on("data", (c) => (body += c));
        res.on("end", () => {
          try { resolve(JSON.parse(body)); } catch (e) { reject(e); }
        });
      })
      .on("error", reject);
  });
}

/** 查 Release 里真正的 .exe 资产名（不猜文件名）。 */
async function findAssetName(tag) {
  const api =
    "https://api.github.com/repos/" + OWNER + "/" + REPO + "/releases/tags/" + tag;
  const rel = await getJson(api);
  const assets = rel.assets || [];
  const exe = assets.find((a) => /\.exe$/i.test(a.name));
  if (!exe) {
    throw new Error(
      "Release " + tag + " 里没有 .exe 资产。现有：" +
        (assets.map((a) => a.name).join(", ") || "(空)")
    );
  }
  return exe.name;
}

function download(url, dest, redirects) {
  redirects = redirects || 0;
  return new Promise((resolve, reject) => {
    if (redirects > 5) return reject(new Error("重定向次数过多"));
    https
      .get(url, { headers: { "User-Agent": "dsh-browser-app-t-shell-npm" } }, (res) => {
        if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
          res.resume();
          return resolve(download(res.headers.location, dest, redirects + 1));
        }
        if (res.statusCode !== 200) {
          res.resume();
          return reject(new Error("下载失败 HTTP " + res.statusCode + "：" + url));
        }
        const total = Number(res.headers["content-length"] || 0);
        let done = 0;
        let lastPct = -1;
        const out = fs.createWriteStream(dest);
        res.on("data", (c) => {
          done += c.length;
          if (total > 0) {
            const pct = Math.floor((done / total) * 100);
            if (pct !== lastPct && pct % 10 === 0) {
              lastPct = pct;
              process.stderr.write("\r下载中 " + pct + "%");
            }
          }
        });
        res.pipe(out);
        out.on("finish", () => {
          if (total > 0) process.stderr.write("\r下载完成    \n");
          out.close(() => resolve(dest));
        });
        out.on("error", reject);
      })
      .on("error", reject);
  });
}

async function install(opts) {
  const tag = opts.tag;
  if (process.platform !== "win32") {
    throw new Error("本项目仅支持 Windows（当前平台：" + process.platform + "）");
  }

  console.error("正在查询 Release（" + tag + "）…");
  const assetName = await findAssetName(tag);
  const url =
    "https://github.com/" + OWNER + "/" + REPO +
    "/releases/download/" + tag + "/" + encodeURIComponent(assetName);

  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "dsh-shell-"));
  const file = path.join(dir, "setup.exe");

  console.error("正在下载安装程序…");
  console.error("  " + url);
  await download(url, file);

  const stat = fs.statSync(file);
  if (stat.size < 1024 * 1024) {
    throw new Error("下载的文件过小（" + stat.size + " 字节），可能不是有效安装包");
  }

  // 【强制校验】下载后拉 SHA256SUMS 比对哈希。
  // 只查大小防不住伪造：Release 被替换时大小可能相近。
  // 拿不到校验和就拒绝安装（宁可失败不可被投毒）。
  console.error("正在校验 SHA256…");
  const expected = await fetchExpectedSha(tag, assetName);
  const actual = sha256OfFile(file);
  if (actual.toLowerCase() !== expected.toLowerCase()) {
    throw new Error("哈希校验失败：期望 " + expected + "，实际 " + actual + "。拒绝安装。");
  }
  console.error("  SHA256 校验通过");

  console.error("启动安装程序…");
  return new Promise((resolve, reject) => {
    const p = spawn(file, [], { stdio: "inherit", detached: false });
    p.on("exit", (code) => {
      try { fs.rmSync(dir, { recursive: true, force: true }); } catch (e) {}
      resolve(code || 0);
    });
    p.on("error", (e) => {
      try { fs.rmSync(dir, { recursive: true, force: true }); } catch (e2) {}
      reject(e);
    });
  });
}

module.exports = { install, findAssetName };
// 从 Release 的 SHA256SUMS 里取指定文件的哈希。拿不到就 throw。
async function fetchExpectedSha(tag, filename) {
  const url = "https://github.com/" + OWNER + "/" + REPO +
    "/releases/download/" + tag + "/SHA256SUMS";
  const res = await fetchText(url);
  for (const line of res.split(/\r?\n/)) {
    const m = line.trim().split(/\s+/);
    if (m.length >= 2 && m[1] === filename) return m[0];
  }
  throw new Error("SHA256SUMS 里没有 " + filename + " 的哈希");
}

function fetchText(url) {
  return new Promise((resolve, reject) => {
    const mod = url.startsWith("https") ? require("node:https") : require("node:http");
    const req = mod.get(url, { headers: { "User-Agent": "dsh-install" } }, (res) => {
      if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
        return fetchText(res.headers.location).then(resolve, reject);
      }
      if (res.statusCode !== 200) { reject(new Error("HTTP " + res.statusCode)); return; }
      let d = "";
      res.on("data", (c) => (d += c));
      res.on("end", () => resolve(d));
    });
    req.on("error", reject);
  });
}

function sha256OfFile(file) {
  const crypto = require("node:crypto");
  return crypto.createHash("sha256").update(fs.readFileSync(file)).digest("hex");
}