'use strict';
// 【P3】kernel-runner / sidecar 的关键逻辑测试。
//
// 只测「决定行为对不对」的纯逻辑与锁语义，不去真的拉起内核——
// 那需要完整内核环境，属于集成测试，不是这一层该管的。
//
// 跑法：node --test src/shell/__tests__/

const test = require('node:test');
const assert = require('node:assert');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const kr = require('../kernel-runner.js');
const sc = require('../sidecar.js');

// 每个用例用一个独立临时目录，避免互相污染、也不碰真实的 runtime/
function tmpRoot() {
  return fs.mkdtempSync(path.join(os.tmpdir(), 'dsh-test-'));
}

// ---------- 数据根解析 ----------

test('resolveDataRoot: 环境变量优先于便携目录', () => {
  const r = sc.resolveDataRoot({ DSH_LOCAL_SHELL_DATA_ROOT: 'D:\\custom\\data' });
  assert.strictEqual(r.source, 'env');
  assert.strictEqual(r.dir, 'D:\\custom\\data');
});

test('resolveDataRoot: 没有环境变量时回落到项目内 data/', () => {
  const r = sc.resolveDataRoot({});
  assert.strictEqual(r.source, 'portable');
  assert.ok(r.dir.endsWith(path.join('data')), '应落在 data 目录: ' + r.dir);
});

test('resolveDataRoot: 空白环境变量视为未设置（不能被空串带偏）', () => {
  const r = sc.resolveDataRoot({ DSH_LOCAL_SHELL_DATA_ROOT: '   ' });
  assert.strictEqual(r.source, 'portable');
});

// ---------- 平台兜底目录 ----------

test('platformFallback: Windows 走 LOCALAPPDATA', () => {
  const r = sc.platformFallback({ LOCALAPPDATA: 'C:\\Users\\x\\AppData\\Local' });
  if (process.platform === 'win32') {
    assert.ok(r && r.includes('dsh-local-shell'), '应含 dsh-local-shell: ' + r);
  }
});

test('platformFallback: 什么都拿不到时返回 null（不编路径）', () => {
  const r = sc.platformFallback({});
  if (process.platform === 'win32') assert.strictEqual(r, null);
});

// ---------- sidecar 单实例锁 ----------

test('acquireSidecarLock: 第一次能拿到，第二次拿不到（同进程）', () => {
  const root = tmpRoot();
  const a = sc.acquireSidecarLock(root);
  assert.ok(a, '第一次应拿到锁');
  const b = sc.acquireSidecarLock(root);
  assert.strictEqual(b, null, '第二次应拿不到（锁文件已存在）');
  a.release();
  fs.rmSync(root, { recursive: true, force: true });
});

test('acquireSidecarLock: 释放后可以重新拿到', () => {
  const root = tmpRoot();
  const a = sc.acquireSidecarLock(root);
  assert.ok(a);
  a.release();
  const b = sc.acquireSidecarLock(root);
  assert.ok(b, '释放后应能重新拿到');
  b.release();
  fs.rmSync(root, { recursive: true, force: true });
});

test('acquireSidecarLock: 锁文件里写的是当前 pid', () => {
  const root = tmpRoot();
  const a = sc.acquireSidecarLock(root);
  assert.ok(a);
  const txt = fs.readFileSync(path.join(root, 'runtime', 'sidecar.lock'), 'utf-8').trim();
  assert.strictEqual(txt, String(process.pid));
  a.release();
  fs.rmSync(root, { recursive: true, force: true });
});

test('acquireSidecarLock: 死进程留下的锁会被清理并接管', () => {
  const root = tmpRoot();
  fs.mkdirSync(path.join(root, 'runtime'), { recursive: true });
  // 写一个几乎不可能存在的 pid（且不是 node 进程）
  fs.writeFileSync(path.join(root, 'runtime', 'sidecar.lock'), '999999', 'utf-8');
  const a = sc.acquireSidecarLock(root);
  assert.ok(a, '孤儿锁应被清理后接管');
  a.release();
  fs.rmSync(root, { recursive: true, force: true });
});

// ---------- 内核版本锁 ----------

test('acquireKernelLock: 同版本互斥', () => {
  const root = tmpRoot();
  const kd = path.join(root, 'kernels', '0.2.2-rc.5');
  const a = kr.acquireKernelLock(root, kd);
  assert.ok(a, '第一次应拿到');
  const b = kr.acquireKernelLock(root, kd);
  assert.strictEqual(b, null, '同版本第二次应拿不到');
  a.release();
  fs.rmSync(root, { recursive: true, force: true });
});

test('acquireKernelLock: 不同版本互不干扰（可同时持有）', () => {
  const root = tmpRoot();
  const a = kr.acquireKernelLock(root, path.join(root, 'kernels', '0.2.2-rc.5'));
  const b = kr.acquireKernelLock(root, path.join(root, 'kernels', '0.2.2-rc.3'));
  assert.ok(a, 'rc.5 应拿到');
  assert.ok(b, 'rc.3 应拿到（不同版本不互斥）');
  a.release(); b.release();
  fs.rmSync(root, { recursive: true, force: true });
});

test('acquireKernelLock: 锁文件名带版本号', () => {
  const root = tmpRoot();
  const a = kr.acquireKernelLock(root, path.join(root, 'kernels', '0.2.2-rc.5'));
  assert.ok(a);
  const files = fs.readdirSync(path.join(root, 'runtime'));
  assert.ok(files.some(f => f === 'kernel-0.2.2-rc.5.lock'), '应生成版本化锁文件，实际: ' + files.join(','));
  a.release();
  fs.rmSync(root, { recursive: true, force: true });
});

test('acquireKernelLock: 释放后能重新拿到', () => {
  const root = tmpRoot();
  const kd = path.join(root, 'kernels', '0.2.2-rc.5');
  const a = kr.acquireKernelLock(root, kd);
  a.release();
  const b = kr.acquireKernelLock(root, kd);
  assert.ok(b, '释放后应能重新拿到');
  b.release();
  fs.rmSync(root, { recursive: true, force: true });
});

test('acquireKernelLock: 版本名里的非法字符被替换（不会拼出怪路径）', () => {
  const root = tmpRoot();
  const a = kr.acquireKernelLock(root, path.join(root, 'kernels', 'weird/name:with*chars'));
  assert.ok(a);
  const files = fs.readdirSync(path.join(root, 'runtime'));
  assert.ok(files.length === 1, '应只有一个锁文件');
  assert.ok(!files[0].includes('/'), '文件名不能含斜杠: ' + files[0]);
  a.release();
  fs.rmSync(root, { recursive: true, force: true });
});

// ---------- 端口选择 ----------

test('pickPort: 首选端口空闲时直接用', async () => {
  // 用一个高位端口，避开真实 3080（可能真在跑内核）
  const { port } = await kr.pickPort(45123, 3);
  assert.strictEqual(port, 45123);
});

test('pickPort: 端口被占用时向后顺延', async () => {
  const net = require('node:net');
  const srv = net.createServer();
  await new Promise(r => srv.listen(45130, '127.0.0.1', r));
  try {
    const { port, shifted } = await kr.pickPort(45130, 3);
    assert.strictEqual(shifted, true, '应发生顺延');
    assert.ok(port > 45130 && port <= 45132, '应落在 45131..45132，实际 ' + port);
  } finally {
    await new Promise(r => srv.close(r));
  }
});

test('pickPort: 非法首选值回落到 3080', async () => {
  const { port } = await kr.pickPort(NaN, 1);
  assert.ok(port >= 3080, '非法值应回落到 3080 起，实际 ' + port);
});

// ---------- 探活 ----------

test('probeHttp: 无服务时返回 false（不抛错）', async () => {
  const ok = await kr.probeHttp('http://127.0.0.1:45199', 800);
  assert.strictEqual(ok, false);
});

test('probeHttp: 服务返回 200 时判活', async () => {
  const http = require('node:http');
  const srv = http.createServer((req, res) => { res.writeHead(200); res.end('ok'); });
  await new Promise(r => srv.listen(45198, '127.0.0.1', r));
  try {
    assert.strictEqual(await kr.probeHttp('http://127.0.0.1:45198', 2000), true);
  } finally {
    await new Promise(r => srv.close(r));
  }
});

test('probeHttp: 5xx 视为不健康（返回 false）', async () => {
  const http = require('node:http');
  const srv = http.createServer((req, res) => { res.writeHead(503); res.end('down'); });
  await new Promise(r => srv.listen(45197, '127.0.0.1', r));
  try {
    assert.strictEqual(await kr.probeHttp('http://127.0.0.1:45197', 2000), false);
  } finally {
    await new Promise(r => srv.close(r));
  }
});

test('probeHttp: 4xx 仍视为活着（内核鉴权要求 token，401 是正常的）', async () => {
  const http = require('node:http');
  const srv = http.createServer((req, res) => { res.writeHead(401); res.end('no'); });
  await new Promise(r => srv.listen(45196, '127.0.0.1', r));
  try {
    assert.strictEqual(await kr.probeHttp('http://127.0.0.1:45196', 2000), true);
  } finally {
    await new Promise(r => srv.close(r));
  }
});

// ---------- 复连状态文件 ----------

test('findOwnRunningInstance: 没有状态文件时返回 null', () => {
  const root = tmpRoot();
  assert.strictEqual(sc.findOwnRunningInstance(root), null);
  fs.rmSync(root, { recursive: true, force: true });
});

test('findOwnRunningInstance: 能从状态文件读出端口', () => {
  const root = tmpRoot();
  fs.mkdirSync(path.join(root, 'runtime'), { recursive: true });
  fs.writeFileSync(path.join(root, 'runtime', 'shell-state.json'),
    JSON.stringify({ url: 'http://127.0.0.1:3099/?token=abc' }), 'utf-8');
  const r = sc.findOwnRunningInstance(root);
  assert.ok(r, '应读到状态');
  assert.strictEqual(r.port, 3099);
  fs.rmSync(root, { recursive: true, force: true });
});

test('findOwnRunningInstance: 损坏的状态文件返回 null（不抛）', () => {
  const root = tmpRoot();
  fs.mkdirSync(path.join(root, 'runtime'), { recursive: true });
  fs.writeFileSync(path.join(root, 'runtime', 'shell-state.json'), '{not json', 'utf-8');
  assert.strictEqual(sc.findOwnRunningInstance(root), null);
  fs.rmSync(root, { recursive: true, force: true });
});

test('findOwnRunningInstance: url 里没有合法端口时返回 null', () => {
  const root = tmpRoot();
  fs.mkdirSync(path.join(root, 'runtime'), { recursive: true });
  fs.writeFileSync(path.join(root, 'runtime', 'shell-state.json'),
    JSON.stringify({ url: 'http://127.0.0.1:0/' }), 'utf-8');
  assert.strictEqual(sc.findOwnRunningInstance(root), null, '端口 0 应判无效');
  fs.rmSync(root, { recursive: true, force: true });
});
