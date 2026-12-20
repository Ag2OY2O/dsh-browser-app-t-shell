# 发布流程

> **语言 / Language**：简体中文 | [English](RELEASE_PROCESS.en.md)

按当前仓库中的脚本记录发版步骤（详见脚本内注释）。

## 1. 更新版本号

版本真相源是 `src/tauri/Cargo.toml` 的 `[package] version`，其他位置由脚本同步：

```bash
node tools/bump-version.js <版本号>     # 例如 x.y.z 或 x.y.z-rcN
```

同步的位置：`src/tauri/Cargo.toml`、`src/updater/Cargo.toml`、`npm/package.json`（含 `dshShell.releaseTag`）、
`manifest.json`（若存在）、`CHANGELOG.md` 的未发布段。`tauri.conf.json` 不写 version（Tauri 2 读 Cargo.toml）。

## 2. 构建

```bash
cd src/tauri && cargo build --release        # 主程序
cd ../updater && cargo build --release       # 更新器
```

## 3. 打包

```bash
node tools/package-release.js --tag v<版本>
```

脚本生成 `dist/dsh-shell-<版本>.zip` 及安装包相关产物；发布前请看脚本参数说明。

## 4. 发布到 GitHub Releases

按脚本输出提示上传资产，并附上 `SHA256SUMS` 供下载后校验。

## 5. npm（可选）

```bash
node tools/publish-npm.js --tag v<版本> --dry    # 先干跑
node tools/publish-npm.js --tag v<版本>          # 发布
```

npm 包只随 GitHub Release 上确认过的版本发布；`npm/package.json` 的 `dshShell.releaseTag` 指向该 release。
