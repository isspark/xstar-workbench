<script setup lang="ts">
import {computed,nextTick,onMounted,onUnmounted,ref,watch,type Component} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen,type UnlistenFn} from '@tauri-apps/api/event'
import {Activity,ArrowUpRight,Blocks,CalendarDays,ChevronLeft,ChevronRight,Columns3,Ellipsis,Folder,Hexagon,Layers,ListTodo,Monitor,Music2,Palette,PanelLeftClose,PanelLeftOpen,Plus,Settings,Sparkles,SquareTerminal,Terminal,Timer,Trash2,X,AppWindow} from 'lucide-vue-next'
import {getCurrentWindow} from '@tauri-apps/api/window'
import {isFileKey,refreshFiles} from './fileLibrary'
import ControlCenter from './ControlCenter.vue'
import {usePageWindow} from './pageWindow'
import MonitorCard from './MonitorCard.vue'
import MonitorPage from './MonitorPage.vue'
import {MONITOR_CARD_DEFAULT,useMonitor,type MonitorCardConfig,type MonitorCardItemKey} from './monitor'
import DesktopFiles from './DesktopFiles.vue'
import {useResident} from './resident'
import {apps,useDockTasks,useThumbnails,useAppNotifications,dockLabel,dockMenu,setPin,type DockItem,type Task} from './dockTasks'
import StartMenu from './StartMenu.vue'
import GroupManager from './GroupManager.vue'
import ProgramIcon from './ProgramIcon.vue'
import TodoDesktop from './TodoDesktop.vue'
import TodoPage from './TodoPage.vue'
import PomodoroDesktop from './PomodoroDesktop.vue'
import PomodoroPage from './PomodoroPage.vue'
import FnMusicDesktop from './FnMusicDesktop.vue'
import FnMusicPage from './FnMusicPage.vue'
import {setMonitorScope,scopedStorageGet,scopedStorageSet} from './monitorScope'
import {setCardScope,isCardVisible,cardOwnerKey} from './cardScope'
import {applyTodoRoute,loadTodo,saveTodo,addWidget,removeWidget} from './todo'
import {usePomodoro} from './usePomodoro'
import {launchProgram,programName,loadIcons,refreshPrograms,refreshPortable,resolvePin,type Card} from './programs'

// Shared classic scripts own the canvas and workshop; Vue owns the live widgets.
declare function initStudio(active:unknown, persist:(theme:unknown)=>Promise<void>,done?:(applied:boolean,keepOpen?:boolean)=>void):void
declare function updateStudioTheme(active:unknown,broadcast?:boolean):void
declare function leave(apply:boolean):void
declare function studio(tab?:number):void
declare function theme():void
declare function toast(message:string):void
declare const logo:string
const brand=logo
const native=getCurrentWindow(),isPanel=native.label==='panel'
// Every desktop monitor is split into two native windows: the background
// layer (`main` / `main-<key>`) and the transparent cards layer (`cards` /
// `cards-<key>`). The panel keeps `?panel` and renders a full preview while
// editing a theme.
const searchParams=new URLSearchParams(location.search)
const layer=isPanel?'panel':(searchParams.get('layer')||((native.label==='cards'||native.label.startsWith('cards-'))?'cards':'background'))
const isCardsWindow=!isPanel&&layer==='cards'
const isBackgroundWindow=!isPanel&&!isCardsWindow
const showCardLayer=isPanel||isCardsWindow
const showBackgroundLayer=isPanel||isBackgroundWindow
const monitorScope=isPanel?'':(searchParams.get('monitor')||(native.label.startsWith('main-')?native.label.slice(5):native.label.startsWith('cards-')?native.label.slice(6):''))
setMonitorScope(monitorScope)
;(window as any).__xstarMonitorScope=monitorScope
;(window as any).__xstarLayer=layer
const {present}=usePageWindow()
document.body.classList.toggle('native-panel',isPanel)
document.body.classList.toggle('layer-cards',isCardsWindow)
document.body.classList.toggle('layer-background',isBackgroundWindow)
const channel=new BroadcastChannel('xstar-pages')
const edges=['North','South','East','West','NorthWest','NorthEast','SouthWest','SouthEast'] as const
function drag(e:MouseEvent){
  const el=e.target as Element
  if(e.button!==0||!el.closest('#dialog-title,.shell-nav,.start-top,#bar,#previewHead')||el.closest('input,button,.start-search'))return
  e.preventDefault()
  void (e.detail===2?native.toggleMaximize():native.startDragging()).catch(report)
}
function closed(){
  if(modal.value?.open||editing.value)return
  panelOpen.value=false;pageHistory.value=[];page.value='launcher';group.value='';clear();void native.hide()
}
function cancelPage(event:Event){
  if(document.querySelector('.app-shell .todo-modals-root .modal-backdrop')){event.preventDefault();return}
  if(editing.value){event.preventDefault();closeShell();return}
  if(pageHistory.value.length){event.preventDefault();void backPage()}
}
type Plugin={id:string;name:string;installed:boolean;enabled:boolean;blocked:boolean;description:string}
type DisplayCards='shared'|'per_monitor'
type Config={pins:string[];cards:Card[]|null;projects:string[];recent:[string,string][];hidden:string[];hidden_cards?:string[];theme:unknown;safe_mode:boolean;interval?:number;monitor_card?:Partial<MonitorCardConfig>;dock_always_on_top:boolean;win_d_xstar_desktop?:boolean;hide_native_taskbar?:boolean;displays?:{desktop?:'primary'|'all';dock?:'primary'|'per_monitor';notifications?:'primary'|'source';cards?:DisplayCards};card_monitors?:Record<string,string>}
const titles={launcher:'开始',studio:'外观',group:'管理分组',metrics:'系统资源',ai:'新建 AI 会话',todo:'待办事项',pomodoro:'番茄时钟',fnmusic:'音乐管理',plugins:'插件中心',settings:'设置',windows:'切换窗口'}
const pageIcons={launcher:Layers,studio:Palette,group:Folder,metrics:Activity,ai:Sparkles,todo:ListTodo,pomodoro:Timer,fnmusic:Music2,plugins:Blocks,settings:Settings,windows:AppWindow}
type Page=keyof typeof titles
type MainTab='launcher'|'studio'|'group'|'todo'|'pomodoro'|'fnmusic'|'plugins'|'settings'
type NavTab={id:MainTab;label:string;icon:Component}
const baseTabs:NavTab[]=[
  {id:'launcher',label:'开始',icon:Layers},
  {id:'studio',label:'外观',icon:Palette},
  {id:'group',label:'管理分组',icon:Folder},
  {id:'plugins',label:'插件中心',icon:Blocks},
  {id:'settings',label:'设置',icon:Settings},
]
const plugins=ref<Plugin[]>([]), hidden=ref<string[]>([]), hiddenCards=ref<string[]>([]), quiet=ref(false)
const displayCards=ref<DisplayCards>('shared')
const desktopPolicy=ref<'primary'|'all'>('primary')
const cardMonitors=ref<Record<string,string>>({})
const primaryMonitorKey=ref('')
const displayMonitors=ref<{key:string;name:string;primary:boolean;width:number;height:number;scale:number}[]>([])
const activeMonitorKey=computed(()=>monitorScope||primaryMonitorKey.value)
function applyCardScope(){
  setCardScope({
    independent:!isPanel&&displayCards.value==='per_monitor',
    current:activeMonitorKey.value,
    primary:primaryMonitorKey.value,
    monitors:displayMonitors.value.filter(m=>desktopPolicy.value==='all'||m.primary).map(m=>m.key),
    owners:cardMonitors.value,
  })
}
watch([displayCards,cardMonitors,primaryMonitorKey,desktopPolicy],applyCardScope,{deep:true})
const active=(id:string)=>plugins.value.some(p=>p.id===id&&p.enabled)&&!hidden.value.includes(id)
const activeCard=(id:string)=>active(id)&&!hiddenCards.value.includes(id)
const cardShown=(id:string)=>activeCard(id)&&isCardVisible(id)
const visibleCards=computed(()=>cards.value.filter(c=>isCardVisible('group-'+c.id)))
const moveTargets=computed(()=>displayCards.value==='per_monitor'?displayMonitors.value.filter(m=>m.key!==activeMonitorKey.value&&(desktopPolicy.value==='all'||m.primary)):[])
function cardMonitorName(id:string){
  const owner=cardOwnerKey(id)
  return displayMonitors.value.find(m=>m.key===owner)?.name||owner||'其他桌面'
}
const pomodoro=usePomodoro()
const sidebarCollapsed=ref(localStorage.getItem('xstar-sidebar')==='collapsed')
const SIDEBAR_DEFAULT=188,SIDEBAR_MIN=148,SIDEBAR_MAX=320
const clampSidebarWidth=(value:number)=>Math.max(SIDEBAR_MIN,Math.min(SIDEBAR_MAX,Math.round(value)))
const sidebarWidth=ref(clampSidebarWidth(Number(localStorage.getItem('xstar-sidebar-width'))||SIDEBAR_DEFAULT))
const sidebarResizing=ref(false)
function saveSidebarWidth(){localStorage.setItem('xstar-sidebar-width',String(sidebarWidth.value))}
function toggleSidebar(){
  sidebarCollapsed.value=!sidebarCollapsed.value
  localStorage.setItem('xstar-sidebar',sidebarCollapsed.value?'collapsed':'expanded')
}
function startSidebarResize(e:PointerEvent){
  if(e.button!==0||!e.isPrimary||sidebarCollapsed.value)return
  e.preventDefault()
  const handle=e.currentTarget as HTMLElement
  const startX=e.clientX,startWidth=sidebarWidth.value,pointerId=e.pointerId
  sidebarResizing.value=true
  document.body.classList.add('resizing-sidebar')
  handle.setPointerCapture(pointerId)
  const move=(event:PointerEvent)=>{
    if(event.pointerId!==pointerId)return
    sidebarWidth.value=clampSidebarWidth(startWidth+event.clientX-startX)
  }
  const end=(event:PointerEvent)=>{
    if(event.pointerId!==pointerId)return
    handle.removeEventListener('pointermove',move)
    handle.removeEventListener('pointerup',end)
    handle.removeEventListener('pointercancel',end)
    if(handle.hasPointerCapture(pointerId))handle.releasePointerCapture(pointerId)
    sidebarResizing.value=false
    document.body.classList.remove('resizing-sidebar')
    saveSidebarWidth()
  }
  handle.addEventListener('pointermove',move)
  handle.addEventListener('pointerup',end)
  handle.addEventListener('pointercancel',end)
}
function resetSidebarWidth(){sidebarWidth.value=SIDEBAR_DEFAULT;saveSidebarWidth()}
function resizeSidebarBy(delta:number){sidebarWidth.value=clampSidebarWidth(sidebarWidth.value+delta);saveSidebarWidth()}
function sidebarResizeKey(e:KeyboardEvent){
  if(e.key==='ArrowLeft'){resizeSidebarBy(-16);e.preventDefault()}
  else if(e.key==='ArrowRight'){resizeSidebarBy(16);e.preventDefault()}
  else if(e.key==='Home'){sidebarWidth.value=SIDEBAR_MIN;saveSidebarWidth();e.preventDefault()}
  else if(e.key==='End'){sidebarWidth.value=SIDEBAR_MAX;saveSidebarWidth();e.preventDefault()}
}
const navTabs=computed<NavTab[]>(()=>{
  const tabs:NavTab[]=[...baseTabs]
  const optional:NavTab[]=[]
  if(active('todo'))optional.push({id:'todo',label:'待办管理',icon:ListTodo})
  if(active('pomodoro'))optional.push({id:'pomodoro',label:'番茄时钟',icon:Timer})
  if(active('fnmusic'))optional.push({id:'fnmusic',label:'音乐管理',icon:Music2})
  tabs.splice(3,0,...optional)
  return tabs
})
const activeTab=computed<MainTab|''>(()=>navTabs.value.some(tab=>tab.id===page.value)?page.value as MainTab:'')
const nestedPage=computed(()=>['metrics','ai','windows'].includes(page.value))
const cards=ref<Card[]>([]),pins=ref<string[]>([]),group=ref('')
watch(cards,()=>{if(active('apps'))void loadIcons(cards.value.flatMap(c=>c.apps))})
const modal=ref<HTMLDialogElement>(), page=ref<Page>('launcher'), error=ref(''), busy=ref(false)
const settingsTab=ref('desktop')
type PageEntry={page:Page;index:string}
const pageHistory=ref<PageEntry[]>([])
const panelOpen=ref(false),barEnabled=ref(false),shortcuts=ref<string[]>([])
const monitorEnabled=()=>isPanel?page.value==='metrics'&&panelOpen.value&&active('monitor'):isCardsWindow&&active('monitor')&&!quiet.value
const {snapshot:monitorSnapshot,history:monitorHistory,status:monitorStatus,error:monitorError}=useMonitor({
  enabled:monitorEnabled,
  interval:()=>interval.value,
  onError:e=>{if(isPanel&&page.value==='metrics')error.value=String(e)}
})
const dockAlwaysOnTop=ref(false)
const winDAppDesktop=ref(true)
const hideNativeTaskbar=ref(true)
const desktopDockWindow=ref(false)
const editing=ref(false)
const studioMount=ref<HTMLDivElement>()
let studioReady=false
let studioReturn:{page:Page;index:string}={page:'launcher',index:''}
let studioNext:{page:Page;index:string}|undefined
let studioClose=false
const listeners:UnlistenFn[]=[]
const {preview,clear}=useThumbnails()
const {forItem:notificationsFor}=useAppNotifications()
function dockHoverLabel(item:DockItem){
  const base=dockLabel(item)
  const notes=notificationsFor(item).slice(0,3)
  if(!notes.length)return base
  return `${base}\n${notes.map(note=>`${note.title}${note.body?`：${note.body}`:''}`).join('\n')}`
}
const keysEnabled=ref(localStorage.getItem('xstar-hotkeys')!=='off')
async function toggleKeys(enabled:boolean){
  shortcuts.value=await invoke<string[]>('hotkeys',{enabled})
  keysEnabled.value=enabled
  localStorage.setItem('xstar-hotkeys',enabled?'on':'off')
}
const now=ref(new Date()), interval=ref(2), monitorCard=ref<MonitorCardConfig>({...MONITOR_CARD_DEFAULT})
const project=ref(''), newPath=ref(''), projects=ref<string[]>([]), tool=ref('')
const tools=computed(()=>plugins.value.filter(p=>['opencode','codex'].includes(p.id)&&p.enabled))
const recent=ref<[string,string][]>([])
const sessions=computed(()=>recent.value.filter(([,id])=>active(id)).slice(0,2))
const nameOf=(id:string)=>plugins.value.find(p=>p.id===id)?.name
let clock:number, stop:UnlistenFn|undefined
const {start,mode,setMode,safeMode,autoStart,loginStart}=useResident(()=>{if(isBackgroundWindow&&!monitorScope)openPage('settings')},report)
const desktopItemsVisible=ref(scopedStorageGet('xstar-desktop-items')!=='hidden')
const pendingMonitor=ref<string|undefined>(undefined)
const panelMonitor=ref('')
async function presentPanelOnTarget(){
  const target=pendingMonitor.value!==undefined?pendingMonitor.value:panelMonitor.value
  await present(target||undefined)
  if(pendingMonitor.value!==undefined)panelMonitor.value=pendingMonitor.value
  pendingMonitor.value=undefined
}
const dockOrder=ref<string[]|undefined>()
const dockPins=()=>dockOrder.value??pins.value
watch(pins,rows=>{if(!dockOrder.value||dockOrder.value.some(id=>!rows.includes(id)))dockOrder.value=undefined},{deep:true})
const dockState=useDockTasks(()=>active('dock')&&(isPanel?panelOpen.value&&['windows','launcher'].includes(page.value):isBackgroundWindow),dockPins,report)
const {items,icons,choices,chosen,selected,activate,toggle}=dockState
const dockItems=items
const footerLogo=ref(Number(document.body.dataset.dockLogo)===1?1:Number(document.body.dataset.dockLogo)===2?2:0)
let footerLogoObserver:MutationObserver|undefined
type FooterSlot={id:string;kind:'launcher'|'divider'|'items';items:DockItem[]}
const footerLogoSlots=computed<FooterSlot[]>(()=>{
  const all=dockItems.value,launcher:FooterSlot={id:'launcher',kind:'launcher',items:[]}
  if(!all.length)return [launcher]
  const divider=(id:string):FooterSlot=>({id,kind:'divider',items:[]})
  if(footerLogo.value===1){
    const middle=Math.ceil(all.length/2)
    const slots:FooterSlot[]=[
      {id:'items-start',kind:'items',items:all.slice(0,middle)},
      divider('divider-start'),
      launcher,
    ]
    if(all.length>middle)slots.push(divider('divider-end'),{id:'items-end',kind:'items',items:all.slice(middle)})
    return slots
  }
  const group:FooterSlot={id:'items-all',kind:'items',items:all}
  return footerLogo.value===2?[group,divider('divider'),launcher]:[launcher,divider('divider'),group]
})
function footerItemDivider(item:DockItem){
  const all=dockItems.value,index=all.findIndex(row=>row.key===item.key)
  return index>0&&!item.pinned&&!!all[index-1]?.pinned
}
onMounted(()=>{
  const sync=()=>{footerLogo.value=Number(document.body.dataset.dockLogo)===1?1:Number(document.body.dataset.dockLogo)===2?2:0}
  footerLogoObserver=new MutationObserver(sync)
  footerLogoObserver.observe(document.body,{attributes:true,attributeFilter:['data-dock-logo']})
  sync()
})
onUnmounted(()=>footerLogoObserver?.disconnect())
let dockDrag:{start:number;base:number;edge:number}|undefined
function startDockDrag(e:PointerEvent){
  if(e.button!==0||!e.isPrimary)return
  const node=e.currentTarget as HTMLElement,startX=e.clientX,startY=e.clientY,initialEdge=Number(document.body.dataset.dock||0)
  const move=(event:PointerEvent)=>{if(event.pointerId!==e.pointerId)return;const distance=Math.hypot(event.clientX-startX,event.clientY-startY);if(distance<7&&!dockDrag)return;dockDrag??={start:0,base:0,edge:initialEdge};const distances=[innerHeight-event.clientY,event.clientY, event.clientX,innerWidth-event.clientX];const edge=distances.indexOf(Math.min(...distances));const offset=edge<2?Math.max(4,Math.min(96,event.clientX/Math.max(1,innerWidth)*100)):Math.max(4,Math.min(96,event.clientY/Math.max(1,innerHeight)*100));document.body.dataset.dock=String(edge);document.body.style.setProperty('--dock-offset-pct',offset+'%');document.body.style.setProperty('--dock-fraction',String(offset/100));event.preventDefault()}
  const end=()=>{node.removeEventListener('pointermove',move);node.removeEventListener('pointerup',end);node.removeEventListener('pointercancel',end);if(dockDrag){const edge=Number(document.body.dataset.dock||0),offset=Number.parseFloat(getComputedStyle(document.body).getPropertyValue('--dock-offset-pct'));void invoke('set_dock_position',{edge,offset}).catch(report);dockDrag=undefined;openPage('launcher')}}
  node.addEventListener('pointermove',move);node.addEventListener('pointerup',end);node.addEventListener('pointercancel',end);node.setPointerCapture(e.pointerId)
}
function focusDock(){if(!isPanel&&barEnabled.value)void invoke('dock_focus').catch(()=>{})}
function toggleDesktopItems(){desktopItemsVisible.value=!desktopItemsVisible.value;scopedStorageSet('xstar-desktop-items',desktopItemsVisible.value?'visible':'hidden')}
let reorder:{key:string;axis:'x'|'y'}|undefined,suppressDockClick=false
function beginDockReorder(e:PointerEvent,item:DockItem){
  if(e.button!==0||!e.isPrimary||!item.pinned)return
  const axis=Number(document.body.dataset.dock||0)<2?'x':'y'
  const start=axis==='x'?e.clientX:e.clientY
  const node=e.currentTarget as HTMLElement
  node.setPointerCapture(e.pointerId)
  const move=(event:PointerEvent)=>{
    if(event.pointerId!==e.pointerId)return
    const current=axis==='x'?event.clientX:event.clientY
    if(!reorder&&Math.abs(current-start)<7)return
    if(!reorder){
      reorder={key:item.key,axis}
      document.body.classList.add('dock-reordering')
    }
    const buttons=[...document.querySelectorAll<HTMLElement>('.pinned .dock-item[data-dock-key]')].filter(button=>button.dataset.dockKey!==reorder!.key)
    const target=buttons.find(button=>{
      const rect=button.getBoundingClientRect();const center=axis==='x'?rect.left+rect.width/2:rect.top+rect.height/2
      return current<center
    })
    const keys=dockPins().filter(id=>id!==reorder!.key)
    const targetKey=target?.dataset.dockKey
    const index=targetKey?keys.indexOf(targetKey):keys.length
    keys.splice(Math.max(0,index),0,reorder!.key)
     if(JSON.stringify(keys)!==JSON.stringify(dockPins()))dockOrder.value=keys
     event.preventDefault();event.stopPropagation()
  }
  const end=async(event:PointerEvent)=>{
    if(event.pointerId!==e.pointerId)return
     if(node.hasPointerCapture(e.pointerId))node.releasePointerCapture(e.pointerId)
    node.removeEventListener('pointermove',move);node.removeEventListener('pointerup',end);node.removeEventListener('pointercancel',end)
     if(reorder){
       event.preventDefault();event.stopPropagation()
       const next=dockPins(),previous=pins.value.slice();reorder=undefined
      try{await invoke('save_layout',{cards:cards.value,pins:next,previous:cards.value,previousPins:previous});pins.value=next;dockOrder.value=undefined;suppressDockClick=true;document.body.classList.remove('dock-reordering');toast('Dock 顺序已保存')}catch(error){dockOrder.value=undefined;document.body.classList.remove('dock-reordering');report(error)}
     }else document.body.classList.remove('dock-reordering')
  }
   node.addEventListener('pointermove',move);node.addEventListener('pointerup',end);node.addEventListener('pointercancel',end)
   node.setPointerCapture(e.pointerId)
}
watch(()=>active('dock'),on=>{if(!isPanel&&!on&&barEnabled.value)void toggleBar(false)})
async function toggleBar(enabled:boolean){
  await invoke('bar_mode',{enabled})
  barEnabled.value=enabled
}
async function systemPanel(action:string){
  modal.value?.close()
  try{await invoke('bar_action',{action})}catch(e){report(e)}
}
async function exitSafeMode(){
  if(busy.value)return
  busy.value=true;error.value=''
  try{await invoke('exit_safe_mode')}
  catch(e){busy.value=false;report(e)}
}
function available(){return !document.body.classList.contains('editing')&&!document.querySelector('dialog[open]:not(.app-shell)')}

function clickDock(item:DockItem){
  if(suppressDockClick){suppressDockClick=false;return}
  if(!item.windows.length)return launch(item.id??item.name)
  const activeWindow=item.windows.find(task=>task.active)
  if(activeWindow)return toggle(activeWindow)
  if(item.windows.length===1)return toggle(item.windows[0])
  selected.value=item.key
  openPage('windows')
}
function menu(item?:DockItem){
  cancelPress();clear()
  if(!editing.value)void dockMenu(item).catch(report)
}
function openAction(action:string,monitor?:string){
  if(monitor!==undefined)pendingMonitor.value=monitor
  if(action==='start'){toggleLauncher();return}
  cancelPress();clear()
  if(!available())return
  if(isPanel&&modal.value?.open&&action==='settings'&&page.value==='settings')return
  if(action==='dock-style')openStudio(3)
  else if(action==='dock'||action==='dock-add')openPage('group',action)
  else openPage(action==='settings'?'settings':'launcher')
}
async function chooseWindow(task:Task){
  if(await activate(task) && ['windows','launcher'].includes(page.value))modal.value?.close()
}
function scrollDock(e:WheelEvent){
  const strip=e.currentTarget as HTMLElement
  if(strip.scrollWidth>strip.clientWidth && Math.abs(e.deltaY)>Math.abs(e.deltaX)){
    e.preventDefault()
    strip.scrollLeft+=e.deltaY
  }
}

async function hideDesktop(){
  modal.value?.close()
  try { await invoke('hide_desktop') } catch(e) { report(e) }
}

async function setMonitorInterval(seconds:number){
  try{const saved=await invoke<number>('set_monitor_interval',{interval:seconds});interval.value=saved;changed()}
  catch(e){report(e)}
}
async function setMonitorCardItem(key:MonitorCardItemKey,enabled:boolean){
  try{monitorCard.value={...MONITOR_CARD_DEFAULT,...await invoke<Partial<MonitorCardConfig>>('set_monitor_card_item',{key,enabled})};changed()}
  catch(e){report(e)}
}
async function refreshDisplays(){
  try{
    const payload=await invoke<{monitors:{key:string;name:string;primary:boolean;width:number;height:number;scale:number}[];config:{desktop?:string;cards?:DisplayCards}}>('display_list')
    displayMonitors.value=payload.monitors
    primaryMonitorKey.value=payload.monitors.find(m=>m.primary)?.key||''
    ;(window as any).__xstarPrimaryMonitor=primaryMonitorKey.value
    desktopPolicy.value=payload.config.desktop==='all'?'all':'primary'
    if(payload.config.cards==='per_monitor'||payload.config.cards==='shared')displayCards.value=payload.config.cards
    applyCardScope()
  }catch(e){report(e)}
}
async function refresh(){
  const [list,cfg]=await Promise.all([invoke<Plugin[]>('get_plugins'),invoke<Config>('get_config')])
  plugins.value=list
  displayCards.value=cfg.displays?.cards==='per_monitor'?'per_monitor':'shared'
  desktopPolicy.value=cfg.displays?.desktop==='all'?'all':'primary'
  cardMonitors.value=cfg.card_monitors??{}
  applyCardScope()
  hidden.value=cfg.hidden
  hiddenCards.value=cfg.hidden_cards??[]
  interval.value=cfg.interval??2
  monitorCard.value={...MONITOR_CARD_DEFAULT,...cfg.monitor_card}
  if(active('pomodoro'))void pomodoro.refresh().catch(()=>{})
  else pomodoro.clear()
  pins.value=cfg.pins
  dockAlwaysOnTop.value=cfg.dock_always_on_top
  winDAppDesktop.value=cfg.win_d_xstar_desktop!==false
  hideNativeTaskbar.value=cfg.hide_native_taskbar!==false
  if(!isPanel)desktopDockWindow.value=await invoke<boolean>('desktop_dock_visible')
  if(isPanel&&!cfg.safe_mode&&active('dock'))void refreshPortable(cfg.pins).catch(report)
  if(isPanel&&!cfg.safe_mode&&active('dock')&&cfg.pins.length)void refreshPrograms().then(()=>loadIcons(cfg.pins.map(resolvePin))).catch(report)
  cards.value=cfg.cards??[]
  if(!cfg.safe_mode&&active('apps')){
    const members=cards.value.flatMap(c=>c.apps)
    if(members.some(id=>!isFileKey(id)&&!apps.includes(id)))void refreshPrograms().catch(report)
    if(members.some(isFileKey))void refreshFiles().catch(report)
  }
  projects.value=cfg.projects
  recent.value=cfg.recent
  if(!projects.value.includes(project.value))project.value=projects.value[0]||''
  if(!tools.value.some(t=>t.id===tool.value))tool.value=tools.value[0]?.id||''
  await nextTick()
  return cfg
}
function report(e:unknown){
  if(modal.value?.open)error.value=String(e)
  else toast(String(e))
}
async function claimCard(cardId:string){
  if(isPanel||displayCards.value!=='per_monitor')return
  const monitor=activeMonitorKey.value
  if(!monitor)return
  try{
    await invoke('set_card_monitor',{cardId,monitor})
    const cfg=await invoke<Config>('get_config')
    cardMonitors.value=cfg.card_monitors??{}
    applyCardScope()
    channel.postMessage({refresh:true})
  }catch(e){report(e)}
}
type TransferCardPayload={cardId:string;frameCard?:string|null;grabX:number;grabY:number;width:number;height:number;slotHeight?:number;target?:string|null;sourceScale?:number}
async function transferCard(payload:TransferCardPayload){
  if(isPanel||displayCards.value!=='per_monitor')return {moved:false}
  try{
    const result=await invoke<{moved:boolean;target?:string;x?:number;y?:number}>('move_card_to_monitor',payload)
    if(result?.moved){
      const cfg=await refresh()
      applyCardScope()
      updateStudioTheme(cfg.theme)
      if(payload.cardId.startsWith('todo:'))await loadTodo(true).catch(report)
      channel.postMessage({refresh:true,themeChanged:true,todoReload:payload.cardId.startsWith('todo:')})
    }
    return result
  }catch(e){report(e);return {moved:false}}
}
;(window as any).xstarTransferCard=transferCard
function openStudio(tab=0){
  if(!isPanel){requestPage('studio',String(tab));return}
  void showStudio(tab).catch(report)
}
function finishStudio(applied:boolean,keepOpen=false){
  if(applied)channel.postMessage({themeChanged:true})
  if(keepOpen)return
  editing.value=false
  const next=studioNext??studioReturn,close=studioClose
  studioNext=undefined;studioClose=false
  studioReturn={page:'launcher',index:''}
  if(close){modal.value?.close();return}
  void showPage(next.page,next.index)
}
function openWallpaperManager(){
  if(!isPanel){requestPage('settings','');return}
  if(!available()&&!editing.value)return
  settingsTab.value='wallpapers'
  if(editing.value){studioClose=false;studioNext={page:'settings',index:''};leave(false);return}
  void showPage('settings','')
}
;(window as any).xstarOpenWallpaperManager=openWallpaperManager
async function showStudio(tab:number){
  if(!isPanel||editing.value)return
  const dlg=modal.value!
  const wasOpen=dlg.open&&panelOpen.value
  if(panelOpen.value&&page.value!=='studio')studioReturn={page:page.value,index:group.value}
  const cfg=await refresh()
  editing.value=true
  panelOpen.value=true;page.value='studio';group.value=String(tab);error.value=''
  await nextTick()
  const mount=studioMount.value,workshop=document.getElementById('workshop')
  if(mount&&workshop&&workshop.parentElement!==mount)mount.appendChild(workshop)
  if(!studioReady){
    initStudio(cfg.theme,value=>invoke('apply_theme',{theme:value}),(applied,keepOpen)=>finishStudio(applied,keepOpen))
    studioReady=true
  }else updateStudioTheme(cfg.theme)
  studio(tab)
  if(!wasOpen||pendingMonitor.value!==undefined){
    await native.setTitle('XStar')
    await presentPanelOnTarget()
  }
  if(!dlg.open)dlg.showModal()
}
function closeShell(){
  if(editing.value){studioClose=true;studioNext=undefined;leave(false);return}
  modal.value?.close()
}
async function switchTab(target:MainTab){
  if(!isPanel){requestPage(target,'');return}
  const index=target==='group'?(group.value||cards.value[0]?.id||'dock'):''
  if(target==='settings')settingsTab.value='desktop'
  if(target==='studio'){await showStudio(0);return}
  if(editing.value){studioNext={page:target,index};leave(false);return}
  if(!available())return
  if(panelOpen.value&&modal.value?.open&&page.value===target&&(!index||group.value===index))return
  pageHistory.value=[]
  await showPage(target,index)
}
async function run(task:()=>Promise<void>){
  if(busy.value)return
  busy.value=true;error.value=''
  try{await task()}catch(e){report(e)}finally{busy.value=false}
}
function syncDesktop(){
  channel.postMessage({state:{mode:mode.value,quiet:quiet.value,bar:barEnabled.value,style:document.body.dataset.style,accent:document.body.style.getPropertyValue('--accent'),width:innerWidth,height:innerHeight,monitor:monitorScope,layer}})
}
function toggleQuiet(){channel.postMessage({quiet:!quiet.value});modal.value?.close()}
function changed(){
  if(!isPanel)theme()
  channel.postMessage({refresh:true,themeChanged:true})
}
let pageRequest=0,filesTimer=0
async function receive({data}:MessageEvent){
  try{
    if(data.themePreview&&!isPanel){
      // The real desktop owns the cards and must consume the same live draft
      // that the independent Dock already consumes. The panel already holds the
      // draft locally; re-applying it there would rebroadcast in a tight loop.
      updateStudioTheme(data.themePreview,false)
    }
    if(data.refresh){await refresh();if(!isPanel)theme()}
    if(data.dismissCardMenu)closeCardMenu()
    if(data.dockTop!==undefined)dockAlwaysOnTop.value=!!data.dockTop
    if(data.nativeTaskbar!==undefined)hideNativeTaskbar.value=!!data.nativeTaskbar
    if(isPanel){
      if(data.state&&!editing.value){
        mode.value=data.state.mode;quiet.value=data.state.quiet;barEnabled.value=data.state.bar
        const stage=document.getElementById('stage')!
        stage.dataset.previewWidth=data.state.width;stage.dataset.previewHeight=data.state.height
        document.body.dataset.style=data.state.style
        document.body.style.setProperty('--accent',data.state.accent)
      }
      if(data.page){
        channel.postMessage({received:true})
        const request=++pageRequest
        if(data.monitor!==undefined)pendingMonitor.value=data.monitor||''
        if(data.page==='studio'){
          if(!editing.value)await showStudio(Number(data.index)||0)
          return
        }
        if(editing.value){
          studioNext={page:data.page as Page,index:data.index||''}
          leave(false)
          return
        }
        if(data.toggle&&panelOpen.value&&modal.value?.open&&page.value==='launcher'){modal.value?.close();return}
        const cfg=await refresh()
        if(request!==pageRequest)return
        safeMode.value=cfg.safe_mode
        selected.value=data.selected
        if(projects.value.includes(data.project))project.value=data.project
        if(tools.value.some(t=>t.id===data.tool))tool.value=data.tool
        if(data.toggle){pageHistory.value=[];await showPage('launcher','');return}
        await openPage(data.page,data.index)
      }
    }else{
       if(data.desktopDockReady)desktopDockWindow.value=true
      if(data.mode)setMode(data.mode)
      if(data.quiet!==undefined)quiet.value=data.quiet
      if(data.themeChanged)updateStudioTheme((await refresh()).theme)
      if(data.todoReload&&active('todo'))void loadTodo(true).catch(report)
      if(data.ready&&pendingPage){const {target,index,toggle}=pendingPage;requestPage(target,index,!!toggle)}
      if(data.received)pendingPage=undefined
    }
  }catch(e){report(e)}
}
let pendingPage:{target:Page|'studio';index:string;toggle?:boolean}|undefined
function requestPage(target:Page|'studio',index:string,toggle=false){
  pendingPage={target,index,toggle};syncDesktop()
  channel.postMessage({page:target,index,toggle,selected:selected.value,project:project.value,tool:tool.value,monitor:monitorScope})
}
if(!isPanel)watch([mode,quiet,barEnabled],syncDesktop)
onMounted(async()=>{
  try{
    channel.onmessage=receive
    window.addEventListener('pointerdown',cardMenuPointer,true)
    window.addEventListener('keydown',cardMenuKey,true)
    window.addEventListener('blur',closeCardMenu)
    window.addEventListener('resize',closeCardMenu)
    if(!isPanel)window.addEventListener('contextmenu',openDesktopAddMenu)
    void pomodoro.connect().catch(()=>{})
    listeners.push(await listen<string[]>('bar-pins',e=>{
      pins.value=e.payload
      if(isPanel&&active('dock'))void refreshPortable(e.payload).catch(report)
      if(active('dock'))void refreshPrograms().catch(report)
    }))
    listeners.push(await listen<boolean>('bar-enabled',e=>barEnabled.value=e.payload))
    listeners.push(await listen<boolean>('native-taskbar-setting',e=>hideNativeTaskbar.value=e.payload))
    listeners.push(await listen<boolean>('desktop-dock-enabled',e=>desktopDockWindow.value=e.payload))
    listeners.push(await listen<unknown>('display-config',async()=>{
      try{
        const cfg=await refresh()
        if(isPanel){applyCardScope();return}
        await refreshDisplays()
        updateStudioTheme(cfg.theme)
        if(active('todo'))void loadTodo(true).catch(report)
      }catch(e){report(e)}
    }))
    if(isPanel){
      // Only the panel owns page requests. Tauri listeners receive every
      // emitted event regardless of target, so also listening in the desktop
      // would forward the same action back and toggle the window closed.
      listeners.push(await listen<{action?:string;monitor?:string|null}|string>('open-panel',e=>{
      const payload=e.payload
      if(typeof payload==='string')openAction(payload)
      else openAction(payload?.action||'start',payload?.monitor??undefined)
    }))
      document.getElementById('workshop')!.addEventListener('mousedown',drag)
      listeners.push(await listen('panel-closed',()=>{
        if(editing.value){studioClose=true;studioNext=undefined;leave(false)}
        else modal.value?.close()
      }))
      // The panel is hidden on startup and may be shown before the desktop
      // broadcasts a page request. Load plugins/config here so navigation and
      // the plugin center never render from an empty initial state.
      try{
        const cfg=await refresh()
        safeMode.value=cfg.safe_mode
      }catch(e){report(e)}
      channel.postMessage({ready:true})
      return
    }
    if(isCardsWindow)clock=window.setInterval(()=>now.value=new Date(),1000)
    await refreshDisplays()
    const cfg=await refresh()
    applyCardScope()
    initStudio(cfg.theme,value=>invoke('apply_theme',{theme:value}))
    await start(cfg.safe_mode)
    if(!cfg.safe_mode&&isBackgroundWindow)filesTimer=window.setInterval(()=>{
      if(mode.value!=='desktop'&&!document.hidden&&active('apps')&&cards.value.some(c=>c.apps.some(isFileKey)))void refreshFiles().catch(report)
    },6000)
    if(isBackgroundWindow)listeners.push(await listen<string>('show-group',e=>{if(available()){selected.value=e.payload;openPage('windows')}}))
    if(!cfg.safe_mode&&isBackgroundWindow&&!monitorScope)await toggleKeys(keysEnabled.value).catch(report)
  }catch(e){report(e)}
})
onUnmounted(()=>{delete (window as any).xstarOpenWallpaperManager;delete (window as any).xstarTransferCard;window.removeEventListener('pointerdown',cardMenuPointer,true);window.removeEventListener('keydown',cardMenuKey,true);window.removeEventListener('blur',closeCardMenu);window.removeEventListener('resize',closeCardMenu);window.removeEventListener('contextmenu',openDesktopAddMenu);document.getElementById('workshop')?.removeEventListener('mousedown',drag);channel.close();clearInterval(clock);clearInterval(filesTimer);cancelPress();stop?.();pomodoro.disconnect();listeners.forEach(stop=>stop())})
function toggleLauncher(){
  if(!isPanel){requestPage('launcher','',true);return}
  if(editing.value){
    if(page.value==='studio'){studioNext={page:'launcher',index:''};leave(false)}
    return
  }
  if(!available())return
  if(panelOpen.value&&modal.value?.open&&page.value==='launcher'){modal.value?.close();return}
  pageHistory.value=[]
  void showPage('launcher','')
}
async function openPage(target:Page,index=''){
  if(!isPanel)return requestPage(target,index)
  if(target==='settings')settingsTab.value='desktop'
  if(target==='studio'){await showStudio(Number(index)||0);return}
  if(panelOpen.value&&modal.value?.open&&!editing.value&&(page.value!==target||group.value!==index))pageHistory.value.push({page:page.value,index:group.value})
  await showPage(target,index)
}
async function showPage(target:Page,index=''){
  if(!isPanel)return requestPage(target,index)
  if(target==='studio'){await showStudio(Number(index)||0);return}
  if(target==='todo')applyTodoRoute(index)
  const dlg=modal.value!
  const wasOpen=dlg.open&&panelOpen.value
  panelOpen.value=true;page.value=target;group.value=index;error.value=''
  await nextTick()
  if(!wasOpen||pendingMonitor.value!==undefined){
    await native.setTitle('XStar')
    await presentPanelOnTarget()
  }
  // Presenting the native window can synchronously restore/focus the WebView
  // and close a dialog that was opened before the native call. Open it after
  // the native lifecycle step and verify the final state.
  if(!dlg.open)dlg.showModal()
  if(target==='launcher')dlg.querySelector<HTMLElement>('.start-search input')?.focus()
  else if(!wasOpen)dlg.querySelector<HTMLElement>('.shell-tab.active')?.focus()
  if(target==='settings'){
    loginStart().catch(report)
    if(!safeMode.value)invoke<string[]>('hotkeys',{enabled:null}).then(keys=>shortcuts.value=keys).catch(report)
  }
  if(target==='pomodoro'&&active('pomodoro'))void pomodoro.refresh().catch(()=>{})
}
async function backPage(){
  const previous=pageHistory.value.pop()
  if(previous)await showPage(previous.page,previous.index)
}
async function saveLayout(next:Card[],fixed:string[]){
  if(busy.value)return false
  let saved=false
  await run(async()=>{
    try{await invoke('save_layout',{cards:next,pins:fixed,previous:cards.value,previousPins:pins.value})}
    catch(e){await refresh();throw e}
    cards.value=next;pins.value=fixed
    await nextTick();changed();saved=true
  })
  return saved
}
function organize(){
  openPage('group',active('apps')?cards.value[0]?.id:'dock')
}
async function addToCard(card:string,id:string|string[]){
  const ids=Array.isArray(id)?id:[id]
  const saved=await saveLayout(cards.value.map(c=>c.id!==card?c:{...c,apps:[...new Set([...c.apps,...ids])]}),pins.value)
  if(saved&&!isPanel)toast('已添加到「'+cards.value.find(c=>c.id===card)?.name+'」')
}
function renameMember(from:string,to:string){
  if(cards.value.some(c=>c.apps.includes(from)))void saveLayout(cards.value.map(c=>({...c,apps:[...new Set(c.apps.map(id=>id===from?to:id))]})),pins.value)
}
/* ============================================================
 * 桌面卡片：右键新增与移除
 * ============================================================ */
type CardKind='group'|'todo-list'|'todo-board'|'todo-calendar'|'monitor'|'ai'|'pomodoro'|'fnmusic'
type CardTypeOption={id:CardKind;label:string;icon:Component;disabled:boolean;reason?:string;added?:boolean}
type CardContextTarget={kind:'group'|'todo'|'plugin'|'clock';id:string;title:string}
type CardMenuState={mode:'card';target:CardContextTarget}|{mode:'add'}
const cardLabels:Record<CardKind,string>={group:'应用分组','todo-list':'待办列表','todo-board':'项目泳道','todo-calendar':'待办日历',monitor:'系统资源',ai:'AI 工作空间',pomodoro:'番茄时钟',fnmusic:'音乐'}
const cardMenu=ref<CardMenuState|null>(null), cardMenuPoint=ref({left:0,top:0}), cardMenuEl=ref<HTMLElement>()
const cardTypeOptions=computed<CardTypeOption[]>(()=>{
  const todoOk=active('todo')
  const groupOk=active('apps'),groupFull=cards.value.length>=12
  const pluginCard=(id:'monitor'|'ai'|'pomodoro'|'fnmusic',label:string,icon:Component):CardTypeOption=>{
    const usable=active(id),exists=usable&&!hiddenCards.value.includes(id),added=exists&&isCardVisible(id)
    return {id,label,icon,disabled:!usable||exists,reason:!usable?`${label}插件未启用`:exists&&!added?`卡片在「${cardMonitorName(id)}」桌面`:exists?'卡片已在桌面显示':undefined,added}
  }
  return [
    {id:'group',label:'应用分组',icon:Layers,disabled:!groupOk||groupFull,reason:!groupOk?'请先启用应用分组插件':groupFull?'最多可创建 12 个分组':undefined},
    {id:'todo-list',label:'待办列表',icon:ListTodo,disabled:!todoOk,reason:!todoOk?'请先启用待办事项插件':undefined},
    {id:'todo-board',label:'项目泳道',icon:Columns3,disabled:!todoOk,reason:!todoOk?'请先启用待办事项插件':undefined},
    {id:'todo-calendar',label:'待办日历',icon:CalendarDays,disabled:!todoOk,reason:!todoOk?'请先启用待办事项插件':undefined},
    pluginCard('monitor','系统资源',Activity),
    pluginCard('ai','AI 工作空间',Sparkles),
    pluginCard('pomodoro','番茄时钟',Timer),
    pluginCard('fnmusic','音乐',Music2),
  ]
})
async function showCardMenu(menu:CardMenuState,x:number,y:number){
  cardMenu.value=menu
  cardMenuPoint.value={left:x,top:y}
  await nextTick()
  const box=cardMenuEl.value?.getBoundingClientRect()
  if(box)cardMenuPoint.value={left:Math.max(6,Math.min(x,innerWidth-box.width-6)),top:Math.max(6,Math.min(y,innerHeight-box.height-6))}
}
function closeCardMenu(){cardMenu.value=null}
function canShowCardMenu(){
  return !isPanel&&!editing.value&&!document.querySelector('dialog[open],.modal-backdrop')
}
function openCardContextAt(x:number,y:number,target:CardContextTarget){
  if(!canShowCardMenu())return
  if(target.kind==='clock'&&!moveTargets.value.length)return
  void showCardMenu({mode:'card',target},x,y)
}
function openCardContext(e:MouseEvent,target:CardContextTarget){
  e.preventDefault();e.stopPropagation()
  openCardContextAt(e.clientX,e.clientY,target)
}
function todoCardMenu(payload:{id:string;title:string;x:number;y:number}){
  openCardContextAt(payload.x,payload.y,{kind:'todo',id:payload.id,title:payload.title})
}
function openDesktopAddMenu(e:MouseEvent){
  if(mode.value==='desktop'||!canShowCardMenu())return
  const el=e.target instanceof Element?e.target:null
  if(!el||el.closest('section[data-card],#clock,.todo-widget,footer,.fallback,.desktop-files,.desktop-menu,.todo-desktop-root,.todo-app'))return
  e.preventDefault();e.stopPropagation()
  void showCardMenu({mode:'add'},e.clientX,e.clientY)
}
function cardMenuOutside(e:PointerEvent){
  if(!cardMenu.value)return
  if(cardMenuEl.value?.contains(e.target as Node))return
  closeCardMenu()
}
function cardMenuPointer(e:PointerEvent){
  cardMenuOutside(e)
  if(!isPanel)channel.postMessage({dismissCardMenu:true})
}
function cardMenuKey(e:KeyboardEvent){
  if(e.key==='Escape'&&cardMenu.value){e.preventDefault();e.stopPropagation();closeCardMenu()}
}
async function addGroupCard(){
  if(!active('apps'))return toast('请先启用应用分组插件')
  if(cards.value.length>=12)return toast('最多可创建 12 个分组')
  const names=new Set(cards.value.map(c=>c.name.trim().toLowerCase()))
  let name='新分组',index=1
  while(names.has(name.toLowerCase()))name=`新分组 ${++index}`
  const created={id:crypto.randomUUID(),name,apps:[]}
  const saved=await saveLayout([...cards.value,created],pins.value)
  if(saved){
    await claimCard(`group-${created.id}`)
    toast(`已添加「${name}」卡片`)
  }
}
function addCardByType(kind:CardKind){
  const option=cardTypeOptions.value.find(item=>item.id===kind)
  if(option?.disabled){if(option.added)toast(`${option.label}卡片已在桌面显示`);else if(option.reason)toast(option.reason);return}
  if(kind==='group'){void addGroupCard();return}
  if(kind==='todo-list'||kind==='todo-board'||kind==='todo-calendar'){
    void run(async()=>{
      await loadTodo()
      const type=kind==='todo-list'?'list':kind==='todo-board'?'board':'calendar'
      const added=addWidget(type)
      await saveTodo()
      await claimCard(`todo:${added.id}`)
      toast(`已添加「${cardLabels[kind]}」卡片`)
    })
    return
  }
  void run(async()=>{
    await invoke('set_card_hidden',{id:kind,hidden:false})
    hiddenCards.value=hiddenCards.value.filter(v=>v!==kind)
    await claimCard(kind)
    channel.postMessage({refresh:true})
    toast(`已添加「${cardLabels[kind]}」卡片`)
  })
}
function addCardType(type:string){addCardByType(type as CardKind)}
function removeMenuCard(){
  const menu=cardMenu.value
  if(!menu||menu.mode!=='card')return
  const {kind,id,title}=menu.target
  closeCardMenu()
  if(kind==='group'){
    void saveLayout(cards.value.filter(c=>c.id!==id),pins.value).then(saved=>{if(saved)toast(`已移除「${title}」卡片`)})
    return
  }
  if(kind==='todo'){
    if(removeWidget(id))toast(`已移除「${title}」卡片`)
    return
  }
  void run(async()=>{
    await invoke('set_card_hidden',{id,hidden:true})
    hiddenCards.value=[...new Set([...hiddenCards.value,id])]
    channel.postMessage({refresh:true})
    toast(`已移除「${title}」卡片`)
  })
}
function cardMoveSize(target:CardContextTarget,selector:string){
  if(target.kind==='clock'){
    const clock=document.querySelector('#clock')
    const time=clock?.querySelector('time')?.getBoundingClientRect()
    const date=clock?.querySelector('#date')
    let dateRect:DOMRect|undefined
    if(date){
      const range=document.createRange();range.selectNodeContents(date);dateRect=range.getBoundingClientRect()
    }
    const width=Math.max(time?.width||0,dateRect?.width||0)
    const height=time&&dateRect?dateRect.bottom-time.top:Math.max(time?.height||0,dateRect?.height||0)
    if(width>0&&height>0)return {width:Math.min(innerWidth,Math.ceil(width)+32),height:Math.min(innerHeight,Math.ceil(height)+12)}
  }
  const rect=document.querySelector(selector)?.getBoundingClientRect()
  return {width:Math.max(40,rect?.width||280),height:Math.max(40,rect?.height||180)}
}
async function moveMenuCard(targetKey:string){
  const menu=cardMenu.value
  if(!menu||menu.mode!=='card')return
  const target=menu.target
  closeCardMenu()
  const isTodo=target.kind==='todo'
  const cardId=isTodo?`todo:${target.id}`:target.kind==='group'?`group-${target.id}`:target.id
  const frameCard=isTodo?null:cardId
  const selector=isTodo?`.todo-widget[data-widget-card="${target.id}"]`:`[data-card="${frameCard}"]`
  const {width,height}=cardMoveSize(target,selector)
  const result=await transferCard({cardId,frameCard,grabX:width/2,grabY:height/2,width,height,slotHeight:height,target:targetKey,sourceScale:devicePixelRatio||1})
  if(result?.moved)toast(`已移动到「${displayMonitors.value.find(m=>m.key===targetKey)?.name||'另一桌面'}」`)
}
function changePlugin(p:Plugin,remove=false){
  if(remove&&!confirm(`卸载「${p.name}」并清除该插件的设置？`))return
  const op=remove?'remove':p.blocked||!p.installed?'install':p.enabled?'disable':'enable'
  run(async()=>{await invoke('set_plugin',{id:p.id,op});await refresh();changed()})
}
function launch(name:string){
  run(async()=>{await launchProgram(name);modal.value?.close()})
}
function addProject(){
  const path=newPath.value.trim()
  run(async()=>{await invoke('add_project',{path});project.value=path;newPath.value='';await refresh()})
}
function launchAi(){
  run(async()=>{
    await invoke('launch_ai',{request:{project:project.value,tool:tool.value}})
    modal.value?.close();await refresh();changed()
  })
}
let press:number|undefined, origin=[0,0], held=false
function cancelPress(){clearTimeout(press);press=undefined}
function beginPress(e:PointerEvent){
  if(e.button!==0||!e.isPrimary)return
  cancelPress();held=false;origin=[e.clientX,e.clientY]
  press=window.setTimeout(()=>{held=true;openPage('group','dock')},550)
}
function movePress(e:PointerEvent){if(Math.hypot(e.clientX-origin[0],e.clientY-origin[1])>9)cancelPress()}
function consumePress(e:MouseEvent){if(held&&e.detail){held=false;e.preventDefault();e.stopPropagation()}}
</script>

<template>
  <template v-if="!isPanel||editing">
  <template v-if="showBackgroundLayer">
  <DesktopFiles v-if="!isPanel&&isBackgroundWindow&&mode==='desktop'" :cards="active('apps')?cards:[]" :show-items="desktopItemsVisible" :card-types="cardTypeOptions" @add="addToCard" @rename="renameMember" @add-card="addCardType" :quiet="quiet" @toggle-quiet="quiet=!quiet" @toggle-items="toggleDesktopItems" @organize="organize" @settings="openPage('settings')" @studio="openStudio" @hide="hideDesktop" @error="report"/>
  </template>
  <template v-if="showCardLayer">
  <TodoDesktop v-if="!isPanel&&active('todo')" :quiet="quiet" @open-page="index=>requestPage('todo',index)" @card-menu="todoCardMenu"/>
  <main :class="{quiet}">
    <div id="clock" data-card="clock" @contextmenu.prevent.stop="openCardContext($event,{kind:'clock',id:'clock',title:'时钟'})"><template v-if="active('clock')&&isCardVisible('clock')">
      <time>{{now.toTimeString().slice(0,5)}}</time>
      <div id="date">{{now.toLocaleDateString('zh-CN',{month:'long',day:'numeric',weekday:'long'}).replace('星期','   星期')}}</div>
    </template></div>
    <div class="left"><template v-if="active('apps')">
      <template v-for="card in visibleCards" :key="card.id">
      <section :data-card="'group-'+card.id" :data-title="card.name" class="desk-card-scale" @contextmenu.prevent.stop="openCardContext($event,{kind:'group',id:card.id,title:card.name})">
        <div class="card-fill">
        <h3><Layers/><span :title="card.name">{{card.name}}</span><button :aria-label="'管理'+card.name" @click="openPage('group',card.id)"><Ellipsis/></button></h3>
        <div class="grid group-apps">
          <button v-for="a in card.apps" :key="a" :title="programName(a)" @click="launch(a)"><ProgramIcon :id="a"/><span>{{programName(a)}}</span></button>
          <button v-if="!card.apps.length" class="empty-card-add" @click="openPage('group',card.id)"><Plus/>添加项目</button>
        </div>
        <button class="card-grip" aria-label="调整分组大小" title="拖动调整大小，或按方向键调整"></button>
        </div>
      </section>
      <i aria-hidden="true" class="card-space"></i>
      </template>
    </template></div>
    <div class="right">
      <section v-if="cardShown('monitor')" data-card="monitor" class="desk-card-scale" @contextmenu.prevent.stop="openCardContext($event,{kind:'plugin',id:'monitor',title:'系统资源'})">
        <div class="card-fill">
        <h3><Activity/>系统资源<button aria-label="资源详情" @click="openPage('metrics')"><Ellipsis/></button></h3>
        <div class="card-body"><MonitorCard :snapshot="monitorSnapshot" :history="monitorHistory" :config="monitorCard"/></div>
        <button class="card-grip" aria-label="调整系统资源卡片大小"></button>
        </div>
      </section>
      <i v-if="cardShown('monitor')" aria-hidden="true" class="card-space"></i>
      <section v-if="cardShown('ai')" data-card="ai" class="desk-card-scale" @contextmenu.prevent.stop="openCardContext($event,{kind:'plugin',id:'ai',title:'AI 工作空间'})">
        <div class="card-fill">
        <h3><Sparkles/>AI 工作空间<button aria-label="新建会话" @click="openPage('ai')"><Plus/></button></h3>
        <div class="card-body"><button v-for="[path,id] in sessions" :key="path+id" class="session" :title="path" @click="project=path;tool=id;openPage('ai')">
          <span :class="['tool',id==='codex'?'t1':'t0']"><component :is="id==='codex'?Hexagon:SquareTerminal"/></span>
          <span>{{nameOf(id)}}<small>{{path.split(/[\\/]/).pop()||path}}</small></span><ArrowUpRight/>
        </button>
        <p v-if="!sessions.length" class="empty-sessions">暂无最近会话</p>
        <button class="new" @click="openPage('ai')"><Plus/>新建会话</button></div>
        <button class="card-grip" aria-label="调整 AI 卡片大小"></button>
        </div>
      </section>
      <i v-if="cardShown('ai')" aria-hidden="true" class="card-space"></i>
       <PomodoroDesktop v-if="cardShown('pomodoro')" :quiet="quiet" @open-page="openPage('pomodoro')" @contextmenu.prevent.stop="openCardContext($event,{kind:'plugin',id:'pomodoro',title:'番茄时钟'})"/>
       <i v-if="cardShown('pomodoro')" aria-hidden="true" class="card-space"></i>
       <FnMusicDesktop v-if="cardShown('fnmusic')" :quiet="quiet" @open-page="openPage('fnmusic')" @contextmenu.prevent.stop="openCardContext($event,{kind:'plugin',id:'fnmusic',title:'音乐'})"/>
       <i v-if="cardShown('fnmusic')" aria-hidden="true" class="card-space"></i>
    </div>
  </main>
  </template>
  <template v-if="showBackgroundLayer">
   <footer v-if="active('dock')&&!barEnabled&&!desktopDockWindow" aria-label="Dock" @pointerdown="beginPress" @pointerup="cancelPress" @pointercancel="cancelPress" @pointerleave="cancelPress" @pointermove="movePress" @click.capture="consumePress" @contextmenu.prevent="menu()" @mouseenter="focusDock">
    <template v-for="slot in footerLogoSlots" :key="slot.id">
     <button v-if="slot.kind==='launcher'" data-action="launcher" class="launcher" aria-label="应用启动台" title="打开或关闭开始窗口" @pointerdown="startDockDrag" @click="toggleLauncher" v-html="brand"></button>
     <em v-else-if="slot.kind==='divider'" aria-hidden="true"></em>
     <div v-else class="pinned" @wheel="scrollDock">
      <template v-for="item in slot.items" :key="item.key">
        <em v-if="footerItemDivider(item)" aria-hidden="true"></em>
         <button class="dock-item" :data-dock-key="item.pinned?item.key:undefined" :class="{running:item.windows.length,foreground:item.windows.some(w=>w.active),attention:item.windows.some(w=>w.alerting),dragging:reorder?.key===item.key}" :aria-grabbed="reorder?.key===item.key"
          :title="dockHoverLabel(item)" :aria-label="dockLabel(item)" :aria-haspopup="item.windows.length>1?'dialog':undefined" @pointerdown.stop="beginDockReorder($event,item)" @mouseenter="preview($event,item.windows[0])" @mouseleave="clear" @click="clickDock(item)" @contextmenu.prevent.stop="menu(item)">
          <ProgramIcon v-if="item.pinned&&item.id" :id="item.id"/>
          <span v-else class="app native-icon">
            <img v-if="icons.get(item.key)" :src="icons.get(item.key)" alt="" draggable="false">
            <Folder v-else-if="item.name==='文件资源管理器'"/>
            <span v-else class="initial">{{item.name.slice(0,1).toUpperCase()}}</span>
          </span>
          <span v-if="item.windows.length>1" class="window-count" aria-hidden="true">{{item.windows.length}}</span>
        </button>
      </template>
     </div>
    </template>
  </footer>
   <button v-else-if="!barEnabled&&!desktopDockWindow" class="fallback" data-action="launcher" aria-label="应用启动台" title="打开或关闭开始窗口" @click="toggleLauncher" v-html="brand"></button>
  </template>
  </template>
  <Teleport v-if="isPanel" to="body">
    <dialog ref="modal" class="app-shell" :class="{'sidebar-collapsed':sidebarCollapsed}" :style="{'--shell-sidebar-width':sidebarWidth+'px'}" :data-page="page" aria-label="XStar" @close="closed" @cancel="cancelPage" @mousedown="drag">
      <i v-for="edge in edges" :key="edge" class="resize-edge" :data-edge="edge" aria-hidden="true" @mousedown.left.stop.prevent="native.startResizeDragging(edge).catch(report)"></i>
      <header class="shell-nav">
        <div class="shell-brand" aria-hidden="true"><span class="shell-logo" v-html="brand"></span><b>XStar</b></div>
        <button v-if="pageHistory.length" class="shell-back" type="button" aria-label="返回上一页" title="返回上一页" @click="backPage"><ChevronLeft/></button>
        <span class="shell-title" aria-hidden="true">XStar · {{titles[page]}}</span>
        <button class="shell-close" type="button" aria-label="关闭" title="关闭 (Esc)" @click="closeShell"><X/></button>
      </header>
      <div class="shell-frame">
        <aside class="shell-sidebar" aria-label="侧边导航">
          <nav class="shell-tabs" role="tablist" aria-label="主导航">
            <button v-for="tab in navTabs" :key="tab.id" class="shell-tab" :class="{active:activeTab===tab.id}" type="button" role="tab" :aria-selected="activeTab===tab.id" :aria-label="sidebarCollapsed?tab.label:undefined" :title="sidebarCollapsed?tab.label:undefined" @click="switchTab(tab.id)">
              <component :is="tab.icon"/><span class="shell-tab-label">{{tab.label}}</span>
            </button>
          </nav>
          <button class="shell-collapse" type="button" :aria-label="sidebarCollapsed?'展开侧栏':'收起侧栏'" :title="sidebarCollapsed?'展开侧栏':'收起侧栏'" :aria-expanded="!sidebarCollapsed" @click="toggleSidebar">
            <PanelLeftOpen v-if="sidebarCollapsed"/><PanelLeftClose v-else/>
            <span>收起侧栏</span>
          </button>
        </aside>
        <div v-if="!sidebarCollapsed" class="shell-resizer" :class="{dragging:sidebarResizing}" role="separator" aria-orientation="vertical" aria-label="调整侧边栏宽度" :aria-valuenow="sidebarWidth" :aria-valuemin="SIDEBAR_MIN" :aria-valuemax="SIDEBAR_MAX" tabindex="0" title="拖动调整侧边栏宽度，双击恢复默认" @pointerdown="startSidebarResize" @dblclick="resetSidebarWidth" @keydown="sidebarResizeKey"></div>
        <div class="shell-body" :data-page="page">
        <div v-if="nestedPage" class="shell-subhead">
          <button v-if="pageHistory.length" class="page-back" aria-label="返回上一页" title="返回上一页" @click="backPage"><ChevronLeft/></button>
          <component :is="pageIcons[page]"/><b>{{titles[page]}}</b>
          <small v-if="pageHistory.length">已打开 {{pageHistory.length}} 层</small>
        </div>
        <template v-if="page==='launcher'">
          <StartMenu v-if="panelOpen&&!safeMode" :items="items" :dock="active('dock')" :cards="cards" :can-edit="active('apps')" :saving="busy" @pin-dock="(id,fixed)=>run(()=>setPin(id,fixed))" @manage="organize" @add="addToCard" @done="closeShell" @error="report" @activate="chooseWindow"/>
          <p v-if="safeMode" class="shell-note">安全模式 · 应用和文件搜索已暂停</p>
        </template>
        <template v-else-if="page==='group'">
          <GroupManager v-if="panelOpen" :key="group" :initial="group" :cards="cards" :pins="pins" :can-edit="active('apps')" :dock="active('dock')" :busy="busy" :save="saveLayout" @customize="openStudio(3)" @plugins="openPage('plugins')" @done="closeShell"/>
        </template>
        <div v-else-if="page==='windows'" class="panel-content">
          <small>{{chosen?.name}} · {{choices.length}} 个窗口</small>
          <button v-for="task in choices" :key="task.hwnd" class="path task-choice" :title="task.title" @mouseenter="preview($event,task)" @mouseleave="clear" @click="chooseWindow(task)">
            <span>{{task.title}}</span><small v-if="task.minimized">已最小化</small><ChevronRight/>
          </button>
          <p v-if="!choices.length">所有窗口都已关闭</p>
        </div>
        <div v-else-if="page==='metrics'" class="panel-content monitor-host">
          <MonitorPage v-if="active('monitor')" :snapshot="monitorSnapshot" :history="monitorHistory" :interval="interval" :monitor-status="monitorStatus" :monitor-error="monitorError" @interval="setMonitorInterval"/>
          <p v-else class="shell-note">系统资源插件未启用</p>
        </div>
        <div v-else-if="page==='ai'" class="panel-content">
          <p>工作目录</p>
          <button v-for="p in projects" :key="p" class="path" :class="{chosen:project===p}" @click="project=p"><Folder/>{{p}}</button>
          <form @submit.prevent="addProject"><input v-model="newPath" required placeholder="输入项目路径" aria-label="项目路径"><button aria-label="添加项目"><Plus/></button></form>
          <p>编程工具</p>
          <div class="choices"><button v-for="t in tools" :key="t.id" :class="{active:tool===t.id}" @click="tool=t.id">{{t.name}}</button>
            <button v-if="!tools.length" @click="openPage('plugins')">去启用适配器</button></div>
          <p>将在所选目录中启动本地工具，请仅打开可信项目。</p>
          <button v-if="tools.length" class="new" :disabled="!project||busy" @click="launchAi"><Terminal/>启动会话</button>
        </div>
        <TodoPage v-else-if="panelOpen&&page==='todo'&&active('todo')"/>
        <p v-else-if="page==='todo'" class="shell-note">待办插件未启用，请前往插件中心启用。</p>
         <PomodoroPage v-else-if="panelOpen&&page==='pomodoro'&&active('pomodoro')"/>
         <p v-else-if="page==='pomodoro'" class="shell-note">番茄时钟插件未启用，请前往插件中心启用。</p>
         <FnMusicPage v-else-if="panelOpen&&page==='fnmusic'&&active('fnmusic')"/>
         <p v-else-if="page==='fnmusic'" class="shell-note">飞牛音乐插件未启用，请前往插件中心启用。</p>
        <ControlCenter v-else-if="panelOpen&&(page==='plugins'||page==='settings')" :key="page" :page="page" :plugins="plugins" :safe="safeMode" :mode="mode" :bar="barEnabled" :dock="active('dock')" :dock-top="dockAlwaysOnTop" :win-d-app-desktop="winDAppDesktop" :hide-native-taskbar="hideNativeTaskbar" :quiet="quiet" :interval="interval" :monitor-card="monitorCard" :busy="busy" :keys="keysEnabled" :shortcuts="shortcuts" :auto="autoStart" :initial-tab="settingsTab"
            @plugin="changePlugin" @mode="v=>channel.postMessage({mode:v})" @bar="run(()=>toggleBar(!barEnabled))" @dock-top="run(async()=>{const next=!dockAlwaysOnTop;await invoke('set_dock_always_on_top',{enabled:next});dockAlwaysOnTop=next;channel.postMessage({dockTop:next})})" @win-d-app-desktop="run(async()=>{const next=!winDAppDesktop;await invoke('set_win_d_xstar_desktop',{enabled:next});winDAppDesktop=next})" @hide-native-taskbar="run(async()=>{const next=!hideNativeTaskbar;await invoke('set_hide_native_taskbar',{enabled:next});hideNativeTaskbar=next;channel.postMessage({nativeTaskbar:next})})" @keys="run(()=>toggleKeys(!keysEnabled))" @auto="run(()=>loginStart(!autoStart))" @system="systemPanel" @studio="openStudio" @quiet="toggleQuiet" @hide="hideDesktop" @page="openPage" @interval="setMonitorInterval" @monitor-card-item="setMonitorCardItem" @exit-safe="exitSafeMode"/>
        <div ref="studioMount" class="shell-studio-slot" v-show="page==='studio'"></div>
        <p v-if="error" class="shell-error" role="alert">{{error}}</p>
        </div>
      </div>
    </dialog>
  </Teleport>
  <Teleport v-if="!isPanel" to="body">
    <div v-if="cardMenu" ref="cardMenuEl" class="desktop-menu desktop-card-menu" :class="{'card-menu-add':cardMenu.mode==='add'}" role="menu" :aria-label="cardMenu.mode==='card'?'卡片操作':'添加卡片'" :style="{left:cardMenuPoint.left+'px',top:cardMenuPoint.top+'px'}" @click="closeCardMenu" @contextmenu.prevent>
      <template v-if="cardMenu.mode==='card'">
        <div class="card-menu-head"><span>卡片</span><b :title="cardMenu.target.title">{{cardMenu.target.title}}</b></div>
        <button v-if="cardMenu.target.kind!=='clock'" type="button" role="menuitem" @click.stop="removeMenuCard"><Trash2/><span>移除卡片</span></button>
        <template v-if="moveTargets.length">
          <div class="card-menu-head"><b>移动到桌面</b></div>
          <button v-for="m in moveTargets" :key="m.key" type="button" role="menuitem" @click.stop="moveMenuCard(m.key)"><Monitor/><span>{{m.name||m.key}}<small v-if="m.primary">主屏</small></span></button>
        </template>
      </template>
      <template v-else>
        <div class="card-menu-head"><b>添加卡片</b></div>
        <button v-for="item in cardTypeOptions" :key="item.id" type="button" role="menuitem" :disabled="item.disabled" :title="item.reason||item.label" @click.stop="addCardByType(item.id);closeCardMenu()">
          <component :is="item.icon"/><span>{{item.label}}</span><kbd v-if="item.added">✓</kbd>
        </button>
      </template>
    </div>
  </Teleport>
</template>
