#!/usr/bin/env node
// The To Do / Grocery lists live behind a narrow internal/todo service; core
// keeps route/SSE adaptation only. 2.0.1 retired Microsoft To Do sync: the
// service may not contact Microsoft and only deletes the legacy token file.
import assert from "node:assert/strict";
import {existsSync,readFileSync,readdirSync} from "node:fs";
import {resolve} from "node:path";

const root=resolve(process.argv[2]||".");
const read=relative=>readFileSync(resolve(root,relative),"utf8");
const lines=source=>source.split("\n").length;
const main=read("cmd/dashboard-control-server/main.go");
const facade=read("cmd/dashboard-control-server/todo_facade.go");
const service=read("internal/todo/service.go");
const store=read("internal/todo/todo_store.go");
const sync=read("internal/todo/todo_sync.go");
const migration=read("internal/todo/todo_migration.go");
const retire=read("internal/todo/todo_retire_microsoft.go");
const grocery=read("internal/todo/todo_grocery_memory.go");
const http=read("cmd/dashboard-control-server/todo_http.go");
const tasks=read("cmd/dashboard-control-server/todo_http_tasks.go");

for(const [name,source] of [["service",service],["store",store],["sync",sync],["migration",migration],["retire",retire],["grocery",grocery],["facade",facade]]){
  assert.ok(lines(source)<=400,`${name} must remain below the Go navigability limit`);
}
assert.match(main,/todopkg "github\.com\/DashDashGoApp\/Dash-Go\/app\/internal\/todo"/,"core must construct the bounded To Do service");
assert.match(main,/todoInitMu[\s\S]*todo\s+\*todopkg\.Service[\s\S]*todoStreamMu[\s\S]*todoStreams/,"core may retain only lazy service and SSE adapter state");
assert.doesNotMatch(main,/todoListLocksMu|todoArchiveMu/,"core must not retain service-local To Do synchronization state");
assert.match(facade,/todopkg\.New\(todopkg\.ServiceConfig/,"facade must construct internal/todo from narrow callbacks");
assert.match(facade,/LoadSettings:\s+a\.loadSettings[\s\S]*PeoplePayload:\s+a\.householdPeoplePayload[\s\S]*Emit:\s+a\.todoEmit/,"service configuration must pass narrow settings, People, and event seams");
assert.doesNotMatch(service,/github\.com\/DashDashGoApp\/Dash-Go\/app\/cmd|package main/,"internal/todo may not import core");
assert.match(store,/func \(a \*Service\) readTodoListsIndex/,"local list/cache persistence must be service-owned");
assert.match(grocery,/func \(a \*Service\) addTodoGroceryMemoryItem/,"Grocery Memory mutations must be service-owned");
assert.match(tasks,/a\.upsertTodoTask|a\.patchTodoTask|a\.deleteTodoTask/,"task HTTP adapter must retain current facade contracts");

// 2.0.1: Microsoft To Do sync is gone from the server.
const todoDir=resolve(root,"internal/todo");
for(const name of readdirSync(todoDir).filter(n=>n.endsWith(".go")&&!n.endsWith("_test.go"))){
  const source=read("internal/todo/"+name);
  assert.doesNotMatch(source,/graph\.microsoft\.com|login\.microsoftonline\.com|net\/http"/,`${name} may not contact Microsoft`);
}
for(const retired of ["todo_auth.go","todo_graph_client.go","todo_inbound.go","todo_manual_sync.go"]){
  assert.ok(!existsSync(resolve(todoDir,retired)),`${retired} must stay removed`);
}
assert.doesNotMatch(http,/auth\/start|\/api\/todo\/source|\/api\/todo\/migrate|\/api\/todo\/sync|unlink/,"retired Microsoft routes must stay removed");
assert.match(retire,/func \(a \*Service\) RetireMicrosoftSync\(\)/,"leftover Microsoft state must be retired by the service");
assert.match(main,/a\.retireTodoMicrosoftSync\(\)/,"server start must retire leftover Microsoft state");
console.log("PASS: internal/todo owns local Lists and Grocery Memory; Microsoft To Do sync is retired and never contacted");
