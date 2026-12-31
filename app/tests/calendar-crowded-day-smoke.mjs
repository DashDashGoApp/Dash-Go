// A crowded calendar day shortens event titles before it hides events. The four
// numeric cases are the ones kiosk/src/layout/calendar/cal_autofit.rs asserts,
// so the browser and native displays cannot choose differently.
import assert from "node:assert/strict";
import fs from "node:fs";
import vm from "node:vm";

const source=fs.readFileSync("ui/js/calendar-layout-finish.js","utf8");
const css=fs.readFileSync("ui/css/dashboard/calendar.css","utf8");
let narrow=false;
const context=vm.createContext({console,CALENDAR_AUTOFIT_CANDIDATE_CAP:16,matchMedia:()=>({matches:narrow})});
vm.runInContext(source,context);

function node(classes,extra={}){
  const set=new Set(classes);
  return {dataset:{},style:{},children:[],...extra,classList:{contains:c=>set.has(c),add:(...c)=>c.forEach(x=>set.add(x)),
    remove:(...c)=>c.forEach(x=>set.delete(x)),toggle:(c,on)=>{on?set.add(c):set.delete(c);}}};
}
function chip(full,one,{group=false,timed=false}={}){
  const e=node(group?["ev","appcalgroup"]:["ev"],{children:timed?[node(["t"])]:[]});
  Object.defineProperty(e,"offsetHeight",{get:()=>e.classList.contains("autofit-hidden")?0:e.classList.contains("autofit-oneline")?one:full});
  return e;
}
function fit(available,chips){
  const more=node(["more"],{offsetHeight:25});more.dataset.moreRow="1";
  const list=node(["evlist"],{children:[...chips,more],clientHeight:available});
  Object.assign(list.dataset,{totalEvents:String(chips.length),cap:"16"});
  const run=()=>{context.fitDayEventList(list,3);
    return {vis:chips.map(e=>!e.classList.contains("autofit-hidden")),heights:chips.map(e=>e.offsetHeight),more:more.classList.contains("autofit-hidden")?"":more.textContent};};
  const first=run();
  assert.deepEqual(run(),first,"a second pass over a fitted list must not change it");
  return first;
}
const day=(...o)=>[50,28,50,50].map((h,i)=>chip(h,28,o[i]));
assert.deepEqual(fit(187,day()),{vis:[true,true,true,true],heights:[50,28,50,50],more:""},"a day with room keeps its two-line titles");
assert.deepEqual(fit(170,day()),{vis:[true,true,true,true],heights:[50,28,50,28],more:""},"only as many titles as needed are cut, last first");
assert.deepEqual(fit(121,day()),{vis:[true,true,true,true],heights:[28,28,28,28],more:""},"every event shows when one-line titles fit");
assert.deepEqual(fit(120,day()),{vis:[true,true,true,false],heights:[28,28,28,0],more:"+1 more"},"+1 more is allowed");

// Rows without a spare title line are never marked.
const fixed=[chip(50,28,{group:true}),chip(50,28)];
assert.deepEqual(fit(90,fixed).heights,[50,28],"a group row cannot shrink");
narrow=true;
assert.deepEqual(fit(80,[chip(42,16,{timed:true}),chip(46,26)]).heights,[42,26],"below 1500px a timed row keeps its title line");
assert.match(css,/\.ev\.autofit-oneline\{-webkit-line-clamp:1;\}/);
assert.ok(css.indexOf(".ev.autofit-oneline{")>css.indexOf("-webkit-line-clamp:2"),"the one-line rule must follow the two-line rule");
console.log("PASS: crowded calendar days shorten titles before hiding events, with +1 more allowed");
