#!/usr/bin/env node
/**
 * Repair llm/retry policy-chain semantics in a DSH session log — offline edition.
 *
 * The loader's Session.retry() rules require, within a chain keyed by
 * (turn, step, provider, policyKey): attempts running 1,2,3,... in order and
 * one retryId holding for the whole chain, with every `llm/retry-started`
 * pairing a scheduled (retryId, attempt). DSH's auto-retry writer minted a
 * fresh retryId per attempt and sometimes lost the attempt-1 row, so the log
 * loads as:
 *   SessionFormatError: llm/retry skips its policy attempt sequence
 *   SessionFormatError: llm/retry must keep one retryId per policy chain
 *
 * This script needs NO running host: it decompresses the concatenated zstd
 * frames itself and reuses the plugin's own pure functions (`__internals` of
 * lib/index.js) so the offline and in-host repairs share one implementation.
 * Field-level only: attempts renumber to 1..N, retryId unifies on the chain's
 * first row, the paired started row follows — no row dropped, seq untouched.
 *
 * Usage:
 *   node repair-retry-semantics.mjs --file <session.jsonl.zstd>            # dry run
 *   node repair-retry-semantics.mjs --file <session.jsonl.zstd> --apply    # write
 *
 * Options:
 *   --file <path>       session log to repair (required)
 *   --apply             actually rewrite the file (default: dry run, nothing written)
 *   --backup-dir <dir>  where the pre-repair copy goes (default: <cwd>/.session-backups/<id>-<ts>)
 *   --json              print the machine-readable report as JSON
 *
 * Exit codes: 0 = ok (dry run: repairable; apply: repaired+verified), 1 = refused/failed.
 */

import {
  copyFileSync, closeSync, fsyncSync, mkdirSync, openSync, readFileSync, renameSync, statSync, writeFileSync,
} from 'node:fs'
import { randomBytes } from 'node:crypto'
import { join, resolve, basename, dirname } from 'node:path'
import { pathToFileURL } from 'node:url'
import { zstdDecompressSync, zstdCompressSync } from 'node:zlib'

/* ------------------------------------------------------------------ args --- */

function parseArgs(argv) {
  const out = { apply: false, json: false, file: undefined, backupDir: undefined }
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i]
    if (arg === '--apply') out.apply = true
    else if (arg === '--json') out.json = true
    else if (arg === '--file') out.file = argv[++i]
    else if (arg === '--backup-dir') out.backupDir = argv[++i]
    else if (arg === '--help' || arg === '-h') {
      console.log(readFileSync(new URL(import.meta.url)).toString().split('*/')[0])
      process.exit(0)
    } else throw new Error(`unknown argument: ${arg}`)
  }
  if (out.file === undefined) throw new Error('--file <session.jsonl.zstd> is required')
  return out
}

const args = parseArgs(process.argv.slice(2))
const logPath = resolve(args.file)

const fail = (message) => { console.error(`\n[refused] ${message}`); process.exit(1) }

/* -------------------------------------- the plugin's shared pure functions --- */

// 【本项目改动】vendor 后的目录布局是 <vendor>/session-log-repair/{*.mjs, lib/index.js}，
// 原插件里是 skill/scripts/ → ../../lib/，这里对应改成同级的 ./lib/。
const plugin = await import(new URL('./lib/index.js', import.meta.url).href)
const { parseLog, planRepair, buildContent, verifyDense, planRetrySemantics, verifyRetrySemantics } = plugin.__internals

/**
 * Offline stand-in for the host row expander: single-event rows are the event
 * itself, explicit events[] batches expand (the only shapes a full-library
 * survey found, 17,837/17,837). Anything else is refused — never guessed —
 * and the verify pass gates every output before it can reach the disk.
 */
function decodeStorageRecordStub(parsed) {
  if (Array.isArray(parsed?.events)) return parsed.events
  if (parsed !== null && typeof parsed === 'object' && typeof parsed.type === 'string') return [parsed]
  throw new Error(`unrecognized storage row shape (${JSON.stringify(parsed).slice(0, 80)}); refusing to guess`)
}

/* ------------------------------------------------- frame scan + decode --- */

const MAGIC = Buffer.from('28b52ffd', 'hex')

/** Split concatenated zstd frames; a boundary is accepted only when it decompresses. */
function decompressAll(buf) {
  const parts = []
  let i = 0
  while (i < buf.length) {
    let j = buf.indexOf(MAGIC, i + 4)
    let ok = false
    while (j !== -1) {
      try { parts.push(zstdDecompressSync(buf.subarray(i, j))); ok = true; break } catch { /* fake magic */ }
      j = buf.indexOf(MAGIC, j + 4)
    }
    if (!ok) {
      try { parts.push(zstdDecompressSync(buf.subarray(i))) } catch (cause) {
        fail(`cannot decompress the final frame: ${cause.message}`)
      }
      break
    }
    i = j
  }
  return Buffer.concat(parts)
}

/* --------------------------------------------------------------- plan --- */

const original = readFileSync(logPath)
const content = decompressAll(original).toString('utf8')

let plan
try {
  const { header, rows } = parseLog(content, decodeStorageRecordStub)
  const seqPlan = planRepair(rows)
  const retryPlan = planRetrySemantics(seqPlan.kept, decodeStorageRecordStub)
  const beforeError = verifyRetrySemantics(content, decodeStorageRecordStub)
  const built = buildContent(header, seqPlan.kept.map(row => retryPlan.apply(row)))
  const verified = verifyDense(built, decodeStorageRecordStub)
  const afterError = verifyRetrySemantics(built, decodeStorageRecordStub)
  if (afterError !== undefined) throw new Error(`repaired log would not verify: ${afterError}`)
  plan = { seqPlan, retryPlan, beforeError, built, eventsAfter: verified.events }
} catch (cause) {
  fail(cause.message)
}
const { seqPlan, retryPlan, beforeError, built, eventsAfter } = plan

if (retryPlan.changes.length === 0 && seqPlan.clean) {
  console.log(`[clean] ${logPath}: no seq collision and llm/retry chains are consistent`)
  process.exit(0)
}

const report = {
  file: logPath,
  originalError: beforeError ?? undefined,
  seqDropped: seqPlan.dropped.length,
  retryChainsFixed: retryPlan.chainCount,
  fieldEdits: retryPlan.changes.length,
  edits: retryPlan.changes,
  applied: false,
  backup: undefined,
}

if (!args.json) {
  console.log(`file            ${logPath}`)
  console.log(`first violation ${beforeError ?? '(none — seq repair only)'}`)
  console.log(`field edits     ${report.fieldEdits} across ${report.retryChainsFixed} chain(s)`)
  for (const change of retryPlan.changes) {
    console.log(`  line ${String(change.fileLine).padStart(5)} ${change.type} ${change.field}: `
      + `${JSON.stringify(change.from)} -> ${JSON.stringify(change.to)}`)
  }
  if (seqPlan.dropped.length > 0) {
    console.log(`seq collision   ${seqPlan.dropped.length} row(s) dropped by the surviving-chain rule`)
  }
}

/* --------------------------------------------------------------- apply --- */

if (!args.apply) {
  if (args.json) console.log(JSON.stringify(report, null, 2))
  console.log('\n[dry run] nothing written. Re-run with --apply to repair.')
  process.exit(0)
}

const sessionId = basename(dirname(logPath))
const backupDir = resolve(args.backupDir ?? join(process.cwd(), '.session-backups', `${sessionId}-${Date.now()}`))
mkdirSync(backupDir, { recursive: true })
const backupPath = join(backupDir, basename(logPath))
copyFileSync(logPath, backupPath)

const before = statSync(logPath)
if (before.size !== original.length) fail('log changed while planning (size mismatch); aborting')

// Re-frame like the backend: header line in frame 1, the rest in frame 2.
const headerEnd = built.indexOf('\n')
const bytes = logPath.endsWith('.zstd')
  ? Buffer.concat([
    zstdCompressSync(Buffer.from(built.slice(0, headerEnd + 1), 'utf8')),
    zstdCompressSync(Buffer.from(built.slice(headerEnd + 1), 'utf8')),
  ])
  : Buffer.from(built, 'utf8')

const temp = `${logPath}.${randomBytes(6).toString('hex')}.tmp`
const fd = openSync(temp, 'wx', 0o600)
try { writeFileSync(fd, bytes); fsyncSync(fd) } finally { closeSync(fd) }
renameSync(temp, logPath)

const after = readFileSync(logPath)
if (!after.equals(bytes)) fail('published bytes do not match the verified output')
// Final gate on what actually landed on disk.
try {
  const finalContent = decompressAll(after).toString('utf8')
  verifyDense(finalContent, decodeStorageRecordStub)
  const finalError = verifyRetrySemantics(finalContent, decodeStorageRecordStub)
  if (finalError !== undefined) throw new Error(finalError)
} catch (cause) { fail(`published file fails verification: ${cause.message}`) }

report.applied = true
report.backup = backupPath
report.eventsAfter = eventsAfter
if (args.json) console.log(JSON.stringify(report, null, 2))
else {
  console.log(`\n[repaired] ${logPath}`)
  console.log(`backup         ${backupPath}`)
  console.log(`field edits    ${report.fieldEdits}, events ${eventsAfter}`)
  console.log('reload the session in DSH; history should load normally.')
}
process.exit(0)
