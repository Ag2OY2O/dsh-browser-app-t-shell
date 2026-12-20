# 测试

> **语言 / Language**：简体中文 | [English](TESTING.en.md)

## 运行

```powershell
# Rust：单元 + 集成
cd src/tauri
cargo test

# Node：编排逻辑单元测试
node --test src/shell/__tests__/*.test.js
```

## 覆盖范围

| 测试 | 位置 | 说明 |
|---|---|---|
| Rust 单元 + 集成 | `src/tauri/src/*.rs` 内 `#[cfg(test)]`、`src/tauri/tests/` | 项目路径编码、版本比较、并行锁等 |
| Node 单元 | `src/shell/__tests__/kernel-runner.test.js` | 端口选择、探活、状态文件读取等 |

CI（`.github/workflows/ci.yml`）会跑构建、Rust 测试、Node 脚本语法检查与单元测试。
