<script setup lang="ts">
import {computed,nextTick,onMounted,onUnmounted,ref,watch} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen,type UnlistenFn} from '@tauri-apps/api/event'
import {ChevronRight} from 'lucide-vue-next'

type PopupTask={
  hwnd:number;pid:number;app:string;title:string;minimized:boolean;active:boolean
  alerting?:boolean
}
type PopupNotification={
  id:string;source:string;app:string;app_id:string;title:string;body:string;icon:string;level:string;created:number;silent:boolean
}
type PopupPayload={
  kind:'windows'|'hover'|'tray'
  name:string
  app?:string
  alerting?:boolean
  messages?:PopupNotification[]
  windows?:PopupTask[]
  accent?:string
  hint?:string
}

// Transparent padding around the visual card keeps the drop shadow inside the
// popup window. The Rust side overlaps it with the gap to the dock button so
// the pointer can travel from the button to the card without crossing a dead
// zone that would close the card.
const PAD=10

const payload=ref<PopupPayload|null>(null)
const stageEl=ref<HTMLElement|null>(null)
const stops:UnlistenFn[]=[]
const blinkOn=ref(true)
let layoutFrame=0,lastLayout='',busy=false,observer:ResizeObserver|undefined,blinkTimer=0

const accent=computed(()=>/^#[0-9a-f]{6}$/i.test(payload.value?.accent||'')?payload.value!.accent!:'#b9a8ff')
const tasks=computed(()=>payload.value?.windows||[])
const messages=computed(()=>payload.value?.messages||[])
const kind=computed(()=>payload.value?.kind||'hover')
const mark=computed(()=>(payload.value?.name||payload.value?.app||'?').slice(0,1).toUpperCase())
// Blink the attention mark with a low-frequency JS timer instead of a CSS
// infinite animation: the popup is a transparent window, and an infinite
// animation keeps its compositor running at 60fps.
watch(()=>!!payload.value?.alerting,alerting=>{
  if(blinkTimer){window.clearInterval(blinkTimer);blinkTimer=0}
  blinkOn.value=true
  if(alerting)blinkTimer=window.setInterval(()=>{blinkOn.value=!blinkOn.value},530)
},{immediate:true})

function timeLabel(ms:number){
  try{return new Date(ms).toLocaleTimeString('zh-CN',{hour:'2-digit',minute:'2-digit'})}catch{return ''}
}
async function layout(){
  if(!payload.value)return
  const card=stageEl.value?.querySelector<HTMLElement>('.popup-card')
  if(!card)return
  const rect=card.getBoundingClientRect()
  if(!rect.width||!rect.height)return
  const scale=window.devicePixelRatio||1
  const width=Math.ceil(rect.width+PAD*2),height=Math.ceil(rect.height+PAD*2)
  const key=`${width}x${height}@${scale}`
  if(key===lastLayout)return
  lastLayout=key
  try{await invoke('dock_popup_layout',{width,height,scale,pad:PAD})}
  catch{lastLayout=''}
}
function scheduleLayout(){
  cancelAnimationFrame(layoutFrame)
  layoutFrame=requestAnimationFrame(()=>{void nextTick(()=>{void layout()})})
}
async function apply(next:PopupPayload){
  payload.value=next
  lastLayout=''
  await nextTick()
  scheduleLayout()
  window.setTimeout(scheduleLayout,80)
}
async function hold(on:boolean){
  try{await invoke('dock_popup_hold',{hold:on})}catch{/* The owner may already be gone. */}
}
async function hide(){
  try{await invoke('dock_popup_hide')}catch{/* Already hidden. */}
}
async function closeThen(action:()=>Promise<unknown>){
  if(busy)return
  busy=true
  await hide()
  try{await action()}catch{/* The window or tray icon may have disappeared. */}
  finally{busy=false}
}
function chooseTask(task:PopupTask){
  void closeThen(async()=>{
    if(task.active)await invoke('toggle_window',{hwnd:task.hwnd,pid:task.pid,active:true})
    else await invoke('activate_window',{hwnd:task.hwnd,pid:task.pid})
  })
}
function openMessage(note:PopupNotification){
  void closeThen(()=>invoke('notification_click',{id:note.id}))
}

onMounted(async()=>{
  try{
    stops.push(await listen<PopupPayload>('dock-popup-data',event=>{
      if(event.payload)void apply(event.payload)
    }))
  }catch{/* The snapshot below is enough when events are unavailable. */}
  try{
    const current=await invoke<PopupPayload|null>('dock_popup_state')
    if(current&&typeof current==='object')await apply(current)
  }catch{/* The owner will send the data again on the next hover. */}
  if(stageEl.value&&typeof ResizeObserver==='function'){
    observer=new ResizeObserver(()=>scheduleLayout())
    observer.observe(stageEl.value)
  }
})
onUnmounted(()=>{
  stops.forEach(stop=>stop())
  cancelAnimationFrame(layoutFrame)
  if(blinkTimer){window.clearInterval(blinkTimer);blinkTimer=0}
  observer?.disconnect()
  observer=undefined
})
</script>

<template>
  <div ref="stageEl" class="popup-stage" :style="{'--accent':accent}" @pointerenter="hold(true)" @pointerleave="hold(false)">
    <div v-if="payload" class="popup-card" role="dialog" :aria-label="`${payload.name} 消息列表`">
      <div class="popup-head">
        <span class="popup-mark" :class="{alerting:payload.alerting,blink:payload.alerting&&blinkOn}" aria-hidden="true">{{mark}}</span>
        <strong>{{payload.name}}</strong>
        <small v-if="kind==='windows'">{{tasks.length}} 个窗口</small>
        <small v-else-if="messages.length">{{messages.length}} 条消息</small>
        <small v-else-if="payload.alerting" class="alerting">有新消息</small>
      </div>
      <div v-if="kind!=='windows'&&messages.length" class="popup-messages">
        <button v-for="note in messages" :key="note.id" type="button" class="popup-message" :title="note.body||note.title" @click="openMessage(note)">
          <span class="popup-message-mark" aria-hidden="true">
            <img v-if="note.icon" :src="note.icon" alt="">
            <span v-else>{{(note.app||'?').slice(0,1).toUpperCase()}}</span>
          </span>
          <span class="popup-message-copy"><b>{{note.title}}</b><small v-if="note.body">{{note.body}}</small></span>
          <time>{{timeLabel(note.created)}}</time>
        </button>
      </div>
      <p v-else-if="kind!=='windows'&&payload.hint" class="popup-hint">{{payload.hint}}</p>
      <div v-if="kind==='windows'||tasks.length" class="popup-windows">
        <button v-for="task in tasks" :key="task.hwnd" type="button" :class="{active:task.active,minimized:task.minimized,alerting:task.alerting}" :title="task.title" @click="chooseTask(task)">
          <span class="window-state-dot" aria-hidden="true"></span>
          <span class="window-title">{{task.title}}</span>
          <span v-if="task.minimized" class="window-badge">已最小化</span>
          <span v-else-if="task.alerting" class="window-badge alert">新消息</span>
          <ChevronRight class="window-open-glyph" aria-hidden="true"/>
        </button>
      </div>
    </div>
  </div>
</template>

<style>
html,body,#dock-popup-root{margin:0;width:max-content;min-width:1px;height:auto;overflow:hidden;background:transparent}
.popup-stage{box-sizing:border-box;width:max-content;padding:10px;color:#eef0ff;font-family:'Segoe UI','Microsoft YaHei UI','Microsoft YaHei',sans-serif;font-size:12px;line-height:1.4;user-select:none}
.popup-card{display:flex;flex-direction:column;gap:6px;box-sizing:border-box;width:288px;max-height:540px;padding:8px;border:1px solid color-mix(in srgb,var(--accent,#b9a8ff) 22%,#ffffff24);border-radius:16px;background:linear-gradient(180deg,color-mix(in srgb,#202542 94%,var(--accent,#b9a8ff)) 0%,#12152afa 100%);backdrop-filter:blur(26px) saturate(135%);box-shadow:inset 0 0 18px #04061a80,inset 0 1px 0 #ffffff16;overflow-x:hidden;overflow-y:auto;scrollbar-width:thin;scrollbar-color:#ffffff2e transparent}
.popup-card::-webkit-scrollbar{width:6px}
.popup-card::-webkit-scrollbar-thumb{border-radius:999px;background:#ffffff2e}
.popup-head{display:flex;align-items:center;gap:8px;min-width:0;padding:3px 5px 5px;border-bottom:1px solid #ffffff10}
.popup-mark{display:grid;place-items:center;flex:none;width:22px;height:22px;border-radius:7px;background:color-mix(in srgb,var(--accent,#b9a8ff) 20%,transparent);color:var(--accent,#b9a8ff);font-size:11px;font-weight:700;line-height:1}
.popup-mark.alerting{background:color-mix(in srgb,var(--accent,#b9a8ff) 34%,transparent);box-shadow:0 0 0 1px color-mix(in srgb,var(--accent,#b9a8ff) 55%,transparent)}
.popup-mark.alerting.blink{background:color-mix(in srgb,var(--accent,#b9a8ff) 20%,transparent);box-shadow:none}
.popup-head strong{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-size:12px;font-weight:600;letter-spacing:.01em;color:#f4f5ff}
.popup-head small{flex:none;margin-left:auto;padding:2px 6px;border-radius:999px;background:#ffffff10;color:#aeb2ca;font-size:10px;line-height:1.25;font-weight:500}
.popup-head small.alerting{background:color-mix(in srgb,var(--accent,#b9a8ff) 20%,transparent);color:var(--accent,#b9a8ff)}
.popup-messages{display:flex;flex-direction:column;gap:2px;max-height:300px;overflow-y:auto;scrollbar-width:thin;scrollbar-color:#ffffff2e transparent}
.popup-message{display:flex;align-items:flex-start;gap:8px;width:100%;min-width:0;min-height:0;padding:8px;border:1px solid transparent;border-radius:10px;background:transparent;color:#dfe2f4;font:inherit;text-align:left;white-space:normal;overflow:visible;cursor:pointer;transition:background .14s,border-color .14s}
.popup-message:hover{background:color-mix(in srgb,var(--accent,#b9a8ff) 11%,#ffffff06);border-color:color-mix(in srgb,var(--accent,#b9a8ff) 24%,transparent)}
.popup-message-mark{display:grid;place-items:center;flex:none;width:28px;height:28px;border-radius:8px;background:#ffffff0d;overflow:hidden}
.popup-message-mark img{width:20px;height:20px;object-fit:contain}
.popup-message-mark>span{font-size:11px;font-weight:650;color:var(--accent,#b9a8ff)}
.popup-message-copy{display:flex;flex:1;min-width:0;flex-direction:column;gap:1px}
.popup-message-copy b{overflow:hidden;font-size:12px;font-weight:600;line-height:1.35;color:#f4f5ff;text-overflow:ellipsis;white-space:nowrap}
.popup-message-copy small{display:-webkit-box;overflow:hidden;margin-left:0;color:#9aa1c0;font-size:10.5px;line-height:1.4;white-space:normal;word-break:break-word;-webkit-box-orient:vertical;-webkit-line-clamp:2}
.popup-message time{flex:none;color:#7f86a6;font-size:9.5px;line-height:1.5}
.popup-hint{margin:2px 5px;padding:8px 2px;color:#9aa1c0;font-size:11px;line-height:1.5}
.popup-windows{display:flex;flex-direction:column;gap:2px;max-height:460px;overflow-x:hidden;overflow-y:auto;scrollbar-width:thin;scrollbar-color:#ffffff2e transparent}
.popup-windows button{position:relative;display:flex;align-items:center;gap:9px;width:100%;min-width:0;min-height:36px;box-sizing:border-box;padding:7px 8px;border:1px solid transparent;border-radius:10px;background:transparent;color:#dfe2f4;font:inherit;text-align:left;white-space:nowrap;overflow:hidden;cursor:pointer;transition:background .14s,border-color .14s,color .14s}
.popup-windows button:hover,.popup-windows button.active{background:color-mix(in srgb,var(--accent,#b9a8ff) 11%,#ffffff06);border-color:color-mix(in srgb,var(--accent,#b9a8ff) 24%,transparent);color:#fff}
.popup-windows button:active{transform:scale(.985)}
.window-state-dot{flex:none;width:6px;height:6px;border-radius:50%;background:#737a98;box-shadow:0 0 0 2px #ffffff08}
.popup-windows button.active .window-state-dot{background:var(--accent,#b9a8ff);box-shadow:0 0 8px color-mix(in srgb,var(--accent,#b9a8ff) 58%,transparent)}
.popup-windows button.minimized .window-state-dot{background:transparent;border:1px solid #7f86a6;box-shadow:none}
.popup-windows button.alerting .window-state-dot{background:#fbbf24;box-shadow:0 0 8px #fbbf2499}
.window-title{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-size:12.5px;line-height:1.3}
.window-badge{flex:none;padding:1px 5px;border-radius:5px;background:#ffffff0d;color:#9ea4c0;font-size:9.5px;line-height:1.4}
.window-badge.alert{background:color-mix(in srgb,var(--accent,#b9a8ff) 22%,transparent);color:var(--accent,#b9a8ff)}
.window-open-glyph{flex:none;width:14px;height:14px;color:#7f86a6;opacity:0;transform:translateX(-3px);transition:opacity .14s,transform .14s,color .14s}
.popup-windows button:hover .window-open-glyph,.popup-windows button.active .window-open-glyph{opacity:1;transform:none;color:var(--accent,#b9a8ff)}
</style>
