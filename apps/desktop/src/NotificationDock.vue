<script setup lang="ts">
import {computed,nextTick,onMounted,onUnmounted,ref,watch} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen,type UnlistenFn} from '@tauri-apps/api/event'
import {getCurrentWindow,currentMonitor,primaryMonitor} from '@tauri-apps/api/window'
import {PhysicalPosition} from '@tauri-apps/api/dpi'
import {Bell,ChevronDown,ChevronUp,Pause,Play,SkipBack,SkipForward,X} from 'lucide-vue-next'
import {useFnMusic} from './fnmusic'

type TrayIcon={id:string;name:string;detail:string;available:boolean;icon:string;pid:number;blank:boolean;hidden:boolean;pinned:boolean;app_key:string}
type NotificationItem={id:string;source:'balloon'|'toast'|string;app:string;app_id:string;title:string;body:string;icon:string;level:string;created:number;silent:boolean}
type DockState={tray:TrayIcon[];notifications:NotificationItem[];dnd:boolean;tray_active:boolean}
type DockTheme={trayDockEdge?:number;trayDockStyle?:number;trayDockColor?:string;trayDockSize?:number;trayDockOpacity?:number;trayDockBlur?:number;trayDockRadius?:number;trayDockBorder?:number;trayDockShadow?:number;trayDockGap?:number;trayDockOffset?:number;trayDockInset?:number;trayDockX?:number;trayDockY?:number;trayDockOrder?:string[]}
type AnchorState={monitor_key:string;edge:number;offset:number;inset:number;free:boolean;x:number|null;y:number|null}
type BarSection='panel'|'tray'|'music'|'clock'|'bell'
const BAR_SECTIONS:BarSection[]=['panel','tray','music','clock','bell']
function normalizeBarOrder(value:unknown):BarSection[]{
  const order:BarSection[]=[]
  if(Array.isArray(value)){
    for(const raw of value){
      const id=String(raw) as BarSection
      if(BAR_SECTIONS.includes(id)&&!order.includes(id))order.push(id)
    }
  }
  for(const id of BAR_SECTIONS)if(!order.includes(id))order.push(id)
  return order
}

const rootEl=ref<HTMLElement|null>(null)
const tray=ref<TrayIcon[]>([])
const history=ref<NotificationItem[]>([])
const visible=ref<NotificationItem[]>([])
const dnd=ref(false)
const trayActive=ref(true)
const panelOpen=ref(false)
const error=ref('')
const theme=ref<DockTheme>({})
const dragging=ref(false)
const hoveredTrayId=ref('')
const popupHeld=ref(false)
const alertingTrayIds=ref<Set<string>>(new Set())
const reorderKey=ref('')
const sectionReordering=ref<BarSection|''>('')
const barOrder=ref<BarSection[]>(BAR_SECTIONS.slice())
type ReorderGhost={kind:'tray'|'section';item?:TrayIcon;label?:string;x:number;y:number}
const reorderGhost=ref<ReorderGhost|undefined>()
const native=getCurrentWindow()
const channel=new BroadcastChannel('xstar-pages')
const music=useFnMusic()
const musicSession=ref(false)
const showMusic=computed(()=>music.playing.value||musicSession.value)
const clockText=ref(''),clockTitle=ref(''),clockIso=ref('')
let clockTimer=0
function updateClock(){
  const now=new Date()
  const text=`${String(now.getHours()).padStart(2,'0')}:${String(now.getMinutes()).padStart(2,'0')}`
  if(text===clockText.value&&clockTitle.value)return
  clockText.value=text
  clockIso.value=`${now.getFullYear()}-${String(now.getMonth()+1).padStart(2,'0')}-${String(now.getDate()).padStart(2,'0')}T${String(now.getHours()).padStart(2,'0')}:${String(now.getMinutes()).padStart(2,'0')}`
  try{clockTitle.value=now.toLocaleDateString('zh-CN',{year:'numeric',month:'long',day:'numeric',weekday:'long'})}
  catch{clockTitle.value=clockIso.value}
}
watch(()=>music.playing.value,playing=>{
  if(playing)musicSession.value=true
},{immediate:true})

const POPUP_OWNER='notification-dock'
const shownIds=new Set<string>()
const timerRemaining=new Map<string,number>()
const timers=new Map<string,number>()
const stops:UnlistenFn[]=[]
let trayTimer=0,resizeTimer=0,resizeFrame=0,observer:ResizeObserver|undefined
let initialized=false,lastSize=''
let trayHoverShow=0,trayHideTimer=0,popupShown=false,popupSeq=0,popupTrayId=''
let popupNode:HTMLElement|null=null
let nativeTrayId=''
let nativePopupSeq=0
let suppressClick=false
type DockDrag={pointerId:number;node:HTMLElement;finish:()=>Promise<void>}
let dragState:DockDrag|undefined
type TrayReorder={pointerId:number;id:string;node:HTMLElement;end:(event:PointerEvent)=>void}
let reorderState:TrayReorder|undefined
type SectionReorder={pointerId:number;section:BarSection;node:HTMLElement;end:(event:PointerEvent)=>void}
let sectionReorderState:SectionReorder|undefined

const clampNumber=(value:number|undefined,fallback:number,min:number,max:number)=>typeof value==='number'&&Number.isFinite(value)?Math.min(max,Math.max(min,value)):fallback
const trayValues=computed(()=>{
  const t=theme.value
  return {
    accent:/^#[0-9a-f]{6}$/i.test(t.trayDockColor||'')?t.trayDockColor!:'#b9a8ff',
    size:Math.round(clampNumber(t.trayDockSize,36,10,72)),
    opacity:Math.round(clampNumber(t.trayDockOpacity,92,0,100)),
    blur:Math.round(clampNumber(t.trayDockBlur,24,0,48)),
    radius:Math.round(clampNumber(t.trayDockRadius,20,0,36)),
    border:Math.round(clampNumber(t.trayDockBorder,20,0,100)),
    shadow:Math.round(clampNumber(t.trayDockShadow,36,0,80)),
    gap:Math.round(clampNumber(t.trayDockGap,4,0,16)),
  }
})
const pinnedTray=computed(()=>tray.value.filter(item=>item.pinned))
const styleVars=computed(()=>{
  const v=trayValues.value
  const count=pinnedTray.value.length
  // Only pinned icons are shown, so the bar hugs the actual content instead of
  // reserving room for hidden icons. 126px covers the 24px root side padding,
  // 16px bar padding, borders, three 5px gaps, divider, bell and toggle.
  const iconSpan=count?v.size*count+v.gap*Math.max(0,count-1):80
  // Keep the bell and expand buttons clickable while scaling them with the
  // tray icons. 126px of non-icon space is the old fixed layout at size 24;
  // replacing the two 34px buttons with the computed action size keeps the
  // bar hugging its content at every icon size.
  const action=Math.max(22,Math.min(64,Math.round(v.size+10)))
  const musicButton=Math.max(24,Math.min(42,Math.round(v.size*0.86)))
  const musicSpan=showMusic.value?musicButton*3+4+5:0
  const width=Math.max(150,Math.min(840,Math.round(iconSpan+63+action*2+46+musicSpan)))
  // Toasts need enough room to show the app name, title and body without
  // getting squeezed into the (potentially very narrow) dock bar. Keep the bar
  // at its own width and shift it inside the wider shell so it stays pinned to
  // the same screen edge while a toast is visible.
  const shell=Math.max(width,visible.value.length?380:width)
  const t=theme.value
  const free=typeof t.trayDockX==='number'&&Number.isFinite(t.trayDockX)&&typeof t.trayDockY==='number'&&Number.isFinite(t.trayDockY)
  const edge=Math.round(clampNumber(t.trayDockEdge,0,0,3))
  const ratio=free||edge===2?0:edge===3?1:clampNumber(t.trayDockOffset,100,0,100)/100
  return {
    '--accent':v.accent,
    '--tray-size':`${v.size}px`,
    '--tray-action':`${action}px`,
    '--nd-music-btn':`${musicButton}px`,
    '--tray-opacity':`${v.opacity}%`,
    '--tray-blur':`${v.blur}px`,
    '--tray-radius':`${v.radius}px`,
    '--tray-border':`${v.border}%`,
    '--tray-shadow':`${v.shadow}%`,
    '--tray-gap':`${v.gap}px`,
    '--nd-width':`${shell}px`,
    '--nd-bar-width':`${width-24}px`,
    '--nd-bar-shift':`${(shell-width)*ratio}px`,
  }
})
const bgClear=computed(()=>trayValues.value.opacity<=0)
const styleIndex=computed(()=>Math.round(clampNumber(theme.value.trayDockStyle,0,0,4)))
const anchorEdge=computed(()=>Math.round(clampNumber(theme.value.trayDockEdge,0,0,3)))
function anchorParams(){
  const t=theme.value
  const free=typeof t.trayDockX==='number'&&Number.isFinite(t.trayDockX)&&typeof t.trayDockY==='number'&&Number.isFinite(t.trayDockY)
  return {
    edge:Math.round(clampNumber(t.trayDockEdge,0,0,3)),
    offset:clampNumber(t.trayDockOffset,100,0,100),
    inset:clampNumber(t.trayDockInset,12,0,80),
    x:free?Math.round(t.trayDockX!):null,
    y:free?Math.round(t.trayDockY!):null,
  }
}
function pixelRatio(){return Math.max(0.5,Math.min(4,window.devicePixelRatio||1))}
function applyAnchorState(state:AnchorState|null|undefined){
  if(!state)return
  const cur=theme.value
  const next:DockTheme={...cur,trayDockEdge:state.edge,trayDockOffset:state.offset,trayDockInset:state.inset}
  if(state.free&&state.x!=null&&state.y!=null){next.trayDockX=state.x;next.trayDockY=state.y}
  else{delete next.trayDockX;delete next.trayDockY}
  const changed=cur.trayDockEdge!==next.trayDockEdge||cur.trayDockOffset!==next.trayDockOffset||cur.trayDockInset!==next.trayDockInset||cur.trayDockX!==next.trayDockX||cur.trayDockY!==next.trayDockY
  if(changed)theme.value=next
}
async function syncAnchor(){
  try{applyAnchorState(await invoke<AnchorState>('notification_dock_anchor_state'))}catch{/* window may be starting */ }
}
function appTerms(value:string){
  const lower=(value||'').toLowerCase().trim()
  if(!lower)return [] as string[]
  const terms=new Set<string>([lower])
  const file=lower.split(/[\\/]/).pop()||''
  if(file){terms.add(file);const stem=file.replace(/\.exe$/,'');if(stem)terms.add(stem)}
  return [...terms].filter(term=>term.length>=2)
}
function notificationMatchesTray(item:TrayIcon,note:NotificationItem){
  const itemTerms=new Set<string>()
  for(const value of [item.name,item.detail,item.app_key.replace(/^exe:/,'')])for(const term of appTerms(value))itemTerms.add(term)
  const noteTerms=[...appTerms(note.app),...appTerms(note.app_id)]
  return noteTerms.some(noteTerm=>[...itemTerms].some(itemTerm=>itemTerm===noteTerm||(itemTerm.length>=3&&noteTerm.length>=3&&(itemTerm.includes(noteTerm)||noteTerm.includes(itemTerm)))))
}
function trayTitle(item:TrayIcon){
  const base=item.name||item.detail||'托盘应用'
  const notes=history.value.filter(note=>notificationMatchesTray(item,note)).slice(0,3)
  if(!notes.length)return base
  return `${base}\n${notes.map(note=>`${note.title}${note.body?`：${note.body}`:''}`).join('\n')}`
}
function trayNotes(item:TrayIcon){
  return history.value.filter(note=>notificationMatchesTray(item,note)).slice(0,8)
}
function markAlerting(list:TrayIcon[]){
  const next=new Set(alertingTrayIds.value)
  const live=new Set(list.map(item=>item.id))
  for(const id of [...next])if(!live.has(id))next.delete(id)
  for(const item of list)if(item.blank)next.add(item.id)
  if(next.size!==alertingTrayIds.value.size||[...next].some(id=>!alertingTrayIds.value.has(id)))alertingTrayIds.value=next
}
function clearAlerting(id:string){
  if(!alertingTrayIds.value.has(id))return
  const next=new Set(alertingTrayIds.value);next.delete(id);alertingTrayIds.value=next
}
function hasTrayHover(item:TrayIcon){
  return trayNotes(item).length>0||alertingTrayIds.value.has(item.id)
}
function trayPopupPayload(item:TrayIcon){
  const messages=trayNotes(item)
  const alerting=alertingTrayIds.value.has(item.id)||messages.length>0
  return {
    kind:'tray',
    name:item.name||item.detail||'托盘应用',
    app:item.name,
    alerting,
    messages,
    windows:[],
    accent:trayValues.value.accent,
    hint:alerting?'该应用有新消息，点击托盘图标打开应用':undefined,
  }
}
async function trayPopupAnchor(node:HTMLElement){
  const rect=node.getBoundingClientRect(),scale=pixelRatio()
  if(!rect.width||!rect.height)return null
  // Anchor bar icons vertically to the whole bar so the card opens beyond the
  // bar edge instead of covering the Dock body.
  const bar=node.closest<HTMLElement>('.nd-bar')?.getBoundingClientRect()
  const top=bar?bar.top:rect.top
  const height=bar?bar.height:rect.height
  const pos=await native.outerPosition()
  return {
    x:Math.round(pos.x+rect.left*scale),
    y:Math.round(pos.y+top*scale),
    width:Math.round(rect.width*scale),
    height:Math.round(height*scale),
    scale,
  }
}
async function showTrayPopup(item:TrayIcon,node:HTMLElement){
  const seq=++popupSeq
  try{
    const anchor=await trayPopupAnchor(node)
    if(!anchor||seq!==popupSeq)return
    await invoke('dock_popup_show',{payload:trayPopupPayload(item),anchor,owner:POPUP_OWNER})
    if(seq===popupSeq){popupShown=true;popupTrayId=item.id;popupNode=node}
    else if(!popupShown)void invoke('dock_popup_hide').catch(()=>{})
  }catch{/* Hover details are optional; never cover the tray icons with an error. */}
}
function closeNativeTrayPopup(){
  nativePopupSeq++
  if(!nativeTrayId)return
  nativeTrayId=''
  void invoke('tray_native_popup',{id:'',open:false}).catch(()=>{})
}
function hideTrayPopup(force=false){
  if(trayHoverShow){window.clearTimeout(trayHoverShow);trayHoverShow=0}
  if(!popupShown){popupSeq++;if(force)closeNativeTrayPopup();return}
  if(!force&&popupHeld.value)return
  popupSeq++
  popupShown=false;popupTrayId='';popupNode=null
  void invoke('dock_popup_hide').catch(()=>{})
  if(force)closeNativeTrayPopup()
}
async function tryNativeTrayPopup(item:TrayIcon,node:HTMLElement){
  if(trayNotes(item).length)return false
  const anchor=await trayPopupAnchor(node)
  if(!anchor)return false
  const seq=++nativePopupSeq
  try{
    const shown=await invoke<boolean>('tray_native_popup',{id:item.id,open:true,anchor})
    if(!shown)return false
    const stillHovering=seq===nativePopupSeq&&hoveredTrayId.value===item.id&&!panelOpen.value
    if(!stillHovering){
      void invoke('tray_native_popup',{id:item.id,open:false}).catch(()=>{})
      return false
    }
    nativeTrayId=item.id
    return true
  }catch{return false}
}
function cancelTrayHide(){
  if(trayHideTimer){window.clearTimeout(trayHideTimer);trayHideTimer=0}
}
function trayHover(event:MouseEvent,item:TrayIcon){
  if(panelOpen.value||reorderKey.value)return
  cancelTrayHide()
  if(nativeTrayId&&nativeTrayId!==item.id)closeNativeTrayPopup()
  hoveredTrayId.value=item.id
  if(nativeTrayId===item.id)return
  if(trayHoverShow){window.clearTimeout(trayHoverShow);trayHoverShow=0}
  if(!hasTrayHover(item)){
    if(popupShown)hideTrayPopup(true)
    else closeNativeTrayPopup()
    return
  }
  const node=event.currentTarget as HTMLElement
  trayHoverShow=window.setTimeout(()=>{
    trayHoverShow=0
    if(hoveredTrayId.value!==item.id||panelOpen.value)return
    const current=tray.value.find(row=>row.id===item.id)
    if(!current||!hasTrayHover(current))return
    if(!trayNotes(current).length){
      if(popupShown)hideTrayPopup(true)
      void (async()=>{
        const shown=await tryNativeTrayPopup(current,node)
        if(shown)return
        if(hoveredTrayId.value!==current.id||panelOpen.value)return
        const latest=tray.value.find(row=>row.id===current.id)
        if(!latest||!hasTrayHover(latest))return
        void showTrayPopup(latest,node)
      })()
      return
    }
    void showTrayPopup(current,node)
  },80)
}
function trayLeave(){
  if(trayHoverShow){window.clearTimeout(trayHoverShow);trayHoverShow=0}
  cancelTrayHide()
  trayHideTimer=window.setTimeout(()=>{
    trayHideTimer=0
    if(popupHeld.value)return
    hoveredTrayId.value=''
    hideTrayPopup()
  },220)
}
function refreshTrayPopup(){
  if(nativeTrayId){
    const item=tray.value.find(row=>row.id===nativeTrayId)
    if(!item||!hasTrayHover(item))closeNativeTrayPopup()
    return
  }
  if(!popupShown||!popupTrayId)return
  const item=tray.value.find(row=>row.id===popupTrayId)
  if(!item||!hasTrayHover(item)||!popupNode?.isConnected){
    hoveredTrayId.value=''
    hideTrayPopup(true)
    return
  }
  void showTrayPopup(item,popupNode)
}
function barAnchor(){
  const node=rootEl.value?.querySelector<HTMLElement>('.nd-bar')
  if(!node)return Promise.resolve(null)
  const rect=node.getBoundingClientRect(),scale=pixelRatio()
  if(!rect.width||!rect.height)return Promise.resolve(null)
  return native.outerPosition().then(pos=>({
    x:Math.round(pos.x+rect.left*scale),
    y:Math.round(pos.y+rect.top*scale),
    width:Math.round(rect.width*scale),
    height:Math.round(rect.height*scale),
    scale,
  }))
}
async function togglePanel(){
  hoveredTrayId.value='';hideTrayPopup(true)
  if(panelOpen.value){
    panelOpen.value=false
    try{await invoke('notification_panel_hide')}catch{/* already hidden */}
    return
  }
  const anchor=await barAnchor()
  if(!anchor)return
  panelOpen.value=true
  try{await invoke('notification_panel_show',{anchor})}
  catch(e){panelOpen.value=false;report(e)}
}
async function repositionPanel(){
  if(!panelOpen.value)return
  const anchor=await barAnchor()
  if(!anchor)return
  try{await invoke('notification_panel_show',{anchor})}catch{/* keep the panel where it is */}
}

const unread=computed(()=>history.value.length)
const barIcons=computed(()=>pinnedTray.value)

function report(e:unknown){error.value=String(e);window.setTimeout(()=>{if(error.value===String(e))error.value=''},4200)}

function timeLabel(ms:number){try{return new Date(ms).toLocaleTimeString('zh-CN',{hour:'2-digit',minute:'2-digit'})}catch{return ''}}

function clearToastTimer(id:string){
  const timer=timers.get(id)
  if(timer){window.clearTimeout(timer);timers.delete(id)}
  timerRemaining.delete(id)
}
function scheduleToastTimer(id:string,ms=6500){
  clearToastTimer(id)
  timers.set(id,window.setTimeout(()=>{void hideToast(id,'timeout')},ms))
}
function pauseToastTimer(id:string){
  const timer=timers.get(id)
  if(!timer)return
  window.clearTimeout(timer);timers.delete(id)
}
function resumeToastTimer(id:string){
  if(!visible.value.some(item=>item.id===id))return
  scheduleToastTimer(id,3500)
}
async function hideToast(id:string,reason:'timeout'|'hide'){
  clearToastTimer(id)
  shownIds.delete(id)
  visible.value=visible.value.filter(item=>item.id!==id)
  if(history.value.some(item=>item.id===id)){
    try{await invoke('notification_hide',{id,reason})}catch{/* history still reconciles on next event */}
  }
}
function pushToast(item:NotificationItem){
  if(shownIds.has(item.id)||visible.value.some(row=>row.id===item.id))return
  shownIds.add(item.id)
  visible.value=[...visible.value,item]
  while(visible.value.length>3){
    const oldest=visible.value[0]
    void hideToast(oldest.id,'hide')
  }
  scheduleToastTimer(item.id)
}
async function clickToast(item:NotificationItem){
  clearToastTimer(item.id);shownIds.delete(item.id)
  visible.value=visible.value.filter(row=>row.id!==item.id)
  try{await invoke('notification_click',{id:item.id})}catch(e){report(e)}
}
function dismissVisible(item:NotificationItem){
  void hideToast(item.id,'hide')
}
async function refreshTray(){
  try{
    const list=await invoke<TrayIcon[]>('tray_snapshot')
    tray.value=list;trayActive.value=true
    markAlerting(list)
  }catch{/* host disabled or safe mode: keep the last list */}
}
function scheduleTrayRefresh(){
  window.clearTimeout(trayTimer)
  trayTimer=window.setTimeout(()=>{void refreshTray()},60)
}
function clickPanelToggle(){
  if(suppressClick)return
  void togglePanel()
}
function clickMusic(action:'toggle'|'next'|'previous'){
  if(suppressClick)return
  music.sendControl(action)
}
async function clickTray(item:TrayIcon,button:'left'|'right'){
  if(suppressClick)return
  clearAlerting(item.id)
  hoveredTrayId.value='';hideTrayPopup(true)
  try{await invoke('tray_click',{id:item.id,button})}catch(e){report(e)}
}
function beginTrayReorder(e:PointerEvent,item:TrayIcon){
  if(e.button!==0||!e.isPrimary||!item.pinned||reorderState||sectionReorderState||panelOpen.value)return
  e.stopPropagation()
  const node=e.currentTarget as HTMLElement
  const startX=e.clientX
  let moved=false
  const state:TrayReorder={pointerId:e.pointerId,id:item.id,node,end:()=>{}}
  const pinnedOrder=()=>tray.value.filter(row=>row.pinned)
  const move=(event:PointerEvent)=>{
    if(event.pointerId!==state.pointerId)return
    if(!moved&&Math.abs(event.clientX-startX)<7)return
    if(!moved){
      moved=true
      reorderKey.value=item.id
      hoveredTrayId.value='';hideTrayPopup(true)
    }
    reorderGhost.value={kind:'tray',item,x:event.clientX,y:event.clientY}
    const buttons=[...document.querySelectorAll<HTMLElement>('.nd-bar-icon[data-tray-id]')].filter(v=>v.dataset.trayId!==item.id)
    const target=buttons.find(v=>{const r=v.getBoundingClientRect();return event.clientX<r.left+r.width/2})
    const current=pinnedOrder()
    const next=current.filter(row=>row.id!==item.id)
    const index=target?next.findIndex(row=>row.id===target.dataset.trayId):next.length
    if(index>=0)next.splice(index,0,item)
    if(next.some((row,i)=>row.id!==current[i]?.id)){
      const rest=tray.value.filter(row=>!row.pinned)
      tray.value=[...next,...rest]
    }
    event.preventDefault();event.stopPropagation()
  }
  const end=async(event:PointerEvent)=>{
    if(event.pointerId!==state.pointerId)return
    window.removeEventListener('pointermove',move,true)
    window.removeEventListener('pointerup',end,true)
    window.removeEventListener('pointercancel',end,true)
    try{if(node.hasPointerCapture(state.pointerId))node.releasePointerCapture(state.pointerId)}catch{}
    reorderState=undefined;reorderKey.value='';reorderGhost.value=undefined
    if(!moved)return
    suppressClick=true;window.setTimeout(()=>{suppressClick=false},0)
    const keys=pinnedOrder().map(row=>row.app_key)
    try{await invoke('tray_reorder_pinned',{keys})}
    catch(err){report(err);await refreshTray()}
  }
  state.end=end
  reorderState=state
  try{node.setPointerCapture(e.pointerId)}catch{}
  window.addEventListener('pointermove',move,true)
  window.addEventListener('pointerup',end,true)
  window.addEventListener('pointercancel',end,true)
}
function sectionGhostLabel(section:BarSection){
  if(section==='panel')return panelOpen.value?'收起':'展开'
  if(section==='tray')return '托盘'
  if(section==='music')return '播放控制'
  if(section==='clock')return clockText.value||'时间'
  return unread.value?`通知 ${unread.value}`:'通知'
}
function beginSectionReorder(e:PointerEvent,section:BarSection){
  if(e.button!==0||!e.isPrimary||reorderState||sectionReorderState||panelOpen.value)return
  const node=e.currentTarget as HTMLElement
  const startX=e.clientX
  let moved=false,captured=false
  const state:SectionReorder={pointerId:e.pointerId,section,node,end:()=>{}}
  const move=(event:PointerEvent)=>{
    if(event.pointerId!==state.pointerId)return
    if(!moved&&Math.abs(event.clientX-startX)<7)return
    if(!moved){
      moved=true
      // Capture only after the drag threshold so a plain click still targets
      // the inner music/toggle/bell button instead of the section wrapper.
      try{node.setPointerCapture(e.pointerId);captured=true}catch{}
      sectionReordering.value=section
      reorderKey.value=''
      hoveredTrayId.value='';hideTrayPopup(true)
    }
    reorderGhost.value={kind:'section',label:sectionGhostLabel(section),x:event.clientX,y:event.clientY}
    const targets=[...document.querySelectorAll<HTMLElement>('.nd-bar [data-bar-section]')]
      .filter(el=>el.dataset.barSection!==section)
    const target=targets.find(el=>{const r=el.getBoundingClientRect();return event.clientX<r.left+r.width/2})
    const current=barOrder.value
    const next=current.filter(id=>id!==section)
    const targetId=target?.dataset.barSection as BarSection|undefined
    const index=targetId?next.indexOf(targetId):-1
    if(index>=0)next.splice(index,0,section)
    else next.push(section)
    if(next.some((id,i)=>id!==current[i]))barOrder.value=next
    event.preventDefault();event.stopPropagation()
  }
  const end=async(event:PointerEvent)=>{
    if(event.pointerId!==state.pointerId)return
    window.removeEventListener('pointermove',move,true)
    window.removeEventListener('pointerup',end,true)
    window.removeEventListener('pointercancel',end,true)
    if(captured){try{if(node.hasPointerCapture(state.pointerId))node.releasePointerCapture(state.pointerId)}catch{}}
    sectionReorderState=undefined;sectionReordering.value='';reorderGhost.value=undefined
    if(!moved)return
    suppressClick=true;window.setTimeout(()=>{suppressClick=false},0)
    try{
      const saved=normalizeBarOrder(await invoke<string[]>('notification_dock_set_order',{order:barOrder.value}))
      theme.value={...theme.value,trayDockOrder:saved}
      barOrder.value=saved
    }
    catch(err){report(err);barOrder.value=normalizeBarOrder(theme.value.trayDockOrder)}
  }
  state.end=end
  sectionReorderState=state
  window.addEventListener('pointermove',move,true)
  window.addEventListener('pointerup',end,true)
  window.addEventListener('pointercancel',end,true)
}

function scheduleResize(){
  window.cancelAnimationFrame(resizeFrame)
  resizeFrame=window.requestAnimationFrame(()=>{
    window.clearTimeout(resizeTimer)
    resizeTimer=window.setTimeout(()=>{
      const rect=rootEl.value?.getBoundingClientRect()
      if(!rect||!rect.width||!rect.height)return
      const width=Math.ceil(rect.width),height=Math.ceil(rect.height),scale=window.devicePixelRatio||1
      const anchor=anchorParams()
      const key=`${width}x${height}@${scale}|${anchor.edge}|${anchor.offset}|${anchor.inset}|${anchor.x??''},${anchor.y??''}`
      if(key===lastSize)return
      lastSize=key
      void invoke<AnchorState>('notification_dock_resize',{width,height,scale,edge:anchor.edge,offset:anchor.offset,inset:anchor.inset})
        .then((state)=>{applyAnchorState(state);void repositionPanel()})
        .catch(()=>{lastSize=''})
    },40)
  })
}
async function loadTheme(){
  try{
    const cfg=await invoke<{theme?:DockTheme}>('get_config')
    if(cfg?.theme&&typeof cfg.theme==='object')theme.value=cfg.theme
  }catch{/* Keep the defaults when config is not ready. */}
}
type DockArea={x:number;y:number;width:number;height:number}
async function dockArea():Promise<DockArea|null>{
  try{
    const area=await invoke<DockArea>('notification_dock_area')
    if(area&&Number.isFinite(area.x)&&Number.isFinite(area.y)&&area.width>0&&area.height>0)return area
  }catch{/* Fall back to the Tauri monitor work area. */}
  const monitor=await currentMonitor().then(value=>value||primaryMonitor())
  if(!monitor)return null
  const work=monitor.workArea
  return {x:work.position.x,y:work.position.y,width:work.size.width,height:work.size.height}
}
/** Persist the dropped position so the Dock can be moved freely anywhere on screen. */
async function saveDockPosition(){
  try{
    const [pos,size,area]=await Promise.all([native.outerPosition(),native.outerSize(),dockArea()])
    if(!area)return
    const maxX=area.x+Math.max(0,area.width-size.width)
    const maxY=area.y+Math.max(0,area.height-size.height)
    const fx=Math.max(area.x,Math.min(maxX,Math.round(pos.x)))
    const fy=Math.max(area.y,Math.min(maxY,Math.round(pos.y)))
    // Store the bottom edge so toasts growing above the bar do not move it.
    const bottom=Math.round(fy+size.height)
    if(fx!==pos.x||fy!==pos.y)await native.setPosition(new PhysicalPosition(fx,fy))
    const legacy=anchorParams()
    await invoke('notification_dock_set_anchor',{edge:legacy.edge,offset:legacy.offset,inset:legacy.inset,x:fx,y:bottom})
    theme.value={...theme.value,trayDockX:fx,trayDockY:bottom}
    lastSize=''
    await nextTick()
    scheduleResize()
  }catch(e){report(e)}
}
async function startDockDrag(e:PointerEvent){
  if(e.button!==0||!e.isPrimary||dragState||reorderState||sectionReorderState)return
  const target=e.target as Element
  if(target.closest('button,input,select,textarea,a,.nd-toast,.nd-toast-close,.nd-bar-icon,.nd-panel-toggle,.nd-music,.nd-clock,.nd-bell,.nd-bar-tray'))return
  hoveredTrayId.value='';hideTrayPopup(true)
  if(panelOpen.value){
    panelOpen.value=false
    void invoke('notification_panel_hide').catch(()=>{})
  }
  e.preventDefault()
  const node=e.currentTarget as HTMLElement
  const pointerId=e.pointerId
  let lastScreenX=e.screenX,lastScreenY=e.screenY
  let origin:PhysicalPosition|undefined
  let deltaX=0,deltaY=0,pending=0,stopped=false,moved=false
  const place=()=>{
    if(!origin)return Promise.resolve()
    return native.setPosition(new PhysicalPosition(Math.round(origin.x+deltaX),Math.round(origin.y+deltaY))).catch(err=>report(err))
  }
  const move=(event:PointerEvent)=>{
    if(event.pointerId!==pointerId)return
    // Incremental movement with the current DPR avoids coordinate jumps when
    // the window crosses monitors with different display scaling.
    const ratio=pixelRatio()
    deltaX+=(event.screenX-lastScreenX)*ratio
    deltaY+=(event.screenY-lastScreenY)*ratio
    lastScreenX=event.screenX;lastScreenY=event.screenY
    if(!moved&&Math.hypot(deltaX,deltaY)>=4){
      moved=true;dragging.value=true
    }
    if(!origin||pending)return
    pending=requestAnimationFrame(()=>{pending=0;void place()})
  }
  const finish=async()=>{
    if(stopped)return
    stopped=true
    window.removeEventListener('pointermove',move,true)
    window.removeEventListener('pointerup',finish,true)
    window.removeEventListener('pointercancel',finish,true)
    if(pending){cancelAnimationFrame(pending);pending=0}
    try{if(node.hasPointerCapture(pointerId))node.releasePointerCapture(pointerId)}catch{}
    dragState=undefined
    dragging.value=false
    if(!moved)return
    if(origin)await place()
    await saveDockPosition()
  }
  dragState={pointerId,node,finish}
  try{node.setPointerCapture(pointerId)}catch{}
  window.addEventListener('pointermove',move,true)
  window.addEventListener('pointerup',finish,true)
  window.addEventListener('pointercancel',finish,true)
  try{
    origin=await native.outerPosition()
    if(stopped)return
    if((deltaX||deltaY)&&!pending)pending=requestAnimationFrame(()=>{pending=0;void place()})
  }catch(err){report(err);await finish()}
}

function applyState(state:DockState){
  const list=Array.isArray(state.tray)?state.tray:[]
  tray.value=list
  markAlerting(list)
  trayActive.value=!!state.tray_active
  history.value=Array.isArray(state.notifications)?state.notifications:[]
  dnd.value=!!state.dnd
}

watch([visible,history,tray,error,theme,showMusic],()=>{void nextTick(scheduleResize)},{deep:true})
watch([history,tray,theme],()=>refreshTrayPopup(),{deep:true})
watch(()=>theme.value.trayDockOrder,value=>{
  if(!sectionReorderState)barOrder.value=normalizeBarOrder(value)
},{deep:true})

onMounted(async()=>{
  await Promise.all([
    invoke<DockState>('notification_dock_state').then(applyState).catch(report),
    loadTheme(),
  ])
  channel.onmessage=event=>{
    const data=event.data||{}
    if(data.themePreview&&typeof data.themePreview==='object'){
      const next:DockTheme={...data.themePreview}
      const cur=theme.value
      const nextFree=typeof next.trayDockX==='number'&&Number.isFinite(next.trayDockX)&&typeof next.trayDockY==='number'&&Number.isFinite(next.trayDockY)
      const curFree=typeof cur.trayDockX==='number'&&Number.isFinite(cur.trayDockX)&&typeof cur.trayDockY==='number'&&Number.isFinite(cur.trayDockY)
      if(!nextFree&&curFree){next.trayDockX=cur.trayDockX;next.trayDockY=cur.trayDockY}
      theme.value=next
    }
    if(data.themeChanged)void loadTheme()
  }
  stops.push(()=>channel.close())
  initialized=true
  updateClock()
  clockTimer=window.setInterval(updateClock,1000)
  if(music.playing.value)musicSession.value=true
  await syncAnchor()
  scheduleResize()
  stops.push(await listen('tray-changed',scheduleTrayRefresh))
  // Display policy changes (primary <-> active monitor) reposition the dock
  // immediately instead of waiting for the next content resize.
  stops.push(await listen('display-config',()=>{lastSize='';void syncAnchor().then(()=>scheduleResize())}))
  stops.push(await listen<NotificationItem>('notification-added',event=>{
    const item=event.payload
    if(!item||history.value.some(row=>row.id===item.id))return
    history.value=[item,...history.value].slice(0,100)
    if(!item.silent&&!dnd.value)pushToast(item)
  }))
  stops.push(await listen<{id:string}>('notification-removed',event=>{
    const id=event.payload?.id
    if(!id)return
    clearToastTimer(id);shownIds.delete(id)
    visible.value=visible.value.filter(item=>item.id!==id)
    history.value=history.value.filter(item=>item.id!==id)
  }))
  stops.push(await listen('notification-cleared',()=>{
    visible.value.forEach(item=>{clearToastTimer(item.id);shownIds.delete(item.id)})
    visible.value=[]
    history.value=[]
  }))
  stops.push(await listen<{dnd:boolean}>('notification-settings',event=>{
    if(typeof event.payload?.dnd==='boolean')dnd.value=event.payload.dnd
  }))
  stops.push(await listen('notification-panel-hidden',()=>{
    panelOpen.value=false
  }))
  stops.push(await listen<{owner?:string|null}>('dock-popup-hidden',event=>{
    const owner=event.payload?.owner
    if(owner&&owner!==POPUP_OWNER)return
    popupShown=false;popupTrayId='';popupNode=null;popupHeld.value=false
    cancelTrayHide()
    if(trayHoverShow){window.clearTimeout(trayHoverShow);trayHoverShow=0}
    hoveredTrayId.value=''
  }))
  stops.push(await listen<{id?:string}>('tray-native-popup-hidden',event=>{
    const id=event.payload?.id
    if(!id||id===nativeTrayId)nativeTrayId=''
  }))
  stops.push(await listen<{hold?:boolean;owner?:string|null}>('dock-popup-hold',event=>{
    const owner=event.payload?.owner
    if(owner&&owner!==POPUP_OWNER)return
    popupHeld.value=!!event.payload?.hold
    if(popupHeld.value){cancelTrayHide();return}
    if(!hoveredTrayId.value)return
    cancelTrayHide()
    trayHideTimer=window.setTimeout(()=>{
      trayHideTimer=0
      if(popupHeld.value)return
      hoveredTrayId.value=''
      hideTrayPopup()
    },180)
  }))
  if(rootEl.value&&typeof ResizeObserver==='function'){
    observer=new ResizeObserver(scheduleResize)
    observer.observe(rootEl.value)
  }
  void refreshTray()
  scheduleResize()
})
onUnmounted(()=>{
  if(dragState){void dragState.finish()}
  if(reorderState){
    window.removeEventListener('pointerup',reorderState.end,true)
    window.removeEventListener('pointercancel',reorderState.end,true)
    reorderState=undefined
  }
  if(sectionReorderState){
    window.removeEventListener('pointerup',sectionReorderState.end,true)
    window.removeEventListener('pointercancel',sectionReorderState.end,true)
    sectionReorderState=undefined
  }
  if(panelOpen.value)void invoke('notification_panel_hide').catch(()=>{})
  stops.forEach(stop=>stop())
  window.clearInterval(clockTimer)
  window.clearTimeout(trayTimer);window.clearTimeout(resizeTimer);window.cancelAnimationFrame(resizeFrame)
  if(trayHoverShow)window.clearTimeout(trayHoverShow)
  cancelTrayHide()
  hideTrayPopup(true)
  timers.forEach(timer=>window.clearTimeout(timer));timers.clear()
  observer?.disconnect()
})
</script>

<template>
  <div ref="rootEl" class="nd-root" :class="{dragging,'bg-clear':bgClear}" :style="styleVars" :data-style="styleIndex" :data-edge="anchorEdge" :data-initialized="initialized" @pointerdown="startDockDrag">
    <TransitionGroup name="toast" tag="div" class="nd-toasts" aria-live="polite">
      <article v-for="item in visible" :key="item.id" class="nd-toast" :data-level="item.level"
        role="button" tabindex="0" :aria-label="`${item.app}：${item.title}`"
        :title="item.body?`${item.title}\n${item.body}`:item.title"
        @click="clickToast(item)" @keydown.enter="clickToast(item)"
        @mouseenter="pauseToastTimer(item.id)" @mouseleave="resumeToastTimer(item.id)">
        <span class="nd-toast-mark" aria-hidden="true">
          <img v-if="item.icon" :src="item.icon" alt="">
          <span v-else>{{(item.app||'?').slice(0,1).toUpperCase()}}</span>
        </span>
        <span class="nd-toast-copy">
          <span class="nd-toast-head">
            <b class="nd-toast-app">{{item.app||'系统通知'}}</b>
            <small class="nd-toast-time">{{item.source==='toast'?'Windows 通知':'应用通知'}} · {{timeLabel(item.created)}}</small>
          </span>
          <strong>{{item.title}}</strong>
          <p v-if="item.body">{{item.body}}</p>
        </span>
        <button type="button" class="nd-icon-btn nd-toast-close" aria-label="关闭通知" title="关闭" @click.stop="dismissVisible(item)">
          <X/>
        </button>
      </article>
    </TransitionGroup>

    <div class="nd-bar" aria-label="通知 Dock">
      <template v-for="section in barOrder" :key="section">
        <button v-if="section==='panel'" type="button" class="nd-panel-toggle" :class="{reordering:sectionReordering==='panel'}" data-bar-section="panel" :title="panelOpen?'收起面板':'展开后台应用与通知中心'" :aria-label="panelOpen?'收起面板':'展开面板'" :aria-expanded="panelOpen" :aria-pressed="panelOpen" @pointerdown.stop="beginSectionReorder($event,'panel')" @click="clickPanelToggle">
          <ChevronDown v-if="panelOpen"/><ChevronUp v-else/>
        </button>
        <template v-else-if="section==='tray'">
          <div class="nd-bar-tray" :class="{reordering:sectionReordering==='tray'}" data-bar-section="tray" role="list" @pointerdown.stop="beginSectionReorder($event,'tray')">
            <button v-for="item in barIcons" :key="item.id" type="button" class="nd-bar-icon" :class="{reordering:reorderKey===item.id}" :data-tray-id="item.id" :title="hoveredTrayId===item.id||reorderKey?undefined:trayTitle(item)" :aria-label="item.name||item.detail" role="listitem" @pointerdown.stop="beginTrayReorder($event,item)" @mouseenter="trayHover($event,item)" @mouseleave="trayLeave" @click="clickTray(item,'left')" @contextmenu.prevent.stop="clickTray(item,'right')">
              <img v-if="item.icon" :src="item.icon" :class="{blank:item.blank}" alt="" draggable="false">
              <span v-else class="nd-initial">{{(item.name||'?').slice(0,1).toUpperCase()}}</span>
            </button>
            <span v-if="!tray.length" class="nd-bar-empty">无后台托盘应用</span>
            <span v-else-if="!barIcons.length" class="nd-bar-empty">未固定托盘图标</span>
          </div>
          <span class="nd-divider" aria-hidden="true"></span>
        </template>
        <div v-else-if="section==='music' && showMusic" class="nd-music" :class="{reordering:sectionReordering==='music'}" data-bar-section="music" role="group" aria-label="音乐播放控制" @pointerdown.stop="beginSectionReorder($event,'music')">
          <button type="button" class="nd-music-btn" aria-label="上一首" title="上一首" @click.stop="clickMusic('previous')"><SkipBack/></button>
          <button type="button" class="nd-music-btn play" :aria-label="music.playing.value?'暂停':'播放'" :title="music.playing.value?'暂停':'播放'" @click.stop="clickMusic('toggle')"><Pause v-if="music.playing.value"/><Play v-else/></button>
          <button type="button" class="nd-music-btn" aria-label="下一首" title="下一首" @click.stop="clickMusic('next')"><SkipForward/></button>
        </div>
        <time v-else-if="section==='clock'" class="nd-clock" :class="{reordering:sectionReordering==='clock'}" data-bar-section="clock" :datetime="clockIso" :title="clockTitle" @pointerdown.stop="beginSectionReorder($event,'clock')">{{clockText}}</time>
        <button v-else-if="section==='bell'" type="button" class="nd-bell" :class="{alert:unread>0,dnd,reordering:sectionReordering==='bell'}" data-bar-section="bell" :title="unread?`${unread} 条未读通知`:'通知中心'" :aria-label="unread?`${unread} 条未读通知`:'通知中心'" @pointerdown.stop="beginSectionReorder($event,'bell')" @click="clickPanelToggle">
          <Bell/>
          <span v-if="unread" class="nd-badge">{{unread>99?'99+':unread}}</span>
        </button>
      </template>
    </div>
    <div v-if="reorderGhost" class="nd-reorder-ghost" :class="{section:reorderGhost.kind==='section'}" :style="{left:reorderGhost.x+'px',top:reorderGhost.y+'px','--ghost-size':`${trayValues.size}px`}">
      <template v-if="reorderGhost.kind==='tray'&&reorderGhost.item">
        <img v-if="reorderGhost.item.icon" :src="reorderGhost.item.icon" :class="{blank:reorderGhost.item.blank}" alt="">
        <span v-else class="nd-initial">{{(reorderGhost.item.name||'?').slice(0,1).toUpperCase()}}</span>
      </template>
      <span v-else class="nd-ghost-label">{{reorderGhost.label}}</span>
    </div>
    <output v-if="error" class="nd-error nd-floating" role="alert">{{error}}</output>
  </div>
</template>

<style>
.nd-root,.nd-root *{box-sizing:border-box}
.nd-root{--accent:#b9a8ff;--ink:#f3f4ff;--muted:#9da3c0;--tray-size:36px;--tray-action:46px;--tray-opacity:92%;--tray-blur:24px;--tray-radius:20px;--tray-border:20%;--tray-shadow:36%;--tray-gap:4px;--nd-width:380px;position:relative;display:flex;flex-direction:column;align-items:stretch;gap:8px;width:var(--nd-width);padding:10px 12px 0;color:var(--ink);font-family:'Segoe UI','Microsoft YaHei UI','Microsoft YaHei',sans-serif;font-size:12px;line-height:1.4;user-select:none;cursor:default}
.nd-toasts{display:flex;flex-direction:column;gap:8px}
.nd-toasts:empty{display:none}
.nd-toast{position:relative;display:flex;align-items:flex-start;gap:11px;width:100%;padding:12px 12px 12px 14px;border:1px solid #ffffff22;border-radius:16px;background:linear-gradient(165deg,#20243ef5,#161a30f5);box-shadow:inset 0 0 18px #04061a80,inset 0 1px 0 #ffffff14;backdrop-filter:blur(24px) saturate(130%);cursor:pointer;overflow:hidden;transition:border-color .16s,transform .16s}
.nd-toast::before{content:'';position:absolute;left:0;top:12px;bottom:12px;width:3px;border-radius:0 4px 4px 0;background:var(--accent)}
.nd-toast[data-level='warning']::before{background:#fbbf24}
.nd-toast[data-level='error']::before{background:#fb7185}
.nd-toast:hover{border-color:color-mix(in srgb,var(--accent) 45%,transparent);transform:translateY(-1px)}
.nd-toast:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
.nd-toast-mark{display:grid;place-items:center;flex:none;width:36px;height:36px;margin-top:1px;border-radius:11px;background:#ffffff10;overflow:hidden}
.nd-toast-mark img{width:27px;height:27px;object-fit:contain}
.nd-toast-mark>span{font-weight:650;color:var(--accent)}
.nd-toast-copy{display:flex;flex:1;min-width:0;flex-direction:column;gap:2px}
.nd-toast-head{display:flex;align-items:center;justify-content:space-between;gap:10px;min-width:0;overflow:hidden}
.nd-toast-app{flex:0 1 auto;min-width:0;overflow:hidden;color:var(--accent);font-size:11px;font-weight:600;text-overflow:ellipsis;white-space:nowrap}
.nd-toast-time{flex:none;color:#7f87a8;font-size:10px;white-space:nowrap}
.nd-toast-copy strong{display:-webkit-box;overflow:hidden;font-size:13px;font-weight:650;line-height:1.4;word-break:break-word;overflow-wrap:anywhere;-webkit-box-orient:vertical;-webkit-line-clamp:2}
.nd-toast-copy p{display:-webkit-box;overflow:hidden;margin:2px 0 0;color:#b8bdd6;font-size:11.5px;line-height:1.5;word-break:break-word;overflow-wrap:anywhere;-webkit-box-orient:vertical;-webkit-line-clamp:4}
.nd-toast-close{flex:none;margin:-3px -3px 0 0;color:#949bb8}
.nd-toast:hover .nd-toast-close{color:#c7cce4}
.nd-icon-btn{display:grid;place-items:center;width:26px;height:26px;padding:0;border:0;border-radius:8px;background:transparent;color:#aab0cc;cursor:pointer;transition:background .14s,color .14s}
.nd-icon-btn:hover{background:#ffffff14;color:#fff}
.nd-icon-btn svg{width:14px;height:14px}
.toast-enter-active,.toast-leave-active{transition:opacity .2s ease,transform .24s cubic-bezier(.2,.8,.2,1)}
.toast-enter-from,.toast-leave-to{opacity:0;transform:translateY(10px) scale(.97)}
.toast-move{transition:transform .22s ease}
.nd-error{margin:0;padding:6px 8px;border:1px solid #f48a9a55;border-radius:9px;background:#f48a9a12;color:#ffb3bf;font-size:10.5px;line-height:1.4}
.nd-floating{position:absolute;left:12px;right:12px;bottom:58px;z-index:5;box-shadow:0 10px 24px #0008}

.nd-bar{--nd-base:#0b0d20;display:flex;align-items:center;gap:5px;width:var(--nd-bar-width,100%);margin-left:var(--nd-bar-shift,0px);min-height:calc(var(--tray-size) + 14px);padding:6px 8px;border:1px solid color-mix(in srgb,var(--accent) var(--tray-border),transparent);border-radius:var(--tray-radius);background:color-mix(in srgb,var(--nd-base) var(--tray-opacity),transparent);box-shadow:inset 0 0 16px color-mix(in srgb,#04061a var(--tray-shadow),transparent);backdrop-filter:blur(var(--tray-blur)) saturate(135%);cursor:grab;transition:border-color .15s,background .15s,box-shadow .15s}
.nd-root.dragging .nd-bar{cursor:grabbing}
.nd-root[data-style='1'] .nd-bar{--nd-base:#14183a;--nd-tone:#252c5c;background:linear-gradient(135deg,color-mix(in srgb,var(--nd-tone) var(--tray-opacity),transparent),color-mix(in srgb,var(--nd-base) var(--tray-opacity),transparent))}
.nd-root[data-style='2'] .nd-bar{--nd-base:#111317;border-color:color-mix(in srgb,#ffffff var(--tray-border),transparent);box-shadow:inset 0 0 14px color-mix(in srgb,#000 var(--tray-shadow),transparent)}
.nd-root[data-style='3'] .nd-bar{--nd-base:#110920;box-shadow:inset 0 0 18px color-mix(in srgb,var(--accent) var(--tray-shadow),transparent)}
.nd-root[data-style='4'] .nd-bar{--nd-base:#ffffff;color:#202542;border-color:color-mix(in srgb,var(--accent) var(--tray-border),transparent);background:color-mix(in srgb,var(--nd-base) var(--tray-opacity),transparent);box-shadow:inset 0 0 16px color-mix(in srgb,#1c2140 var(--tray-shadow),transparent)}
.nd-root[data-style='4'] .nd-bar-icon:hover,.nd-root[data-style='4'] .nd-bell:hover,.nd-root[data-style='4'] .nd-panel-toggle:hover{background:#1b204014;color:#202542}
.nd-root[data-style='4'] .nd-bell,.nd-root[data-style='4'] .nd-panel-toggle{color:#3c4568}
.nd-root[data-style='4'] .nd-clock{color:#2c3456}
.nd-root[data-style='4'] .nd-music-btn{color:#3c4568}
.nd-root[data-style='4'] .nd-bar-icon img{filter:drop-shadow(0 0 1px #101530cc) drop-shadow(0 1px 1px #10153099)}
.nd-root[data-style='4'] .nd-bar-empty,.nd-root[data-style='4'] .nd-more{color:#5d6685}
.nd-root[data-style='4'] .nd-divider{background:#1b204026}
.nd-root.bg-clear .nd-bar{background:transparent!important;box-shadow:none!important;backdrop-filter:none!important}
.nd-root.bg-clear .nd-divider{background:transparent!important}
.nd-bar-tray{display:flex;align-items:center;gap:var(--tray-gap);flex:1;min-width:0;overflow:hidden;touch-action:none}
.nd-bar-icon{display:grid;place-items:center;flex:none;width:var(--tray-size);height:var(--tray-size);padding:0;border:0;border-radius:12px;background:transparent;cursor:pointer;transition:background .14s,transform .14s,opacity .14s;touch-action:none}
.nd-bar-icon:hover{background:#ffffff16;transform:translateY(-1px)}
.nd-bar-icon:active{transform:scale(.94)}
.nd-bar-icon.reordering{opacity:.35}
.nd-bar-icon img{width:72%;height:72%;object-fit:contain;transition:opacity .06s linear;-webkit-user-drag:none}
.nd-initial{display:grid;place-items:center;width:100%;height:100%;font-weight:650;color:#161629;border-radius:26%;background:linear-gradient(135deg,var(--accent),#8b7cf6)}
.nd-bar-icon img.blank,.nd-reorder-ghost img.blank{opacity:0}
.nd-bar-empty{padding-left:6px;color:#7f86a6;font-size:10.5px;white-space:nowrap}
.nd-more{flex:none;padding:2px 4px;color:#8d94b4;font-size:10px}
.nd-divider{flex:none;width:1px;height:max(8px,calc(var(--tray-size) - 10px));background:#ffffff1f}
.nd-music{display:flex;align-items:center;gap:2px;flex:none;touch-action:none}
.nd-music-btn{display:grid;place-items:center;flex:none;width:var(--nd-music-btn,32px);height:var(--nd-music-btn,32px);padding:0;border:0;border-radius:max(7px,calc(var(--nd-music-btn,32px) * .3));background:transparent;color:#c6cbe4;cursor:pointer;transition:background .14s,color .14s,transform .14s}
.nd-music-btn:hover{background:#ffffff16;color:#fff}
.nd-music-btn:active{transform:scale(.94)}
.nd-music-btn.play{color:var(--accent);background:color-mix(in srgb,var(--accent) 12%,transparent)}
.nd-music-btn svg{width:calc(var(--nd-music-btn,32px) * .55);height:calc(var(--nd-music-btn,32px) * .55)}
.nd-clock{display:flex;align-items:center;justify-content:center;flex:none;width:46px;height:var(--tray-action);color:#e6e9fb;font-size:12.5px;font-weight:650;font-variant-numeric:tabular-nums;letter-spacing:.02em;white-space:nowrap;cursor:grab;touch-action:none}
.nd-bell,.nd-panel-toggle{position:relative;display:grid;place-items:center;flex:none;width:var(--tray-action);height:var(--tray-action);padding:0;border:0;border-radius:max(8px,calc(var(--tray-action) * .32));background:transparent;color:#bfc5e0;cursor:pointer;transition:background .14s,color .14s;touch-action:none}
.nd-bar .reordering{opacity:.35}
.nd-bell:hover,.nd-panel-toggle:hover{background:#ffffff16;color:#fff}
.nd-panel-toggle{color:var(--accent)}
.nd-bell svg,.nd-panel-toggle svg{width:calc(var(--tray-size) * .72);height:calc(var(--tray-size) * .72)}
.nd-bell.alert{color:#fff}
.nd-bell.alert svg{filter:drop-shadow(0 0 6px color-mix(in srgb,var(--accent) 70%,transparent))}
.nd-bell.dnd{color:#8b92b2}
.nd-badge{position:absolute;top:1px;right:0;display:grid;place-items:center;min-width:15px;height:15px;padding:0 3px;border-radius:9px;background:#fb7185;color:#fff;font-size:9px;font-weight:700;line-height:1;box-shadow:0 2px 6px #0007}
.nd-reorder-ghost{position:fixed;z-index:100;pointer-events:none;display:grid;place-items:center;width:var(--ghost-size,36px);height:var(--ghost-size,36px);transform:translate(-50%,-50%) scale(1.1);border-radius:12px;background:#181b32ee;box-shadow:0 12px 28px #0009;opacity:.95}
.nd-reorder-ghost.section{width:auto;min-width:44px;height:auto;min-height:28px;padding:4px 10px;border-radius:10px}
.nd-reorder-ghost img{width:72%;height:72%;object-fit:contain}
.nd-ghost-label{font-size:12px;font-weight:650;line-height:1.2;color:#f3f4ff;white-space:nowrap}
@media(prefers-reduced-motion:reduce){
  .nd-toast,.toast-enter-active,.toast-leave-active,.nd-bar-icon{transition:none!important}
}
</style>
