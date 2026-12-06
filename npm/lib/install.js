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