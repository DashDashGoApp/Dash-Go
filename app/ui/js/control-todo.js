let CTRL_TODO_RENDER_SEQ=0;

function todoControlRoot(){
  return document.querySelector("#ctrlpage-control [data-todo-control-root]");
}

function todoControlRenderCurrent(root,seq){
  return root===todoControlRoot() && seq===CTRL_TODO_RENDER_SEQ;
}

function todoDashboardDockSlots(st){
  const raw=(st&&st.dashboardDockSlots&&typeof st.dashboardDockSlots==="object")?st.dashboardDockSlots:{};
  const slots={todo:raw.todo!==false,grocery:raw.grocery!==false};
  if(!slots.todo&&!slots.grocery)return {todo:true,grocery:true};
  return slots;
}
function todoDashboardDockSlotLabel(slot){ return slot==="todo"?"To Do":"Grocery"; }

async function renderCtrlTodo(){
  const wrap=todoControlRoot();
  if(!wrap) throw new Error("Lists Control root is missing");
  const seq=++CTRL_TODO_RENDER_SEQ;
  wrap.replaceChildren(ctrlStateCard("loading","Loading Lists","Checking local Lists state."));
  let st={source:"local",lists:[],map:{todo:"local-todo",grocery:"local-grocery"}};
  try{
    st=await api("/api/todo/status","GET");
  }catch(error){
    if(!todoControlRenderCurrent(wrap,seq))return;
    wrap.replaceChildren(ctrlStateCard("warn","Lists status unavailable",error&&error.message?error.message:"The local Lists service did not respond.",[cbtn("Try again","",()=>renderCtrlTodo())]));
    return;
  }
  if(!todoControlRenderCurrent(wrap,seq))return;
  wrap.replaceChildren();
  wrap.appendChild(ctrlStateCard("info","Local lists","Tasks stay on this dashboard. No account or network connection is required."));

  const dashboardDock=actionGroup("Bottom Lists dock","Optional dashboard ticker. When armed, it appears only while one selected list has an open item. It uses a bounded in-flow bottom row, so the calendar and sidebar shrink in place instead of being pushed off-screen.","displaygroup ctrl-todo-dashboard-dock");
  dashboardDock.grid.append(
    caction("Show bottom Lists dock","Arm the compact dashboard ticker. It appears automatically when a selected list has an open item.",st.dashboardDock===true?"on":"",async()=>{
      await setTodoDashboardDockVisible(true);
    }),
    caction("Hide bottom Lists dock","Remove the ticker and restore the dashboard’s full available height.",st.dashboardDock!==true?"on":"",async()=>{
      await setTodoDashboardDockVisible(false);
    })
  );
  wrap.appendChild(dashboardDock.group);

  const dockSlots=todoDashboardDockSlots(st);
  const visibleDockSlots=actionGroup("Lists shown in Bottom Lists dock","Choose which permanent list destinations contribute to the dashboard ticker. This does not change the Apps launcher, list destinations, or any tasks. Choose at least one list.","displaygroup ctrl-todo-dashboard-dock-slots");
  for(const slot of ["todo","grocery"]){
    const selected=!!dockSlots[slot];
    visibleDockSlots.grid.append(caction(
      todoDashboardDockSlotLabel(slot),
      selected?"Shown in the Bottom Lists ticker.":"Hidden from the Bottom Lists ticker.",
      selected?"on":"",
      async()=>{
        if(selected&&Object.values(dockSlots).filter(Boolean).length<=1){
          ctrlMsg("Choose at least one list for the Bottom Lists dock.");
          return;
        }
        await setTodoDashboardDockSlots({...dockSlots,[slot]:!selected});
      }
    ));
  }
  wrap.appendChild(visibleDockSlots.group);

  const maps=actionGroup("List destinations","To Do and Grocery are permanent Apps destinations. They start mapped to the built-in lists; map either one to another list on this dashboard. Changing a destination does not move existing items.","displaygroup ctrl-todo-map");
  maps.grid.append(todoMapSelect("todo","To Do destination",st),todoMapSelect("grocery","Grocery destination",st));
  wrap.appendChild(maps.group);
  if((st.archives||[]).length){
    const count=st.archives.length;
    wrap.appendChild(ctrlStateCard("info",count+" migration archive"+(count===1?"":"s"),"Previous-list snapshots are read-only, local to this dashboard, and purge automatically 90 days after migration. Active destination lists are not auto-deleted."));
  }

  const lists=actionGroup("Lists management","Create another list for this dashboard, then map an Apps destination to it.","displaygroup ctrl-todo-lists");
  const newList=oskInput("New list name","",{});
  newList.className+=" todo-client-id todo-new-list";
  const createList=caction("Create list","Create a list on this dashboard.","",async()=>{
    const name=newList.value.trim();
    if(!name){
      ctrlMsg("Enter a list name first.");
      showOSKFor(newList);
      return;
    }
    try{
      await api("/api/todo/lists","POST",{displayName:name});
      await renderCtrlTodo();
    }catch(error){ctrlMsg(error.message);}
  });
  oskSetSubmit(newList,"Create",()=>createList.click());
  lists.grid.append(newList,createList);
  wrap.appendChild(lists.group);
  buildOSK(wrap);
}
async function setTodoDashboardDockVisible(enabled){
  try{
    const next=await api("/api/todo/dock","POST",{enabled:!!enabled});
    if(typeof dashboardListsDockSetEnabled==="function")dashboardListsDockSetEnabled(!!next.dashboardDock,next);
    if(typeof refreshTodoStatus==="function")await refreshTodoStatus(true);
    ctrlMsg(next.dashboardDock?"Bottom Lists dock is armed. It appears when a selected list has an open item.":"Bottom Lists dock is hidden. The dashboard returned to its full height.");
    await renderCtrlTodo();
  }catch(error){
    ctrlMsg(error&&error.message?error.message:"Could not update the bottom Lists dock.");
  }
}
async function setTodoDashboardDockSlots(slots){
  try{
    const next=await api("/api/todo/dock/slots","POST",{slots});
    if(typeof dashboardListsDockSetEnabled==="function")dashboardListsDockSetEnabled(!!next.dashboardDock,next);
    if(typeof refreshTodoStatus==="function")await refreshTodoStatus(true);
    const names=["todo","grocery"].filter(slot=>next.dashboardDockSlots&&next.dashboardDockSlots[slot]).map(todoDashboardDockSlotLabel);
    ctrlMsg("Bottom Lists dock now follows "+names.join(" and ")+".");
    await renderCtrlTodo();
  }catch(error){
    ctrlMsg(error&&error.message?error.message:"Could not update the lists shown in the Bottom Lists dock.");
  }
}

function todoMapSelect(slot,label,st){
  const box=el("div","todo-map-card"),title=el("div","settinglabel",label),sel=document.createElement("select");
  sel.className="todo-map-select";
  sel.setAttribute("aria-label",label);
  (st.lists||[]).forEach(list=>sel.appendChild(new Option(list.displayName||list.id,list.id)));
  const fallback=slot==="todo"?"local-todo":"local-grocery";
  sel.value=(st.map&&st.map[slot])||fallback;
  const save=cbtn("Save mapping","on",async()=>{
    const body={};
    body[slot]=sel.value;
    await api("/api/todo/map","POST",body);
    ctrlMsg(label+" updated.");
    if(typeof refreshTodoStatus==="function")await refreshTodoStatus(true);
  });
  box.append(title,sel,save);
  return box;
}
