<script setup lang="ts">
import {onMounted,onUnmounted,ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen,type UnlistenFn} from '@tauri-apps/api/event'
import {Bell,ChevronUp,LayoutGrid,Monitor,PanelBottomClose,Search,Settings,SlidersHorizontal} from 'lucide-vue-next'
import ProgramIcon from './ProgramIcon.vue'
import {launchProgram} from './programs'
import {dockMenu,dockLabel,useDockTasks,useThumbnails,useAppNotifications,type DockItem} from './dockTasks'
import TrayPanel from './TrayPanel.vue'

const pins=ref<string[]>([]),enabled=ref(false),error=ref('')
const systemOpen=ref(false)
const stops:UnlistenFn[]=[]
let timeout=0
function report(e:unknown){error.value=String(e);clearTimeout(timeout);timeout=window.setTimeout(()=>error.value='',3500)}
const {items,icons,activate,toggle}=useDockTasks(()=>enabled.value,()=>pins.value,report)
const {preview,clear}=useThumbnails()
const {forItem:notificationsFor}=useAppNotifications()
function hoverLabel(item:DockItem){
  const base=dockLabel(item)
  const notes=notificationsFor(item).slice(0,3)
  if(!notes.length)return base
  return `${base}\n${notes.map(note=>`${note.title}${note.body?`：${note.body}`:''}`).join('\n')}`
}
const utilities=[['show-desktop','显示桌面',Monitor],['settings','XStar 设置',Settings],['restore','恢复 Windows 任务栏',PanelBottomClose]] as const
function action(action:string){void invoke('bar_action',{action}).catch(report)}
function focusDock(){void invoke('dock_focus').catch(()=>{})}
function click(item:DockItem){
  if(!item.windows.length)return launchProgram(item.id??item.name).catch(report)
  const activeWindow=item.windows.find(task=>task.active)
  if(activeWindow)return toggle(activeWindow)
  if(item.windows.length===1)return toggle(item.windows[0])
  return invoke('show_group',{name:item.key}).catch(report)
}
async function load(){
  const cfg=await invoke<{pins:string[];theme:{color?:string}|null}>('get_config')
  pins.value=cfg.pins
  if(cfg.theme?.color)document.body.style.setProperty('--accent',cfg.theme.color)
  enabled.value=true
}
onMounted(async()=>{
  stops.push(await listen<boolean>('bar-enabled',e=>{if(e.payload)void load().catch(report);else enabled.value=false}))
  stops.push(await listen<string[]>('bar-pins',e=>pins.value=e.payload))
  await load().catch(report)
  const outside=(event:PointerEvent)=>{if(systemOpen.value&&!((event.target as Element)?.closest('.system-popover,.system-actions'))){systemOpen.value=false}}
  window.addEventListener('pointerdown',outside,true)
  stops.push(()=>window.removeEventListener('pointerdown',outside,true))
})
onUnmounted(()=>{clearTimeout(timeout);stops.forEach(stop=>stop())})
</script>
<template>
  <div class="task-strip" aria-label="XStar 任务栏" @mouseenter="focusDock">
    <button class="start" aria-label="开始" title="开始" @click="action('start')"><LayoutGrid/></button>
    <button aria-label="全局搜索" title="全局搜索" @click="action('search')"><Search/></button>
    <div class="pinned" @contextmenu.prevent="dockMenu().catch(report)" @wheel="e=>{(e.currentTarget as HTMLElement).scrollLeft+=e.deltaY}">
      <button v-for="item in items" :key="item.key" :title="hoverLabel(item)" :aria-label="dockLabel(item)" class="dock-item" :class="{running:item.windows.length,foreground:item.windows.some(t=>t.active),attention:item.windows.some(t=>t.alerting)}" @contextmenu.stop.prevent="clear();dockMenu(item).catch(report)" @click="click(item)" @mouseenter="preview($event,item.windows[0])" @mouseleave="clear">
        <ProgramIcon v-if="item.pinned&&item.id" :id="item.id"/>
        <span v-else class="app native-icon"><img v-if="icons.get(item.key)" :src="icons.get(item.key)" alt=""><Monitor v-else/></span>
        <span v-if="item.windows.length>1" class="window-count">{{item.windows.length}}</span>
      </button>
    </div>
    <span v-if="error" role="alert">{{error}}</span>
      <div class="system-actions"><button aria-label="系统区" title="系统区" :aria-expanded="systemOpen" @click="systemOpen=!systemOpen"><ChevronUp/></button><div v-if="systemOpen" class="system-popover" role="menu">
       <TrayPanel compact/><hr><button @click="action('quick')"><SlidersHorizontal/>快速设置</button><button @click="action('notifications')"><Bell/>通知中心与日历</button><button @click="action('tray-settings')"><Settings/>系统图标与任务栏</button>
     </div></div>
     <button v-for="[key,label,icon] in utilities" :key="key" :aria-label="label" :title="label" @click="action(key)"><component :is="icon"/></button>
  </div>
</template>
<style>
body{--accent:#baabff;overflow:hidden;background:#15172c}
.task-strip{display:flex;height:100vh;align-items:center;gap:3px;padding:0 8px;box-shadow:inset 0 1px #ffffff20;background:linear-gradient(100deg,#242643,#17182b);user-select:none}
.task-strip .start{color:var(--accent)}.task-strip .start svg{width:23px;height:23px}
.task-strip .pinned{display:flex;align-items:center;gap:4px;flex:1;min-width:0;height:100%;justify-content:safe center;overflow:auto hidden;scrollbar-width:none}
.task-strip button:hover .app{transform:translateY(-1px) scale(1.05)}
.task-strip img{-webkit-user-drag:none}
@media(max-width:740px){.task-strip>button{padding-inline:5px}.task-strip{gap:0;padding:0 3px}}
.task-strip .pinned .dock-item{padding:4px 7px 7px}.task-strip .app{width:29px;height:29px}
.task-strip .window-count{font-size:10px;min-width:15px;height:15px}
.system-actions{position:relative;display:flex}.system-popover{position:absolute;right:0;bottom:calc(100% + 10px);display:grid;gap:0;width:min(340px,calc(100vw - 24px));max-height:min(620px,calc(100vh - 24px));padding:12px;border:1px solid #ffffff24;border-radius:18px;background:#1b1f38f5;backdrop-filter:blur(28px);box-shadow:0 20px 58px #0008;overflow:hidden}.system-popover>.tray-panel{width:100%;max-height:none;padding:0;border:0;border-radius:0;background:transparent;box-shadow:none;backdrop-filter:none}.system-popover>.tray-panel footer{display:none}.system-popover>hr{border:0;border-top:1px solid #ffffff1c;width:100%;margin:10px 0}.system-popover>button{display:flex;align-items:center;justify-content:flex-start;gap:9px;width:100%;min-height:38px;padding:8px 10px;border-radius:10px;white-space:nowrap}.system-popover>button:hover{background:#ffffff12;color:var(--accent)}
.task-strip [role=alert]{position:absolute;left:50%;transform:translateX(-50%);background:#392445;padding:8px;z-index:2;border-radius:8px}
</style>
