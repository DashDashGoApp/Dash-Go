// 04-calendar-03d-seasonal-decor.js — static calendar decoration placement.
// Art lives in focused source modules. This runtime only selects a reviewed set
// and places static decals in eligible current-month calendar cells: empty days,
// plus event days whose visible content leaves the decal corner clear (FX107 —
// events win: a chip or "+N more" row reaching the zone hides the decal).
const SEASONAL_DECOR_SVGS=Object.freeze({
  ...SEASONAL_DECOR_SEASONS,
  ...SEASONAL_DECOR_SEASONAL,
  ...SEASONAL_DECOR_OBSERVANCES
});
const THEME_DECOR_MAP=Object.freeze({
  christmas:'christmas', halloween:'halloween', thanksgiving:'thanksgiving',
  winter:'winter', spring:'spring', autumn:'autumn', summer:'summer',
  valentine:'valentine', stpatricks:'stpatricks', easter:'easter', newyear:'newyear',
  america:'america', pride:'pride', mardigras:'mardigras', lunar:'lunar',
  oktoberfest:'oktoberfest', earthday:'earthday', cincodemayo:'cincodemayo',
  juneteenth:'juneteenth', muertos:'muertos', memorialday:'memorialday',
  laborday:'laborday', veterans:'veterans', mothersday:'mothersday',
  fathersday:'fathersday', hanukkah:'hanukkah', kwanzaa:'kwanzaa'
});
const SEASONAL_DECOR_DENSITY=Object.freeze({subtle:4,standard:2});
let _SEASONAL_DECOR_SIGNATURE='';
let _SEASONAL_DECOR_RECONCILE=0;

function seasonalDecorKind(){
  const theme=String(CURRENT_THEME||document.documentElement.getAttribute('data-theme')||'').toLowerCase();
  return THEME_DECOR_MAP[theme]||'';
}
function seasonalDecorMode(){
  const settings=typeof dashboardRuntimeSettings==='function'?dashboardRuntimeSettings():null;
  return (settings&&settings.seasonalDecor)||CONFIG.seasonalDecor||'off';
}
function seasonalDecorEnabledForCurrentTheme(){
  const kind=seasonalDecorKind();
  return seasonalDecorMode()!=='off' && Array.isArray(SEASONAL_DECOR_SVGS[kind]) && SEASONAL_DECOR_SVGS[kind].length===8;
}
function seasonalDecorSignature(){
  return seasonalDecorEnabledForCurrentTheme()?`${seasonalDecorMode()}:${seasonalDecorKind()}`:'off';
}
function clearSeasonalDecor(){
  const root=document.querySelector('#calscroll');
  if(!root) return false;
  root.querySelectorAll('.seasonal-decor').forEach(node=>node.remove());
  _SEASONAL_DECOR_SIGNATURE='off';
  return true;
}
function seasonalDecorHash(value){
  let hash=5381;
  for(let index=0;index<value.length;index++) hash=((hash*33)^value.charCodeAt(index))|0;
  return hash>>>0;
}
function seasonalDecorRotationOffset(kind,length,now){
  if(!length) return 0;
  const date=now instanceof Date?now:new Date();
  const monthId=date.getFullYear()*12+date.getMonth();
  return (seasonalDecorHash(kind)+monthId)%length;
}
function seasonalDecorCompact(){
  const rootEl=document.documentElement;
  const profile=rootEl&&typeof rootEl.matches==='function'&&rootEl.matches('html[data-profile="lite"],html[data-profile="zero2"],html[data-profile="low"],html[data-profile="low-power"],html.profile-lite');
  const narrow=typeof matchMedia==='function'&&matchMedia('(max-width:760px)').matches;
  return !!(profile||narrow);
}
function seasonalDecorCells(root){
  const mode=seasonalDecorMode();
  const compact=seasonalDecorCompact();
  // control-visual-style.css:12-33 — the decal box the placement must respect.
  const size=compact?34:(mode==='subtle'?36:44);
  const insetB=compact?6:8;
  return [...root.querySelectorAll('.daycell')].filter(cell=>{
    if(cell.classList.contains('today')||cell.classList.contains('other')) return false;
    if(cell.dataset.cellLanes&&+cell.dataset.cellLanes>0) return false;
    const eventList=cell.querySelector('.evlist');
    if(!eventList) return false;
    const nodes=eventList.querySelectorAll('.ev:not(.autofit-hidden),.more:not(.autofit-hidden)');
    if(!nodes.length) return true;
    // FX107 owner rule: calendar.css pins the evlist bottom:4px of the cell padding box, so
    // the decal zone top in viewport coords is evlist bottom + 4 - insetB - size. Any visible
    // chip or "+N more" row reaching it hides the decal — events win.
    const zoneTop=eventList.getBoundingClientRect().bottom+4-insetB-size;
    let bottom=-Infinity;
    for(const node of nodes){
      const r=node.getBoundingClientRect();
      if(r.height>0&&r.bottom>bottom) bottom=r.bottom;
    }
    return bottom<=zoneTop;
  });
}
function applySeasonalDecor(){
  const root=document.querySelector('#calscroll');
  if(!root) return false;
  const signature=seasonalDecorSignature();
  clearSeasonalDecor();
  if(signature==='off') return true;
  const kind=seasonalDecorKind();
  const svgs=SEASONAL_DECOR_SVGS[kind];
  const cells=seasonalDecorCells(root);
  if(!cells.length){_SEASONAL_DECOR_SIGNATURE=signature;return true;}
  const mode=seasonalDecorMode();
  const density=SEASONAL_DECOR_DENSITY[mode]||0;
  const count=density?Math.min(Math.ceil(cells.length/density),cells.length):0;
  const rotation=seasonalDecorRotationOffset(kind,svgs.length,new Date());
  const used=new Set();
  for(let index=0;index<count;index++){
    let cellIndex=Math.round((index+1)*cells.length/(count+1))-1;
    cellIndex=Math.max(0,Math.min(cells.length-1,cellIndex));
    while(used.has(cellIndex)&&cellIndex<cells.length-1) cellIndex++;
    used.add(cellIndex);
    const decal=el('div',`seasonal-decor decor-${kind}${mode==='subtle'?' decor-subtle':''}`);
    decal.setAttribute('aria-hidden','true');
    decal.innerHTML=svgs[(rotation+index)%svgs.length];
    cells[cellIndex].appendChild(decal);
  }
  _SEASONAL_DECOR_SIGNATURE=signature;
  return true;
}
// Theme and visual-setting changes are reconciled once after the actual change.
// There is no periodic decoration timer, network request, or background scan.
function reconcileSeasonalDecor(){
  _SEASONAL_DECOR_RECONCILE=0;
  const next=seasonalDecorSignature();
  if(next===_SEASONAL_DECOR_SIGNATURE) return false;
  return next==='off'?clearSeasonalDecor():applySeasonalDecor();
}
function scheduleSeasonalDecorReconcile(){
  if(_SEASONAL_DECOR_RECONCILE) return;
  const run=()=>reconcileSeasonalDecor();
  _SEASONAL_DECOR_RECONCILE=typeof requestAnimationFrame==='function'?requestAnimationFrame(run):setTimeout(run,0);
}
