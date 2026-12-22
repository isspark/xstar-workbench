import {invoke} from '@tauri-apps/api/core'
import {listen,type UnlistenFn} from '@tauri-apps/api/event'
import {computed, onUnmounted, reactive, ref, shallowRef, watch} from 'vue'
import {apps,catalog,installed,loadIcons,programName,refreshPortable,refreshPrograms,resolvePin,launchProgram} from './programs'
export {apps}

export type Task = {
  hwnd:number; pid:number; app:string; title:string; minimized:boolean; active:boolean
  alerting?:boolean
  target?:string;model?:string
}
export type DockItem = {key:string;id?:string;name:string; pinned:boolean; windows:Task[]}
export type AppNotification={id:string;source:'balloon'|'toast'|string;app:string;app_id:string;title:string;body:string;icon:string;level:string;created:number;silent:boolean}

function appTerms(value:string){
  const lower=(value||'').toLowerCase().trim()
  if(!lower)return [] as string[]
  const terms=new Set<string>([lower])
  const file=lower.split(/[\\/]/).pop()||''
  if(file){
    terms.add(file)
    const stem=file.replace(/\.exe$/,'')
    if(stem)terms.add(stem)
  }
  return [...terms].filter(term=>term.length>=2)
}

export function notificationMatches(item:DockItem,note:AppNotification){
  if(!note)return false
  const itemTerms=new Set<string>()
  for(const value of [item.name,item.id??'',item.key.replace(/^app:/,'')])for(const term of appTerms(value))itemTerms.add(term)
  for(const task of item.windows){
    for(const value of [task.app,task.target??'',task.model??''])for(const term of appTerms(value))itemTerms.add(term)
  }
  const noteTerms=[...appTerms(note.app),...appTerms(note.app_id)]
  return noteTerms.some(noteTerm=>[...itemTerms].some(itemTerm=>itemTerm===noteTerm||(itemTerm.length>=3&&noteTerm.length>=3&&(itemTerm.includes(noteTerm)||noteTerm.includes(itemTerm)))))
}

/**
 * Shared, live view of notifications captured by the tray/toast host. Used by
 * the Dock to show an application's message list underneath a hovered or
 * flashing button, mirroring the native taskbar/tray tooltip.
 */
export function useAppNotifications(){
  const notifications=ref<AppNotification[]>([])
  let stops:UnlistenFn[]=[]
  let disposed=false
  const dedupe=(list:AppNotification[])=>{
    const seen=new Set<string>()
    return list.filter(item=>{
      if(!item?.id||seen.has(item.id))return false
      seen.add(item.id)
      return true
    }).slice(0,100)
  }
  void (async()=>{
    try{
      const snap=await invoke<{items?:AppNotification[]}>('notification_snapshot')
      if(!disposed&&snap&&Array.isArray(snap.items))notifications.value=dedupe(snap.items)
    }catch{/* Notification capture can be off; the list simply stays empty. */}
    if(disposed)return
    try{
      stops.push(await listen<AppNotification>('notification-added',event=>{
        const item=event.payload
        if(!item?.id||notifications.value.some(row=>row.id===item.id))return
        notifications.value=[item,...notifications.value].slice(0,100)
      }))
      stops.push(await listen<{id:string}>('notification-removed',event=>{
        const id=event.payload?.id
        if(id)notifications.value=notifications.value.filter(row=>row.id!==id)
      }))
      stops.push(await listen('notification-cleared',()=>{notifications.value=[]}))
    }catch{/* Keep the snapshot if listeners are unavailable. */}
    if(disposed){stops.forEach(stop=>stop());stops=[]}
  })()
  onUnmounted(()=>{disposed=true;stops.forEach(stop=>stop());stops=[]})
  function forItem(item:DockItem){
    return notifications.value.filter(note=>notificationMatches(item,note))
  }
  return {notifications,forItem}
}

export function useThumbnails(){
  let timer=0,visible=false
  const empty={windows:[],x:0,y:0,iconLeft:0,iconTop:0,iconWidth:0,iconHeight:0}
  function clear(){
    clearTimeout(timer)
    if(visible)void invoke('thumbnail',empty).catch(()=>{})
    visible=false
  }
  function preview(e:MouseEvent,tasks?:Task|Task[]){
    clear()
    const list=tasks?(Array.isArray(tasks)?tasks:[tasks]):[]
    if(!list.length||document.body.classList.contains('editing'))return
    const node=e.currentTarget as HTMLElement
    const windows=list.map(task=>({hwnd:task.hwnd,pid:task.pid}))
    timer=window.setTimeout(()=>{
      if(!node.isConnected||!node.matches(':hover'))return
      const rect=node.getBoundingClientRect(),scale=window.devicePixelRatio||1
      visible=true
      void invoke('thumbnail',{
        windows,
        x:Math.round((rect.x+rect.width/2)*scale),
        y:Math.round(rect.y*scale),
        iconLeft:Math.round(rect.x*scale),
        iconTop:Math.round(rect.y*scale),
        iconWidth:Math.round(rect.width*scale),
        iconHeight:Math.round(rect.height*scale),
      }).catch(()=>{})
    },400)
  }
  window.addEventListener('blur',clear)
  window.addEventListener('pointerdown',clear,true)
  document.addEventListener('visibilitychange',clear)
  onUnmounted(()=>{clear();window.removeEventListener('blur',clear);window.removeEventListener('pointerdown',clear,true);document.removeEventListener('visibilitychange',clear)})
  return {preview,clear}
}

// Names used by the existing launcher, indexed by executable stem.
const aliases = new Map(Object.entries({
  code:'VS Code', githubdesktop:'GitHub', 'docker desktop':'Docker', postman:'Postman',
  'git-bash':'Git', windowsterminal:'终端', wt:'终端', chrome:'Chrome', figma:'Figma',
  notion:'Notion', slack:'Slack', firefox:'Firefox', blender:'Blender', explorer:'文件资源管理器'
}))
function appName(task:Task){
  const exe=task.app.toLowerCase()
  // Different Store apps can share the system frame host.
  if(exe==='applicationframehost')return task.title
  return aliases.get(exe)??task.app
}

export function dockLabel(item:DockItem){
  const count=item.windows.length
  if(!count)return item.name
  if(count>1)return `${item.name} · ${count} 个窗口`
  const task=item.windows[0]
  return `${item.name} · ${task.title}${task.minimized?'（已最小化）':''}`
}

export async function setPin(id:string,fixed:boolean){
  const {pins,cards}=await invoke<{pins:string[];cards:unknown[]|null}>('get_config')
  const next=fixed?[...new Set([...pins,id])]:pins.filter(v=>v!==id)
  await invoke('save_layout',{pins:next,cards:cards??[],previous:cards??[],previousPins:pins})
}

export async function dockMenu(item?:DockItem){
  const action=await invoke<number>('dock_menu',{pinned:item?.pinned??null,running:!!item?.windows.length})
  if(action===8)return invoke('open_task_manager')
  if(action===7){
    if(!item?.windows.length)return
    const task=item.windows[0]
    return invoke('dock_close',{hwnd:task.hwnd,pid:task.pid})
  }
  if(action>=4&&action<=6)return invoke('bar_action',{action:['dock-add','dock','dock-style'][action-4]})
  if(!action||!item)return
  const task=item.windows[0]
  if(action===3)return invoke('show_group',{name:item.key})
  if(action===1&&item.pinned)return setPin(item.key,false)
  if(item.id)return action===1?setPin(item.id,true):launchProgram(item.id)
  if(task)return invoke('dock_executable',{hwnd:task.hwnd,pid:task.pid,pin:action===1,id:null})
}

export function useDockTasks(enabled:()=>boolean, pins:()=>string[], report:(e:unknown)=>void){
  const tasks=shallowRef<Task[]>([])
  const icons=reactive(new Map<string,string>())
  const selected=ref('')
  watch(enabled,on=>{if(on&&!installed.value.length)void refreshPrograms().catch(report)},{immediate:true})
  watch(()=>[enabled(),...pins()],()=>{
    if(enabled())void refreshPortable(pins()).catch(report)
  },{immediate:true})
  watch(()=>pins().map(resolvePin),ids=>void loadIcons(ids),{immediate:true})
  const items=computed(()=>{
    const groups=new Map<string,DockItem>()
    const keys=new Map<string,string>()
    const pinnedIds=new Set<string>()
    for(const key of pins()){
      const id=resolvePin(key)
      if(pinnedIds.has(id))continue
      pinnedIds.add(id)
      keys.set(id,key)
      groups.set(key,{key,id,name:programName(id),pinned:true,windows:[]})
    }
    for(const task of tasks.value){
      const name=appName(task)
      const matching=catalog.value.filter(p=>(task.model&&p.model===task.model)||(task.target&&p.target===task.target)||(task.app.toLowerCase()==='explorer'&&['文件资源管理器','File Explorer'].includes(p.name)))
      const exact=matching.find(p=>keys.has(p.id))??matching.find(p=>task.model&&p.model===task.model)??matching.find(p=>p.name===name)??(matching.length===1?matching[0]:undefined)
      const id=exact?.id??(apps.includes(name)?resolvePin(name):undefined)
      // Prefer one stable identity for every window of the same program. This
      // keeps multi-process apps such as Chromium and Apifox in one Dock item.
      const identity=exact?.id??task.target??task.model??`app:${name.toLowerCase()}`
      const key=(id&&keys.get(id))??(apps.includes(name)&&groups.get(name)?.pinned?name:identity)
      if(!groups.has(key))groups.set(key,{key,id,name:exact?.name??name,pinned:false,windows:[]})
      groups.get(key)!.windows.push(task)
    }
    return [...groups.values()]
  })
  const chosen=computed(()=>items.value.find(i=>i.key===selected.value))
  const choices=computed(()=>chosen.value?.windows??[])
  let timer=0, generation=0, failed=false
  const pending=new Map<string,Promise<void>>()
  let firstUpdateDone=false
  let resolveReady:(()=>void)|undefined
  const ready=new Promise<void>(resolve=>{resolveReady=resolve})
  let attentionTimer=0,attentionStop:UnlistenFn|undefined,disposed=false
  listen('dock-attention',()=>{
    if(disposed||!enabled())return
    clearTimeout(attentionTimer)
    attentionTimer=window.setTimeout(()=>{if(!disposed&&enabled())void update(generation)},120)
  }).then(stop=>{if(disposed)stop();else attentionStop=stop}).catch(()=>{})
  type WindowOperation={active:boolean;tail:Promise<void>}
  const windowOperations=new Map<number,WindowOperation>()
  const optimisticActive=new Map<number,boolean>()
  function loadIcon(item:DockItem){
    const {key:name,windows:[task]}=item
    if(!task||icons.has(name))return Promise.resolve()
    const running=pending.get(name)
    if(running)return running
    const request=(async()=>{
      try{
        const icon=await invoke<string|null>('dock_icon',{hwnd:task.hwnd,pid:task.pid})
        if(items.value.some(i=>i.key===name))icons.set(name,icon??'')
      }catch{ /* Keep the application fallback if the window vanished. */ }
      finally{pending.delete(name)}
    })()
    pending.set(name,request)
    return request
  }
  async function update(id:number){
    try{
      const current=await invoke<Task[]>('dock_windows')
      if(id!==generation)return
      failed=false
      // EnumWindows is in Z order. Keep buttons stationary as focus moves.
      const order=new Map(tasks.value.map((t,i)=>[t.hwnd,i]))
      current.sort((a,b)=>(order.get(a.hwnd)??Infinity)-(order.get(b.hwnd)??Infinity))
       const visible=current.map(task=>{
         const expected=optimisticActive.get(task.hwnd)
         if(expected===undefined)return task
         if(!windowOperations.has(task.hwnd)&&expected===task.active)optimisticActive.delete(task.hwnd)
         return optimisticActive.has(task.hwnd)?{...task,active:expected}:task
       })
       tasks.value=visible
      const open=new Set(items.value.map(i=>i.key))
      for(const name of icons.keys())if(!open.has(name))icons.delete(name)
      const loads=items.value.filter(item=>!item.pinned).map(item=>loadIcon(item))
      // The Dock waits for this first pass so startup never paints letter
      // avatars before the real window icons arrive.
      if(!firstUpdateDone)await Promise.allSettled(loads)
      else for(const load of loads)void load
    }catch(e){
      if(id===generation&&!failed){failed=true; report(e)}
   }finally{
       if(!firstUpdateDone&&id===generation){firstUpdateDone=true;resolveReady?.()}
       if(id===generation)timer=window.setTimeout(()=>update(id),1500)
    }
  }
  function stop(){
    generation++
    clearTimeout(timer)
     tasks.value=[]
     icons.clear()
     windowOperations.clear()
     optimisticActive.clear()
  }
  function restart(){
    stop()
    if(enabled()&&!document.hidden)void update(generation)
  }
  watch(enabled,restart,{immediate:true})
  document.addEventListener('visibilitychange',restart)
  onUnmounted(()=>{disposed=true;clearTimeout(attentionTimer);attentionStop?.();stop();document.removeEventListener('visibilitychange',restart)})
  async function activate(task:Task){
    return enqueueWindowOperation(task,'activate')
  }
  async function toggle(task:Task){
    return enqueueWindowOperation(task,'toggle')
  }
  async function enqueueWindowOperation(task:Task,kind:'activate'|'toggle'){
    const current=windowOperations.get(task.hwnd)
    const operation=current??{active:optimisticActive.get(task.hwnd)??task.active,tail:Promise.resolve()}
    const active=operation.active
    operation.active=kind==='activate'?true:!active
    optimisticActive.set(task.hwnd,operation.active)
    tasks.value=tasks.value.map(row=>row.hwnd===task.hwnd?{...row,active:operation.active,minimized:kind==='activate'?false:row.minimized}:row)
    const run=operation.tail.catch(()=>{}).then(async()=>{
      if(kind==='activate')await invoke('activate_window',{hwnd:task.hwnd,pid:task.pid})
      else await invoke('toggle_window',{hwnd:task.hwnd,pid:task.pid,active})
    })
    operation.tail=run
    windowOperations.set(task.hwnd,operation)
    try{
      await run
      return true
    }catch(e){
      if(windowOperations.get(task.hwnd)===operation&&operation.tail===run){
        windowOperations.delete(task.hwnd)
        optimisticActive.delete(task.hwnd)
      }
      report(e)
      return false
    }finally{
      if(windowOperations.get(task.hwnd)===operation&&operation.tail===run)windowOperations.delete(task.hwnd)
    }
  }
  return {items,icons,choices,chosen,selected,activate,toggle,ready}
}
