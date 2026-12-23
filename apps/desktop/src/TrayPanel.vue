<script setup lang="ts">
import {onMounted,onUnmounted,ref} from 'vue'
import {RefreshCw,SlidersHorizontal} from 'lucide-vue-next'
import {invoke} from '@tauri-apps/api/core'
import {listen,type UnlistenFn} from '@tauri-apps/api/event'

const props=defineProps<{compact?:boolean}>()
const emit=defineEmits<{ready:[];activated:[]}>()
type TrayItem={id:string;name:string;detail:string;available:boolean;icon:string;blank?:boolean;hidden?:boolean;pinned?:boolean}
const items=ref<TrayItem[]>([]),loading=ref(false),error=ref('')
const host=ref(false)
let timer=0,changeTimer=0,unlisten:UnlistenFn|undefined,disposed=false
async function request<T>(command:string){
  let timeout=0
  const limit=new Promise<never>((_,reject)=>{
    timeout=window.setTimeout(()=>reject(new Error('读取托盘图标超时，请稍后重试')),5000)
  })
  try{
    return await Promise.race([invoke<T>(command),limit])
  }finally{window.clearTimeout(timeout)}
}
async function refresh(){
  if(loading.value)return
  loading.value=true;error.value=''
  try{
    if(host.value){
      items.value=await request<TrayItem[]>('tray_snapshot')
    }else{
      try{
        items.value=await request<TrayItem[]>('tray_snapshot')
        host.value=true
      }catch{
        // Safe mode or the dock host is switched off: fall back to Explorer.
        items.value=await request<TrayItem[]>('tray_items')
      }
    }
  }
  catch(e){error.value=String(e)}
  finally{loading.value=false}
  emit('ready')
}
function scheduleRefresh(){
  window.clearTimeout(changeTimer)
  changeTimer=window.setTimeout(()=>{void refresh()},80)
}
async function open(item:TrayItem){
  if(!item.available&&!host.value)return
  try{
    if(host.value)await invoke('tray_click',{id:item.id,button:'left'})
    else await invoke('tray_activate',{id:item.id})
    emit('activated')
  }
  catch(e){error.value=String(e)}
}
onMounted(()=>{
  // tray-changed pushes updates; a slow periodic poll only reconciles misses.
  refresh();timer=window.setInterval(refresh,30000)
  listen('tray-changed',scheduleRefresh).then(stop=>{if(disposed)stop();else unlisten=stop}).catch(()=>{})
})
onUnmounted(()=>{disposed=true;clearInterval(timer);clearTimeout(changeTimer);unlisten?.()})
</script>

<template>
  <section class="tray-panel" :class="{compact:props.compact}" aria-label="隐藏的托盘图标">
    <header class="tray-panel-head">
      <div class="tray-panel-title">
        <span class="tray-panel-mark"><SlidersHorizontal/></span>
        <div><h3>系统区</h3><p>{{host?`${items.length} 个后台托盘应用`:`${items.length} 个隐藏图标`}}</p></div>
      </div>
      <button class="tray-refresh" type="button" :disabled="loading" aria-label="刷新隐藏图标" title="刷新隐藏图标" @click="refresh"><RefreshCw :class="{spinning:loading}"/></button>
    </header>
    <p v-if="error" class="tray-panel-error" role="alert">{{error}}</p>
    <div v-if="loading&&!items.length" class="tray-panel-empty">正在读取隐藏图标…</div>
    <div v-else-if="!items.length&&!error" class="tray-panel-empty">当前没有隐藏的托盘图标</div>
    <div v-else class="tray-icon-grid" role="list">
      <button v-for="item in items" :key="item.id" type="button" class="tray-icon-item" :class="{disabled:!item.available&&!host,vanish:item.blank}" :disabled="!item.available&&!host" :title="item.name||item.detail" :aria-label="item.name||item.detail" role="listitem" @click="open(item)" @contextmenu.prevent.stop="host&&invoke('tray_click',{id:item.id,button:'right'}).catch(()=>{})">
        <img v-if="item.icon" :src="item.icon" :class="{blank:item.blank}" :alt="item.name||'托盘图标'" draggable="false">
        <span v-else class="tray-initial">{{(item.name||'?').slice(0,1).toUpperCase()}}</span>
      </button>
    </div>
    <footer v-if="!props.compact">仅显示当前运行中的隐藏托盘图标</footer>
  </section>
</template>

<style>
.tray-panel,.tray-panel *{box-sizing:border-box}
.tray-panel{width:min(360px,100%);max-width:100%;display:flex;flex-direction:column;align-items:stretch;gap:12px;min-width:0;padding:14px;border:1px solid color-mix(in srgb,var(--line,#ffffff1f) 90%,transparent);border-radius:18px;background:linear-gradient(180deg,color-mix(in srgb,var(--base,#171a2d) 94%,#fff 2%),color-mix(in srgb,var(--base,#171a2d) 97%,#000 3%));color:var(--ink,#f3f4ff);box-shadow:0 20px 64px #05071980;backdrop-filter:blur(28px) saturate(130%)}
.tray-panel.compact{gap:10px}
.tray-panel header.tray-panel-head{display:flex;align-items:center;justify-content:space-between;width:100%;height:auto;min-height:40px;margin:0;padding:0;background:transparent;border:0;gap:10px}
.tray-panel-title{display:flex;align-items:center;flex:1 1 auto;min-width:0;gap:10px}
.tray-panel-title>div{display:block;flex:1;min-width:0}
.tray-panel-title h3{display:block;margin:0;font-size:14px;font-weight:650;line-height:1.25;letter-spacing:.01em;white-space:nowrap}
.tray-panel-title p{display:block;overflow:hidden;margin:2px 0 0;color:var(--muted,#aeb2ca);font-size:10.5px;line-height:1.3;text-overflow:ellipsis;white-space:nowrap}
.tray-panel-mark{display:grid;place-items:center;flex:none;width:32px;height:32px;border:1px solid color-mix(in srgb,var(--accent,#b9a8ff) 18%,transparent);border-radius:10px;background:color-mix(in srgb,var(--accent,#b9a8ff) 16%,transparent);color:var(--accent,#b9a8ff)}
.tray-panel-mark svg{width:16px;height:16px}
.tray-refresh{display:grid;place-items:center;flex:none;width:30px;height:30px;min-width:30px;min-height:30px;padding:0;border:1px solid transparent;border-radius:9px;background:#ffffff08;color:#aeb2ca;cursor:pointer;transition:background .16s,color .16s,border-color .16s}
.tray-refresh:hover:not(:disabled){border-color:color-mix(in srgb,var(--accent,#b9a8ff) 22%,transparent);background:color-mix(in srgb,var(--accent,#b9a8ff) 13%,transparent);color:var(--accent,#b9a8ff)}
.tray-refresh:disabled{cursor:default;opacity:.65}
.tray-refresh svg{width:15px;height:15px}
.tray-refresh .spinning{animation:tray-spin .8s linear infinite}
@keyframes tray-spin{to{transform:rotate(360deg)}}
.tray-icon-grid{display:grid;grid-template-columns:repeat(5,minmax(0,1fr));gap:7px;width:100%;padding:1px}
.tray-icon-item{display:grid;place-items:center;width:100%;aspect-ratio:1;min-width:0;min-height:0;padding:13px;border:1px solid transparent;border-radius:13px;background:transparent;color:inherit;cursor:pointer;transition:background .16s,border-color .16s,transform .16s}
.tray-icon-item:hover:not(:disabled){border-color:color-mix(in srgb,var(--accent,#b9a8ff) 28%,transparent);background:color-mix(in srgb,var(--accent,#b9a8ff) 12%,transparent);transform:translateY(-1px)}
.tray-icon-item:active:not(:disabled){transform:scale(.94)}
.tray-icon-item img{display:block;width:100%;height:100%;max-width:32px;max-height:32px;object-fit:contain;image-rendering:auto;filter:drop-shadow(0 2px 4px #0006);-webkit-user-drag:none;transition:opacity .06s linear}
.tray-icon-item img.blank{opacity:0}
.tray-icon-item .tray-initial{display:grid;place-items:center;width:28px;height:28px;border-radius:9px;background:linear-gradient(135deg,var(--accent,#b9a8ff),#8b7cf6);color:#161629;font-weight:650;font-size:12px}
.tray-icon-item.disabled{opacity:.4;cursor:default}
.tray-panel-empty{padding:24px 10px;color:var(--muted,#aeb2ca);font-size:12px;text-align:center}
.tray-panel-error{margin:0;padding:8px 10px;border:1px solid #f48a9a55;border-radius:10px;background:#f48a9a10;color:#ffb3bf;font-size:11px;line-height:1.4}
.tray-panel footer{display:block;width:100%;padding-top:1px;color:var(--muted,#aeb2ca);font-size:10px;opacity:.8}
</style>
