#!/usr/bin/env node
// 2.0.0: Dashboard Control's Device status must name the display runtime the launcher
// recorded (native Rust kiosk vs the Surf/WebKit fallback) instead of implying a
// browser is always on the glass. Source-contract check only: no browser needed.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import {fileURLToPath} from "node:url";

const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),"..");
const read=rel=>fs.readFileSync(path.join(root,rel),"utf8");

const status=read("ui/js/control-status-health.js");
const kiosk=read("internal/platform/kiosk.go");
const systemGo=read("internal/platform/system.go");

// The row exists, reads the server's label, and never hard-codes a runtime guess.
assert.match(status,/\["Display",st\.kioskLabel/,"Device status must show the recorded display runtime");
assert.match(status,/st\.kioskFallback\?"warn"/,"a native-kiosk fallback must be shown as a warning, not a healthy web device");

// The server derives that label from the launcher's own record, and exposes it to the
// console payload the JS reads.
assert.match(kiosk,/kiosk-runtime-status\.json/,"the display label must come from the launcher's runtime record");
assert.match(kiosk,/func KioskDisplayLabel\(/,"the label must have one implementation");
assert.match(kiosk,/"kioskLabel":\s+KioskDisplayLabel\(k\)/,"the console payload must carry the display label");
assert.match(systemGo,/s\.KioskStatusForConsole\(\)/,"the device status payload must include the display runtime");

// The three states an owner can see, in plain English.
for(const label of ["Native kiosk","Web kiosk (surf)","Web kiosk (native kiosk fell back)","Not recorded yet"]){
  assert.ok(kiosk.includes(`"${label}"`),`missing display wording: ${label}`);
}

console.log("PASS: Dashboard Control shows which kiosk runtime is on the glass (native, web, or the native-kiosk fallback) from the launcher's own record.");
