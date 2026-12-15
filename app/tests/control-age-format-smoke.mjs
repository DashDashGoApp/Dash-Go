#!/usr/bin/env node
// FX96 item 11 — the WEB runtime's age strings. 1.5.26's `ago(t)` (control-status-health.js:1)
// subtracted its argument straight from `Date.now()`: the Go server stamps `events.cache.json`'s
// `generatedAt` in SECONDS (`time.Now().Unix()`), so the Calendars card printed `Cache 20756d ago`,
// and a stamp ahead of the clock printed a NEGATIVE age (`-10776m` in the pinned captures).
// This smoke pins the one formatter: same shapes as the native `age_label`, normalised epoch,
// floored delta — and that every call site in the console routes through it.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import {fileURLToPath} from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = rel => fs.readFileSync(path.join(root, rel), "utf8");
const src = read("ui/js/control-status-health.js");
const health = read("ui/js/display-health.js");

// The two helpers `ago` composes with, exactly as display-health.js declares them.
const fmtAgeSrc = (health.match(/function fmtAge\(ms\)\{[\s\S]*?\n\}/) || [])[0];
const normSrc = (health.match(/function normalizeEpochMs\(raw\)\{[\s\S]*?\n\}/) || [])[0];
const agoSrc = (src.match(/function ago\(t\)\{[\s\S]*?\n\}/) || [])[0];
assert.ok(fmtAgeSrc && normSrc, "display-health.js must still declare fmtAge + normalizeEpochMs");
assert.ok(agoSrc, "control-status-health.js must still declare one ago(t)");

const NOW = 1_797_000_000_000;
const realNow = Date.now;
Date.now = () => NOW;
const ago = new Function(`${fmtAgeSrc}\n${normSrc}\n${agoSrc}\nreturn ago;`)();
// `paste(ms)` = a stamp `ms` in the PAST (the shape every call site passes).
const paste = (ms) => ago(NOW - ms);

assert.equal(ago(0), "never", "an absent stamp is `never`");
assert.equal(paste(0), "just now", "a stamp AT the clock is `just now`");
assert.equal(paste(59_999), "just now");
assert.equal(paste(60_000), "1m ago");
assert.equal(paste(60 * 60_000), "1h ago");
assert.equal(paste(48 * 3_600_000), "2d ago");
// The epoch mismatch: a SECONDS stamp 5 minutes old is 5m, not 20756d.
assert.equal(ago(NOW / 1000 - 300), "5m ago", "a seconds stamp must be normalised to ms");
// The sign error: a stamp ahead of the clock can never paint a negative count.
for (const ahead of [1, 60_000, 10_776 * 60_000, 365 * 86_400_000]) {
  const s = paste(-ahead);
  assert.ok(!s.includes("-"), `a future stamp printed a negative age: ${s}`);
  assert.equal(s, "just now");
}
// ONE shape everywhere.
for (const d of [0, 1, 59_000, 60_000, 3_600_000, 200 * 3_600_000]) {
  const s = paste(d);
  assert.ok(s === "never" || s === "just now" || /^\d+[mhd] ago$/.test(s), `"${s}" is not the console's shape`);
}
Date.now = realNow;

// The console's rows use it, and nothing re-derives a bare age beside it.
assert.match(src, /\["Page running",ago\(BOOT_TS\)\]/, "PAGE RUNNING must use the one formatter");
assert.ok(!/fmtAge\(now-BOOT_TS\)/.test(src), "the bare PAGE RUNNING age must be gone");
const healthAges = (src.match(/fmtAge\(/g) || []).length;
assert.equal(healthAges, 1, `only ago() may call fmtAge inside the console's age paths (found ${healthAges})`);
console.log("PASS: Control's age strings are one formatter — never negative, one epoch, one shape.");
