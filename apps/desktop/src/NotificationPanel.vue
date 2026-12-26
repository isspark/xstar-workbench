<script setup lang="ts">
import {computed,nextTick,onMounted,onUnmounted,ref,watch} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen,type UnlistenFn} from '@tauri-apps/api/event'
import {getCurrentWindow} from '@tauri-apps/api/window'
import {Bell,BellOff,Pin,PinOff,RefreshCw,ShieldAlert,Trash2,X} from 'lucide-vue-next'

type TrayIcon={id:string;name:string;detail:string;available:boolean;icon:string;pid:number;blank:boolean;hidden:boolean;pinned:boolean;app_key:string}
type NotificationItem={id:string;source:'balloon'|'toast'|string;app:string;app_id:string;title:string;body:string;icon:string;level:string;created:number;silent:boolean}
type ToastStatus={access:string;capture:boolean;suppress_native:boolean;active:boolean;suppressing:boolean;error?:string|null}
type DockState={tray:TrayIcon[];notifications:NotificationItem[];dnd:boolean;toast:ToastStatus;tray_active:boolean}
type DockTheme={trayDockColor?:string}

const PAD=10
const POPUP_OWNER='notification-panel'
const cardEl=ref<HTMLElement|null>(null)
const tray=ref<TrayIcon[]>([])
const history=ref<NotificationItem[]>([])
const dnd=ref(false)
const toast=ref<ToastStatus>({access:'unknown',capture:true,suppress_native:true,active:false,suppressing:false,error:null})
const trayActive=ref(true)
const error=ref('')
const busy=ref('')
const theme=ref<DockTheme>({})
const hoveredTrayId=ref('')
const popupHeld=ref(false)
const alertingTrayIds=ref<Set<string>>(new Set())
const reorderKey=ref('')
const reorderGhost=ref<{item:TrayIcon;x:number;y:number}|undefined>()
const native=getCurrentWindow()
const channel=new BroadcastChannel('xstar-pages')
const stops:UnlistenFn[]=[]
let trayTimer=0,layoutFrame=0,lastLayout='',observer:ResizeObserver|undefined
let panelVisible=true
let trayHoverShow=0,trayHideTimer=0,popupShown=false,popupSeq=0,popupTrayId=''
let popupNode:HTMLElement|null=null
let nativeTrayId=''
let nativePopupSeq=0
let suppressClick=false
type PanelTrayReorder={pointerId:number;id:string;node:HTMLElement;cleanup:()=>void}
let reorderState:PanelTrayReorder|undefined
let trayRefreshPending=false

function pixelRatio(){return Math.max(0.5,Math.min(4,window.devicePixelRatio||1))}
const accent=computed(()=>/^#[0-9a-f]{6}$/i.test(theme.value.trayDockColor||'')?theme.value.trayDockColor!:'#b9a8ff')
const styleVars=computed(()=>({'--accent':accent.value}))
const unread=computed(()=>history.value.length)
const orderedTray=computed(()=>{
  const pinned=tray.value.filter(item=>item.pinned)
  const rest=tray.value.filter(item=>!item.pinned)
  return [...pinned,...rest]
})
const accessText=computed(()=>{
  switch(toast.value.access){
    case 'allowed':return '已授权读取系统通知'
    case 'denied':return '通知访问已被拒绝，请在 Windows 设置 → 隐私和安全性 → 通知 中允许 XStar'
    case 'unspecified':return '需要授权后才能接管 Windows Toast 通知'
    case 'unavailable':return '当前系统不支持通知侦听'
    default:return '通知访问状态未知'
  }
})

function report(e:unknown){error.value=String(e);window.setTimeout(()=>{if(error.value===String(e))error.value=''},4200)}
function timeLabel(ms:number){try{return new Date(ms).toLocaleTimeString('zh-CN',{hour:'2-digit',minute:'2-digit'})}catch{return ''}}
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
    accent:accent.value,
    hint:alerting?'该应用有新消息，点击托盘图标打开应用':undefined,
  }
}
async function trayPopupAnchor(node:HTMLElement){
  const rect=node.getBoundingClientRect(),scale=pixelRatio()
  if(!rect.width||!rect.height)return null
  const pos=await native.outerPosition()
  return {
    x:Math.round(pos.x+rect.left*scale),
    y:Math.round(pos.y+rect.top*scale),
    width:Math.round(rect.width*scale),
    height:Math.round(rect.height*scale),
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
  }catch{/* Hover details are optional. */}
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
    const stillHovering=seq===nativePopupSeq&&hoveredTrayId.value===item.id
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
    if(hoveredTrayId.value!==item.id)return
    const current=tray.value.find(row=>row.id===item.id)
    if(!current||!hasTrayHover(current))return
    if(!trayNotes(current).length){
      if(popupShown)hideTrayPopup(true)
      void (async()=>{
        const shown=await tryNativeTrayPopup(current,node)
        if(shown)return
        if(hoveredTrayId.value!==current.id)return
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

function flushTrayRefresh(){
  if(!trayRefreshPending)return
  trayRefreshPending=false
  void refreshTray()
}
async function refreshTray(){
  if(reorderState){trayRefreshPending=true;return}
  try{
    const list=await invoke<TrayIcon[]>('tray_snapshot')
    if(reorderState){trayRefreshPending=true;return}
    tray.value=list;trayActive.value=true
    markAlerting(list)
  }catch{/* Host disabled: keep last list. */}
}
function scheduleTrayRefresh(){
  window.clearTimeout(trayTimer)
  trayTimer=window.setTimeout(()=>{void refreshTray()},60)
}
async function clickTray(item:TrayIcon,button:'left'|'right'){
  if(suppressClick)return
  clearAlerting(item.id)
  hoveredTrayId.value='';hideTrayPopup(true)
  try{await invoke('tray_click',{id:item.id,button})}catch(e){report(e)}
}
function beginPanelTrayReorder(e:PointerEvent,item:TrayIcon){
  if(e.button!==0||!e.isPrimary||reorderState)return
  e.stopPropagation()
  const node=e.currentTarget as HTMLElement
  const startX=e.clientX,startY=e.clientY
  let moved=false
  const cleanup=()=>{
    window.removeEventListener('pointermove',move,true)
    window.removeEventListener('pointerup',end,true)
    window.removeEventListener('pointercancel',end,true)
  }
  const state:PanelTrayReorder={pointerId:e.pointerId,id:item.id,node,cleanup}
  const move=(event:PointerEvent)=>{
    if(event.pointerId!==state.pointerId)return
    if(!moved&&Math.hypot(event.clientX-startX,event.clientY-startY)<7)return
    if(!moved){
      moved=true
      reorderKey.value=item.id
      hoveredTrayId.value='';hideTrayPopup(true)
    }
    reorderGhost.value={item,x:event.clientX,y:event.clientY}
    const tile=document.elementFromPoint(event.clientX,event.clientY)?.closest<HTMLElement>('.np-tray-tile')
    const targetId=tile?.querySelector<HTMLElement>('.np-tray-main')?.dataset.trayId
    if(targetId&&targetId!==item.id){
      const rows=orderedTray.value
      const target=rows.find(row=>row.id===targetId)
      if(target&&target.pinned===item.pinned){
        const list=[...rows]
        const from=list.findIndex(row=>row.id===item.id)
        const to=list.findIndex(row=>row.id===targetId)
        if(from>=0&&to>=0&&from!==to){
          const [row]=list.splice(from,1)
          list.splice(to,0,row)
          tray.value=list
        }
      }
    }
    event.preventDefault();event.stopPropagation()
  }
  const end=async(event:PointerEvent)=>{
    if(event.pointerId!==state.pointerId)return
    cleanup()
    try{if(node.hasPointerCapture(state.pointerId))node.releasePointerCapture(state.pointerId)}catch{}
    reorderKey.value='';reorderGhost.value=undefined
    if(!moved){reorderState=undefined;flushTrayRefresh();return}
    suppressClick=true;window.setTimeout(()=>{suppressClick=false},0)
    const keys=orderedTray.value.map(row=>row.app_key)
    try{await invoke('tray_reorder',{keys})}
    catch(err){report(err);trayRefreshPending=true}
    finally{reorderState=undefined;flushTrayRefresh()}
  }
  reorderState=state
  try{node.setPointerCapture(e.pointerId)}catch{}
  window.addEventListener('pointermove',move,true)
  window.addEventListener('pointerup',end,true)
  window.addEventListener('pointercancel',end,true)
}
async function togglePin(item:TrayIcon){
  try{const list=await invoke<TrayIcon[]>('tray_set_pin',{id:item.id,pinned:!item.pinned});tray.value=list;markAlerting(list)}
  catch(e){report(e)}
}
async function setDnd(){
  if(busy.value)return
  busy.value='dnd'
  try{dnd.value=await invoke<boolean>('notification_set_dnd',{enabled:!dnd.value})}
  catch(e){report(e)}finally{busy.value=''}
}
async function toggleCapture(){
  if(busy.value)return
  busy.value='toast'
  try{toast.value=await invoke<ToastStatus>('notification_set_toast',{enabled:!toast.value.capture})}
  catch(e){report(e)}finally{busy.value=''}
}
async function toggleSuppress(){
  if(busy.value)return
  busy.value='suppress'
  try{toast.value=await invoke<ToastStatus>('notification_set_toast',{suppressNative:!toast.value.suppress_native})}
  catch(e){report(e)}finally{busy.value=''}
}
async function requestAccess(){
  if(busy.value)return
  busy.value='access'
  try{toast.value=await invoke<ToastStatus>('toast_request_access')}
  catch(e){report(e)}finally{busy.value=''}
}
async function clickNotification(id:string){
  hoveredTrayId.value='';hideTrayPopup(true)
  try{await invoke('notification_click',{id})}catch(e){report(e)}
}
async function dismissNotification(id:string){
  try{await invoke('notification_dismiss',{id})}catch(e){report(e)}
}
async function clearNotifications(){
  if(busy.value)return
  busy.value='clear'
  hoveredTrayId.value='';hideTrayPopup(true)
  try{await invoke('notification_clear')}catch(e){report(e)}finally{busy.value=''}
}
async function closePanel(){
  hoveredTrayId.value='';hideTrayPopup(true)
  try{await invoke('notification_panel_hide')}catch{/* Already closed. */}
}

function measureLayout(){
  // Hidden panels keep receiving notifications and resizing their content; a
  // layout request while collapsed would otherwise re-show the native window.
  if(!panelVisible)return
  const card=cardEl.value
  if(!card)return
  const rect=card.getBoundingClientRect()
  if(!rect.width||!rect.height)return
  const scale=pixelRatio()
  const width=Math.ceil(rect.width+PAD*2),height=Math.ceil(rect.height+PAD*2)
  const key=`${width}x${height}@${scale}`
  if(key===lastLayout)return
  lastLayout=key
  void invoke('notification_panel_layout',{width,height,scale,pad:PAD}).catch(()=>{lastLayout=''})
}
function scheduleLayout(){
  cancelAnimationFrame(layoutFrame)
  layoutFrame=requestAnimationFrame(()=>{void nextTick(measureLayout)})
}
async function loadTheme(){
  try{
    const cfg=await invoke<{theme?:DockTheme}>('get_config')
    if(cfg?.theme&&typeof cfg.theme==='object')theme.value=cfg.theme
  }catch{/* Keep defaults. */}
}
function applyState(state:DockState){
  const list=Array.isArray(state.tray)?state.tray:[]
  tray.value=list
  markAlerting(list)
  trayActive.value=!!state.tray_active
  history.value=Array.isArray(state.notifications)?state.notifications:[]
  dnd.value=!!state.dnd
  if(state.toast)toast.value=state.toast
}

watch([orderedTray,history,dnd,toast,error,theme],()=>{void nextTick(scheduleLayout)},{deep:true})
watch([history,tray,theme],()=>refreshTrayPopup(),{deep:true})

onMounted(async()=>{
  await Promise.all([
    invoke<DockState>('notification_dock_state').then(applyState).catch(report),
    loadTheme(),
  ])
  channel.onmessage=event=>{
    const data=event.data||{}
    if(data.themePreview&&typeof data.themePreview==='object')theme.value=data.themePreview
    if(data.themeChanged)void loadTheme()
  }
  stops.push(()=>channel.close())
  stops.push(await listen('tray-changed',scheduleTrayRefresh))
  stops.push(await listen<NotificationItem>('notification-added',event=>{
    const item=event.payload
    if(!item||history.value.some(row=>row.id===item.id))return
    history.value=[item,...history.value].slice(0,100)
  }))
  stops.push(await listen<{id:string}>('notification-removed',event=>{
    const id=event.payload?.id
    if(!id)return
    history.value=history.value.filter(item=>item.id!==id)
  }))
  stops.push(await listen('notification-cleared',()=>{history.value=[]}))
  stops.push(await listen<{dnd:boolean}>('notification-settings',event=>{
    if(typeof event.payload?.dnd==='boolean')dnd.value=event.payload.dnd
  }))
  stops.push(await listen<ToastStatus>('toast-status',event=>{
    if(event.payload)toast.value=event.payload
  }))
  stops.push(await listen('notification-panel-anchor',()=>{
    panelVisible=true
    hoveredTrayId.value='';hideTrayPopup(true)
    lastLayout=''
    scheduleLayout()
  }))
  stops.push(await listen('notification-panel-hidden',()=>{
    panelVisible=false
    lastLayout=''
    hoveredTrayId.value='';popupHeld.value=false
    cancelTrayHide();hideTrayPopup(true)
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
  if(cardEl.value&&typeof ResizeObserver==='function'){
    observer=new ResizeObserver(scheduleLayout)
    observer.observe(cardEl.value)
  }
  void refreshTray()
  scheduleLayout()
  window.setTimeout(scheduleLayout,80)
})
onUnmounted(()=>{
  if(reorderState){reorderState.cleanup();reorderState=undefined}
  stops.forEach(stop=>stop())
  window.clearTimeout(trayTimer);window.cancelAnimationFrame(layoutFrame)
  if(trayHoverShow)window.clearTimeout(trayHoverShow)
  cancelTrayHide();hideTrayPopup(true)
  observer?.disconnect()
})
</script>

<template>
  <div class="np-stage" :style="styleVars">
    <section ref="cardEl" class="np-card" aria-label="通知与后台应用">
      <header class="np-head">
        <div><strong>通知 Dock</strong><small>{{tray.length}} 个后台应用 · {{unread}} 条通知</small></div>
        <div class="np-head-actions">
          <button type="button" class="np-icon-btn" :class="{active:dnd}" :title="dnd?'关闭勿扰模式':'开启勿扰模式'" :aria-label="dnd?'关闭勿扰模式':'开启勿扰模式'" @click="setDnd"><BellOff v-if="dnd"/><Bell v-else/></button>
          <button type="button" class="np-icon-btn" title="关闭面板" aria-label="关闭面板" @click="closePanel"><X/></button>
        </div>
      </header>

      <section class="np-section">
        <div class="np-section-title"><span>后台应用</span><button type="button" class="np-link" title="刷新托盘图标" aria-label="刷新托盘图标" @click="refreshTray"><RefreshCw/></button></div>
        <div v-if="tray.length" class="np-tray-grid" role="list">
          <div v-for="item in orderedTray" :key="item.id" class="np-tray-tile" :class="{reordering:reorderKey===item.id}" role="listitem">
            <button type="button" class="np-tray-main" :data-tray-id="item.id" :title="hoveredTrayId===item.id||reorderKey?undefined:trayTitle(item)" :aria-label="item.name||item.detail" @pointerdown.stop="beginPanelTrayReorder($event,item)" @mouseenter="trayHover($event,item)" @mouseleave="trayLeave" @click="clickTray(item,'left')" @contextmenu.prevent.stop="clickTray(item,'right')">
              <img v-if="item.icon" :src="item.icon" :class="{blank:item.blank}" alt="" draggable="false">
              <span v-else class="np-initial">{{(item.name||'?').slice(0,1).toUpperCase()}}</span>
            </button>
            <button type="button" class="np-tray-pin" :class="{active:item.pinned}" :title="item.pinned?'取消固定到通知 Dock':'固定到通知 Dock'" :aria-label="item.pinned?'取消固定':'固定'" @click.stop="togglePin(item)">
              <PinOff v-if="item.pinned"/><Pin v-else/>
            </button>
            <small>{{item.name}}</small>
          </div>
        </div>
        <p v-else class="np-empty">{{trayActive?'当前没有正在运行的后台托盘应用':'托盘宿主未启用（安全模式或已关闭）'}}</p>
      </section>

      <section class="np-section">
        <div class="np-section-title">
          <span>通知中心</span>
          <button v-if="history.length" type="button" class="np-link" :disabled="!!busy" @click="clearNotifications"><Trash2/>清空</button>
        </div>
        <div v-if="history.length" class="np-history" role="list">
          <div v-for="item in history" :key="item.id" class="np-history-row" role="listitem" @click="clickNotification(item.id)">
            <span class="np-history-mark">
              <img v-if="item.icon" :src="item.icon" alt="">
              <span v-else>{{(item.app||'?').slice(0,1).toUpperCase()}}</span>
            </span>
            <span class="np-history-copy"><b>{{item.title}}</b><small>{{item.app}}<template v-if="item.body"> · {{item.body}}</template></small></span>
            <time>{{timeLabel(item.created)}}</time>
            <button type="button" class="np-icon-btn np-history-close" aria-label="移除通知" title="移除" @click.stop="dismissNotification(item.id)"><X/></button>
          </div>
        </div>
        <p v-else class="np-empty">暂无通知</p>
      </section>

      <section class="np-section np-settings">
        <div class="np-setting-row">
          <span><b>接管 Windows Toast</b><small>{{accessText}}</small></span>
          <button v-if="toast.access!=='allowed'" type="button" class="np-chip" :disabled="!!busy" @click="requestAccess"><ShieldAlert/>授权</button>
          <button v-else type="button" class="np-toggle" :class="{on:toast.capture}" role="switch" :aria-checked="toast.capture" :disabled="!!busy" @click="toggleCapture">{{toast.capture?'已开启':'已关闭'}}</button>
        </div>
        <div class="np-setting-row">
          <span><b>隐藏 Windows 自带弹框</b><small>{{toast.suppressing?'当前由 XStar 弹出，退出时恢复原设置':'开启后由 XStar 统一弹框'}}</small></span>
          <button type="button" class="np-toggle" :class="{on:toast.suppress_native}" role="switch" :aria-checked="toast.suppress_native" :disabled="!!busy||toast.access!=='allowed'" @click="toggleSuppress">{{toast.suppress_native?'已开启':'已关闭'}}</button>
        </div>
      </section>
      <output v-if="error" class="np-error" role="alert">{{error}}</output>
    </section>
    <div v-if="reorderGhost" class="np-reorder-ghost" :style="{left:reorderGhost.x+'px',top:reorderGhost.y+'px'}">
      <img v-if="reorderGhost.item.icon" :src="reorderGhost.item.icon" :class="{blank:reorderGhost.item.blank}" alt="">
      <span v-else class="np-initial">{{(reorderGhost.item.name||'?').slice(0,1).toUpperCase()}}</span>
    </div>
  </div>
</template>

<style>
html,body,#notification-panel-root{margin:0;width:max-content;height:auto;overflow:hidden;background:transparent}
.np-stage,.np-stage *{box-sizing:border-box}
.np-stage{--accent:#b9a8ff;--ink:#f3f4ff;--muted:#9da3c0;width:max-content;padding:10px;color:var(--ink);font-family:'Segoe UI','Microsoft YaHei UI','Microsoft YaHei',sans-serif;font-size:12px;line-height:1.4;user-select:none;cursor:default}
.np-card{display:flex;flex-direction:column;gap:10px;width:340px;max-height:760px;padding:12px;border:1px solid #ffffff22;border-radius:18px;background:linear-gradient(165deg,#1d213af7,#15182ef7);box-shadow:inset 0 0 18px #04061a80,inset 0 1px 0 #ffffff12;backdrop-filter:blur(26px) saturate(130%);overflow-y:auto;scrollbar-width:thin;scrollbar-color:#ffffff2a transparent}
.np-head{display:flex;align-items:center;justify-content:space-between;gap:10px}
.np-head>div:first-child{display:flex;flex-direction:column;min-width:0}
.np-head strong{font-size:13px;font-weight:650}
.np-head small{color:var(--muted);font-size:10px}
.np-head-actions{display:flex;gap:2px}
.np-icon-btn{display:grid;place-items:center;width:26px;height:26px;padding:0;border:0;border-radius:8px;background:transparent;color:#aab0cc;cursor:pointer;transition:background .14s,color .14s}
.np-icon-btn:hover{background:#ffffff14;color:#fff}
.np-icon-btn.active{color:var(--accent);background:color-mix(in srgb,var(--accent) 16%,transparent)}
.np-icon-btn svg{width:14px;height:14px}
.np-section{display:flex;flex-direction:column;gap:7px;min-width:0}
.np-section+.np-section{padding-top:10px;border-top:1px solid #ffffff12}
.np-section-title{display:flex;align-items:center;justify-content:space-between;color:#cdd1e8;font-size:11px;font-weight:600;letter-spacing:.02em}
.np-link{display:inline-flex;align-items:center;gap:4px;padding:2px 5px;border:0;border-radius:6px;background:transparent;color:#9aa1c0;font:inherit;font-size:10.5px;cursor:pointer}
.np-link:hover{color:var(--accent);background:#ffffff0f}
.np-link svg{width:12px;height:12px}
.np-tray-grid{display:grid;grid-template-columns:repeat(5,minmax(0,1fr));gap:4px;max-height:184px;overflow-y:auto;scrollbar-width:thin;scrollbar-color:#ffffff2a transparent;padding-right:2px}
.np-tray-tile{position:relative;display:flex;flex-direction:column;align-items:center;gap:3px;min-width:0;padding:3px 2px 4px;border-radius:11px}
.np-tray-tile:hover{background:#ffffff0c}
.np-tray-tile.reordering{opacity:.35}
.np-tray-main{display:grid;place-items:center;width:38px;height:38px;padding:6px;border:0;border-radius:10px;background:#ffffff0a;cursor:pointer;transition:background .14s,transform .14s;touch-action:none}
.np-tray-main:hover{background:#ffffff1a;transform:translateY(-1px)}
.np-tray-main img{width:100%;height:100%;object-fit:contain;transition:opacity .06s linear}
.np-tray-main img.blank{opacity:0}
.np-tray-tile small{display:block;width:100%;overflow:hidden;color:#9da3c0;font-size:9.5px;text-align:center;text-overflow:ellipsis;white-space:nowrap}
.np-tray-pin{position:absolute;top:0;right:2px;display:grid;place-items:center;width:18px;height:18px;padding:0;border:0;border-radius:6px;background:#1c2038e6;color:#8b92b2;opacity:0;cursor:pointer;transition:opacity .14s,color .14s,background .14s}
.np-tray-tile:hover .np-tray-pin,.np-tray-pin.active,.np-tray-pin:focus-visible{opacity:1}
.np-tray-pin:hover{background:#2b3054;color:#fff}
.np-tray-pin.active{color:var(--accent)}
.np-tray-pin svg{width:11px;height:11px}
.np-initial{display:grid;place-items:center;width:100%;height:100%;font-weight:650;color:#161629;border-radius:26%;background:linear-gradient(135deg,var(--accent),#8b7cf6)}
.np-reorder-ghost{position:fixed;z-index:100;pointer-events:none;display:grid;place-items:center;width:38px;height:38px;padding:6px;transform:translate(-50%,-50%) scale(1.08);border-radius:10px;background:#181b32ee;box-shadow:0 12px 28px #0009;opacity:.95}
.np-reorder-ghost img{width:100%;height:100%;object-fit:contain}
.np-reorder-ghost img.blank{opacity:0}
.np-empty{margin:0;padding:8px 2px;color:#838aa9;font-size:11px;text-align:center}
.np-history{display:flex;flex-direction:column;gap:3px;max-height:168px;overflow:auto;scrollbar-width:thin;scrollbar-color:#ffffff2a transparent}
.np-history-row{display:flex;align-items:center;gap:8px;padding:6px 6px;border-radius:10px;cursor:pointer;transition:background .14s}
.np-history-row:hover{background:#ffffff0e}
.np-history-mark{display:grid;place-items:center;flex:none;width:28px;height:28px;border-radius:8px;background:#ffffff0d;overflow:hidden}
.np-history-mark img{width:20px;height:20px;object-fit:contain}
.np-history-mark>span{font-size:11px;font-weight:650;color:var(--accent)}
.np-history-copy{display:flex;flex:1;min-width:0;flex-direction:column;gap:1px}
.np-history-copy b{overflow:hidden;font-size:11.5px;font-weight:600;text-overflow:ellipsis;white-space:nowrap}
.np-history-copy small{overflow:hidden;color:#8e95b5;font-size:10px;text-overflow:ellipsis;white-space:nowrap}
.np-history-row time{flex:none;color:#767d9d;font-size:9.5px}
.np-history-close{flex:none;width:22px;height:22px;opacity:0}
.np-history-row:hover .np-history-close,.np-history-close:focus-visible{opacity:1}
.np-settings{gap:6px}
.np-setting-row{display:flex;align-items:center;justify-content:space-between;gap:10px}
.np-setting-row>span{display:flex;flex-direction:column;gap:1px;min-width:0}
.np-setting-row b{font-size:11px;font-weight:600}
.np-setting-row small{color:#8e95b5;font-size:9.5px;line-height:1.35}
.np-toggle,.np-chip{flex:none;padding:4px 9px;border:1px solid #ffffff1c;border-radius:8px;background:#ffffff0a;color:#c9cee6;font:inherit;font-size:10px;cursor:pointer;transition:background .14s,border-color .14s,color .14s}
.np-toggle.on{background:color-mix(in srgb,var(--accent) 20%,transparent);border-color:color-mix(in srgb,var(--accent) 55%,transparent);color:#fff}
.np-toggle:disabled,.np-chip:disabled{opacity:.5;cursor:default}
.np-chip{display:inline-flex;align-items:center;gap:4px;color:var(--accent);border-color:color-mix(in srgb,var(--accent) 45%,transparent)}
.np-chip svg{width:11px;height:11px}
.np-chip:hover:not(:disabled){background:color-mix(in srgb,var(--accent) 18%,transparent)}
.np-error{margin:0;padding:6px 8px;border:1px solid #f48a9a55;border-radius:9px;background:#f48a9a12;color:#ffb3bf;font-size:10.5px;line-height:1.4}
@media(prefers-reduced-motion:reduce){.np-tray-main{transition:none!important}}
</style>
