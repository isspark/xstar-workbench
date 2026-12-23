<script setup lang="ts">
import {computed,nextTick,onMounted,onUnmounted,ref,watch} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {AppWindow,ArrowUpRight,Check,ChevronDown,Clock3,Ellipsis,File,Folder,FolderPlus,LayoutGrid,Moon,PanelBottom,Pin,PinOff,Power,RotateCw,Search,SearchX,Timer,X} from 'lucide-vue-next'
import ProgramIcon from './ProgramIcon.vue'
import {fileKey} from './fileLibrary'
import {alphabetic,refreshPrograms,launchProgram,loadIcons,readRecent,clearRecent,programName,type Card} from './programs'
import {apps,type DockItem,type Task} from './dockTasks'

const props=defineProps<{items:DockItem[];cards:Card[];canEdit:boolean;saving:boolean;dock:boolean}>()
const emit=defineEmits<{done:[],error:[message:unknown],activate:[task:Task],add:[card:string,id:string],manage:[],pinDock:[id:string,fixed:boolean]}>()
const dockPin=computed(()=>props.items.find(i=>i.pinned&&i.id===menu.value?.row.id))
type Entry={id:string;name:string;folder?:boolean}
type Result=Entry & {kind:'app'|'desktop'|'window';task?:Task;letter?:string}
const memberKey=(row:Result)=>row.kind==='desktop'?fileKey(row.id):row.id
type Section={title:string;rows:Result[];shelf?:'recent'|'pins'|'dock'}
const categories={all:'全部',app:'应用',desktop:'桌面文件',window:'窗口'}
const category=ref<keyof typeof categories>('all')
const query=ref(''),term=computed(()=>query.value.trim().toLowerCase())
const loading=ref(true),busy=ref(false),files=ref<Entry[]>([]),icons=ref(new Map<string,string>())
const history=ref(readRecent()),favorites=ref<string[]>([])
const root=ref<HTMLElement>(),list=ref<HTMLElement>(),search=ref<HTMLInputElement>(),popup=ref<HTMLElement>()
const selected=ref(''),menu=ref<{row:Result;key:string;left:number;top:number}>(),indexOpen=ref(false)
const expanded=ref(false)
type PowerAction='shutdown'|'restart'
type PowerStatus={remaining:number;action:PowerAction}
const powerOpen=ref(false),powerMode=ref<'menu'|'schedule-shutdown'|'schedule-restart'>('menu'),shutdownLeft=ref<number|null>(null),shutdownAction=ref<PowerAction|null>(null),shutdownMinutes=ref(30),powerBusy=ref(false)
const presets=[15,30,60,120]
try{
  const ids=JSON.parse(localStorage.getItem('xstar-start-pins')??'[]')
  if(Array.isArray(ids))favorites.value=ids.filter(id=>typeof id==='string')
}catch{/* A damaged local pin list should not prevent opening Start. */}

const programs=computed<Result[]>(()=>alphabetic.value.map(app=>({...app,kind:'app'})))
const desktop=computed<Result[]>(()=>files.value.map(file=>({...file,kind:'desktop'})))
const windows=computed<Result[]>(()=>props.items.flatMap(item=>item.windows
  .filter(task=>matches(item.name+' '+task.title))
  .map(task=>({id:`w${task.hwnd}`,name:task.title,kind:'window' as const,task}))))
function matches(name:string){return name.toLowerCase().includes(term.value)}
const results=computed(()=>{
  const rows:Result[]=[]
  if(category.value==='all'||category.value==='app')rows.push(...programs.value.filter(a=>matches(a.name)))
  if(category.value==='all'||category.value==='desktop')rows.push(...desktop.value.filter(f=>matches(f.name)))
  if(category.value==='all'||category.value==='window')rows.push(...windows.value)
  return rows
})
const shelves=computed<Section[]>(()=>{
  if(term.value||category.value!=='all')return []
  const sections:Section[]=[]
  const entries=new Map([...programs.value,...desktop.value].map(v=>[v.id,v]))
  function resolve(ids:string[]){
    const rows:Result[]=[]
    for(const id of ids){
      const row=entries.get(id)
      if(row)rows.push(row)
      else if(apps.includes(id))rows.push({id,name:programName(id),kind:'app'})
    }
    return rows
  }
  const recent=resolve(history.value),pins=resolve(favorites.value)
  if(recent.length)sections.push({title:'最近打开',rows:recent,shelf:'recent'})
  if(pins.length)sections.push({title:'已固定',rows:pins,shelf:'pins'})
  if(!sections.length){
    const dock=resolve(props.items.filter(i=>i.pinned&&!i.id?.startsWith('exe:')).slice(0,6).map(i=>i.id??i.name))
    if(dock.length)sections.push({title:'Dock 快捷方式',rows:dock,shelf:'dock'})
  }
  return sections
})
const catalogue=computed<Section[]>(()=>{
  const groups=new Map<string,Result[]>()
  for(const row of results.value){
    const label=term.value?categories[row.kind]:row.letter??categories[row.kind]
    if(!groups.has(label))groups.set(label,[])
    groups.get(label)!.push(row)
  }
  return [...groups].map(([title,rows])=>({title,rows}))
})
const sections=computed(()=>[...shelves.value,...catalogue.value])
const letters=computed(()=>catalogue.value.filter(s=>s.title.length===1).map(s=>s.title))
const activeCount=computed(()=>loading.value?'正在读取…':term.value?`${results.value.length} 个结果`:'')
const visibleRows=(s:Section)=>s.shelf==='pins'&&!expanded.value?s.rows.slice(0,6):s.rows
const rowKey=(s:Section,r:Result)=>(s.shelf??'list')+':'+r.id
const ordered=computed(()=>sections.value.flatMap(s=>visibleRows(s).map(row=>({row,key:rowKey(s,row)}))))

function formatCountdown(total:number){
  const seconds=Math.max(0,Math.floor(total)),hours=Math.floor(seconds/3600),minutes=Math.floor(seconds%3600/60),rest=seconds%60
  const pad=(value:number)=>String(value).padStart(2,'0')
  return hours?`${hours}:${pad(minutes)}:${pad(rest)}`:`${pad(minutes)}:${pad(rest)}`
}
const countdown=computed(()=>shutdownLeft.value==null?'':formatCountdown(shutdownLeft.value))
const powerLabel=computed(()=>shutdownAction.value==='restart'?'重启':'关机')
const scheduleIsRestart=computed(()=>powerMode.value==='schedule-restart')
const scheduleAction=computed<PowerAction>(()=>scheduleIsRestart.value?'restart':'shutdown')
function dismiss(){menu.value=undefined;indexOpen.value=false;powerOpen.value=false;powerMode.value='menu'}
function outside(e:Event){
  if(!(e.target as Element).closest('.start-flyout,.start-more,.start-index-toggle,.start-power-toggle'))dismiss()
}
function escape(e:Event){
  if(menu.value||indexOpen.value||powerOpen.value){e.preventDefault();dismiss();search.value?.focus()}
  else if(query.value){e.preventDefault();resetSearch()}
}
function togglePower(){
  menu.value=undefined;indexOpen.value=false
  powerOpen.value=!powerOpen.value;powerMode.value='menu'
}
function openSchedule(action:PowerAction){
  const target=action==='restart'?'schedule-restart':'schedule-shutdown'
  powerMode.value=powerMode.value===target?'menu':target
  if(powerMode.value!=='menu'&&shutdownLeft.value!=null&&shutdownAction.value===action)shutdownMinutes.value=Math.max(1,Math.ceil(shutdownLeft.value/60))
}
async function refreshShutdownStatus(){
  try{
    const status=await invoke<PowerStatus|null>('shutdown_status')
    shutdownLeft.value=status?.remaining??null
    shutdownAction.value=status?.action??null
  }catch{/* Keep the last known state if status cannot be read. */}
}
async function power(action:PowerAction|'hibernate'){
  if(powerBusy.value)return
  if(action==='shutdown'&&!confirm('确定要立刻关机吗？'))return
  if(action==='restart'&&!confirm('确定要立刻重启吗？'))return
  powerBusy.value=true
  try{
    await invoke('power_action',{action})
    if(action==='shutdown'||action==='restart'){shutdownLeft.value=null;shutdownAction.value=null}
    powerOpen.value=false
    emit('done')
  }catch(e){emit('error',e)}finally{powerBusy.value=false}
}
async function schedulePowerOff(){
  if(powerBusy.value)return
  const action=scheduleAction.value,label=action==='restart'?'重启':'关机'
  const minutes=Math.floor(Number(shutdownMinutes.value))
  if(!Number.isFinite(minutes)||minutes<1||minutes>43200){emit('error',`定时${label}时间需为 1 到 43200 分钟`);return}
  powerBusy.value=true
  try{
    await invoke(action==='restart'?'schedule_restart':'schedule_shutdown',{seconds:minutes*60})
    await refreshShutdownStatus()
    powerMode.value='menu'
  }catch(e){emit('error',e)}finally{powerBusy.value=false}
}
async function cancelShutdown(){
  if(powerBusy.value)return
  powerBusy.value=true
  try{await invoke('cancel_shutdown');shutdownLeft.value=null;shutdownAction.value=null;powerMode.value='menu'}
  catch(e){emit('error',e)}finally{powerBusy.value=false}
}
function resetSearch(){query.value='';search.value?.focus()}
function filter(key:keyof typeof categories){category.value=key;search.value?.focus()}
watch([category,query],()=>{dismiss();selected.value='';list.value?.scrollTo(0,0)})
async function toggleIndex(){
  menu.value=undefined;powerOpen.value=false
  indexOpen.value=!indexOpen.value
  await nextTick()
  if(indexOpen.value)root.value?.querySelector<HTMLButtonElement>('.alphabet button:enabled')?.focus({preventScroll:true})
}
function jump(letter:string){
  dismiss()
  const section=list.value?.querySelector<HTMLElement>(`[data-letter="${letter}"]`)
  section?.scrollIntoView({block:'start'})
  selected.value=section?.querySelector<HTMLElement>('.start-row')?.dataset.key??''
  search.value?.focus({preventScroll:true})
}
function searchKey(e:KeyboardEvent){
  if(e.isComposing||!['ArrowUp','ArrowDown','Enter'].includes(e.key))return
  e.preventDefault()
  const rows=ordered.value
  if(!rows.length)return
  const i=rows.findIndex(r=>r.key===selected.value)
  if(e.key==='Enter'){
    if(i>=0)void launch(rows[i].row)
    else if(term.value&&!loading.value)void launch(rows[0].row)
    return
  }
  const next=e.key==='ArrowDown'?(i+1)%rows.length:i<=0?rows.length-1:i-1
  selected.value=rows[next].key
  list.value?.querySelector<HTMLElement>(`[data-key="${CSS.escape(selected.value)}"]`)?.scrollIntoView({block:'nearest'})
}
async function actions(e:MouseEvent,row:Result,key:string){
  if(row.task)return
  if(menu.value?.key===key){dismiss();return}
  indexOpen.value=false;powerOpen.value=false
  const anchor=(e.currentTarget as HTMLElement).closest('.start-row')!.getBoundingClientRect()
  const area=root.value!.getBoundingClientRect()
  menu.value={row,key,left:0,top:0}
  await nextTick()
  if(!menu.value||!popup.value)return
  const {width,height}=popup.value.getBoundingClientRect()
  menu.value.left=Math.max(8,Math.min(anchor.right-area.left-width,area.width-width-8))
  menu.value.top=Math.max(8,anchor.bottom-area.top+height+8<=area.height?anchor.bottom-area.top:anchor.top-area.top-height)
  popup.value.querySelector('button')?.focus({preventScroll:true})
}
function pin(id:string){
  const next=favorites.value.includes(id)?favorites.value.filter(x=>x!==id):[id,...favorites.value]
  try{localStorage.setItem('xstar-start-pins',JSON.stringify(next));favorites.value=next}
  catch{emit('error','无法保存固定项目，请检查本地存储空间')}
  dismiss();search.value?.focus({preventScroll:true})
}
async function launch(row?:Result){
  if(!row||busy.value)return
  if(row.task)return emit('activate',row.task)
  busy.value=true
  try{
    if(row.kind==='app')await launchProgram(row.id)
    else await invoke('desktop_open',{id:row.id,reveal:false})
    if(!disposed)emit('done')
  }catch(e){emit('error',e)}finally{busy.value=false}
}
async function windowsSearch(){
  try{await invoke('bar_action',{action:'windows-search'});emit('done')}catch(e){emit('error',e)}
}

const observer=new IntersectionObserver(entries=>{
  const ids:string[]=[]
  for(const entry of entries)if(entry.isIntersecting){
    ids.push((entry.target as HTMLElement).dataset.program!)
    observer.unobserve(entry.target)
  }
  void loadIcons(ids)
},{rootMargin:'300px'})
const vLazy={mounted:(el:HTMLElement)=>{if(el.dataset.program)observer.observe(el)},unmounted:(el:HTMLElement)=>observer.unobserve(el)}
let disposed=false,dialog:HTMLDialogElement|null,powerTick=0
onMounted(async()=>{
  dialog=root.value!.closest('dialog')
  dialog?.addEventListener('cancel',escape)
  document.addEventListener('pointerdown',outside,true)
  document.addEventListener('focusin',outside,true)
  window.addEventListener('resize',dismiss)
  void refreshShutdownStatus()
  powerTick=window.setInterval(()=>{void refreshShutdownStatus()},1000)
  const [a,f]=await Promise.allSettled([refreshPrograms(),invoke<Entry[]>('desktop_entries')])
  if(disposed)return
  if(a.status==='rejected')emit('error',a.reason)
  if(f.status==='fulfilled')files.value=f.value.sort((a,b)=>a.name.localeCompare(b.name,'zh-CN',{numeric:true}))
  else emit('error',f.reason)
  loading.value=false
  for(let i=0;i<files.value.length&&!disposed;i+=48){
    const ids=files.value.slice(i,i+48).map(f=>f.id)
    try{for(const [id,url] of await invoke<[string,string|null][]>('desktop_icons',{ids}))icons.value.set(id,url??'')}catch{break}
  }
})
onUnmounted(()=>{
  disposed=true;observer.disconnect();clearInterval(powerTick);dialog?.removeEventListener('cancel',escape)
  document.removeEventListener('pointerdown',outside,true);document.removeEventListener('focusin',outside,true)
  window.removeEventListener('resize',dismiss)
})
</script>

<template>
  <div ref="root" class="start-shell">
    <div class="start-top">
      <div class="start-search">
        <Search/>
        <input ref="search" v-model="query" type="search" aria-label="全局搜索" autofocus placeholder="搜索应用、桌面文件和窗口" @keydown="searchKey">
        <button v-if="query" aria-label="清空搜索" @click="resetSearch"><X/></button>
      </div>
      <div class="start-power-wrap">
        <button type="button" class="start-power-toggle" :class="{scheduled:shutdownLeft!=null}" :aria-expanded="powerOpen" :aria-label="shutdownLeft!=null?'电源选项，距离定时'+powerLabel+' '+countdown:'电源选项'" :title="shutdownLeft!=null?'定时'+powerLabel+'剩余 '+countdown:'电源选项'" @click="togglePower">
          <Power/>
          <span v-if="shutdownLeft!=null" class="start-power-count">{{countdown}}</span>
        </button>
        <div v-if="powerOpen" class="start-flyout start-power" role="menu" aria-label="电源选项">
          <div v-if="shutdownLeft!=null" class="start-power-active" role="status"><Timer/><span><b>{{countdown}}</b> 后{{powerLabel}}</span><button type="button" :disabled="powerBusy" @click="cancelShutdown">取消</button></div>
          <button type="button" role="menuitem" :disabled="powerBusy" @click="power('shutdown')"><Power/>立刻关机</button>
          <button type="button" role="menuitem" :disabled="powerBusy" @click="power('restart')"><RotateCw/>立刻重启</button>
          <button type="button" role="menuitem" :disabled="powerBusy" :aria-pressed="powerMode==='schedule-shutdown'" @click="openSchedule('shutdown')"><Timer/>定时关机</button>
          <button type="button" role="menuitem" :disabled="powerBusy" :aria-pressed="powerMode==='schedule-restart'" @click="openSchedule('restart')"><Timer/>定时重启</button>
          <button type="button" role="menuitem" :disabled="powerBusy" @click="power('hibernate')"><Moon/>休眠</button>
          <div v-if="powerMode!=='menu'" class="start-power-schedule">
            <label>多少分钟后{{scheduleIsRestart?'重启':'关机'}}
              <input v-model.number="shutdownMinutes" type="number" min="1" max="43200" inputmode="numeric" :aria-label="'定时'+(scheduleIsRestart?'重启':'关机')+'分钟数'" @keydown.enter.prevent="schedulePowerOff">
            </label>
            <div class="start-power-presets">
              <button v-for="m in presets" :key="m" type="button" @click="shutdownMinutes=m">{{m<60?m+' 分钟':m/60+' 小时'}}</button>
            </div>
            <button type="button" class="start-power-start" :disabled="powerBusy" @click="schedulePowerOff"><Timer/>开始倒计时</button>
          </div>
        </div>
      </div>
    </div>
    <div class="start-nav" role="group" aria-label="搜索范围">
      <button v-for="(label,key) in categories" :key="key" :aria-pressed="category===key" @click="filter(key)">{{label}}</button>
      <button class="system-search" title="打开 Windows 搜索" aria-label="打开 Windows 搜索" @click="windowsSearch"><span>Windows 搜索</span><ArrowUpRight/></button>
      <button v-if="letters.length>1" class="start-index-toggle" :aria-expanded="indexOpen" aria-label="按字母跳转" @click="toggleIndex">A–Z<ChevronDown :class="{flipped:indexOpen}"/></button>
      <span v-else-if="activeCount" role="status" class="start-count">{{activeCount}}</span>
    </div>
    <div class="start-scroll">
      <div class="start-results" ref="list" @scroll="dismiss" @pointerdown="selected=''">
        <div v-for="section in sections" :key="section.title" :data-letter="section.title" :class="section.shelf?'start-shelf':'start-section'">
          <div v-if="section.shelf" class="start-heading">
            <component :is="section.shelf==='recent'?Clock3:section.shelf==='pins'?Pin:PanelBottom"/>
            {{section.title}}
            <button v-if="section.shelf==='recent'" @click="clearRecent();history=[]">清空</button>
            <button v-if="section.shelf==='pins'&&section.rows.length>6" @click="expanded=!expanded">{{expanded?'收起':'全部 '+section.rows.length}}<ChevronDown :class="{flipped:expanded}"/></button>
          </div>
          <div v-else class="start-heading" :class="{'letter-heading':section.title.length===1}">{{section.title}}</div>
          <div class="start-grid">
            <div v-for="row in visibleRows(section)" :key="row.id" v-lazy class="start-row" :data-key="rowKey(section,row)" :data-program="row.kind==='app'?row.id:undefined"
              :class="{highlighted:selected===rowKey(section,row)||menu?.key===rowKey(section,row)}" @contextmenu.prevent="actions($event,row,rowKey(section,row))">
              <button class="start-result" :title="row.name" @click="launch(row)">
                <ProgramIcon v-if="row.kind==='app'" :id="row.id"/>
                <span v-else class="app native-icon"><img v-if="icons.get(row.id)" :src="icons.get(row.id)" alt=""><component v-else :is="row.task?AppWindow:row.folder?Folder:File"/></span>
                <span class="start-name">{{row.name}}</span>
              </button>
              <button v-if="!row.task" class="start-more" :aria-expanded="menu?.key===rowKey(section,row)" :aria-label="row.name+' 的更多操作'" title="更多操作" @click="actions($event,row,rowKey(section,row))"><Ellipsis/></button>
            </div>
          </div>
        </div>
        <div v-if="!sections.length" class="start-empty">
          <template v-if="loading"><LayoutGrid/>正在读取应用…</template>
          <template v-else><SearchX/><b>{{term?'没有匹配的结果':'暂无'+categories[category]}}</b>
            <span>{{term?'试试更短的关键词，或扩大搜索范围。':'切换到其他分类，或使用 Windows 搜索。'}}</span>
            <button v-if="category!=='all'" @click="filter('all')">查看全部</button><button v-else @click="windowsSearch">Windows 搜索<ArrowUpRight/></button>
          </template>
        </div>
      </div>
    </div>
    <div v-if="indexOpen" class="start-flyout alphabet" role="group" aria-label="选择首字母">
      <button v-for="letter in '#ABCDEFGHIJKLMNOPQRSTUVWXYZ'" :key="letter" :disabled="!letters.includes(letter)" @click="jump(letter)">{{letter}}</button>
    </div>
    <div v-if="menu" ref="popup" class="start-flyout start-actions" :style="{left:menu.left+'px',top:menu.top+'px'}" role="group" :aria-label="menu.row.name+' 的操作'">
      <button @click="pin(menu.row.id)"><component :is="favorites.includes(menu.row.id)?PinOff:Pin"/>{{favorites.includes(menu.row.id)?'取消固定':'固定到开始'}}</button>
      <button v-if="dock&&menu.row.kind==='app'" :disabled="saving" @click="emit('pinDock',dockPin?.key??menu.row.id,!dockPin)"><PanelBottom/>{{dockPin?'从 Dock 取消固定':'固定到 Dock'}}</button>
      <template v-if="!menu.row.task&&canEdit">
        <div class="start-actions-label">添加到分组</div>
        <button v-for="c in cards" :key="c.id" :disabled="saving||c.apps.includes(memberKey(menu.row))" @click="emit('add',c.id,memberKey(menu.row))"><Check v-if="c.apps.includes(memberKey(menu.row))"/><FolderPlus v-else/><span :title="c.name">{{c.name}}</span></button>
        <button v-if="!cards.length" @click="emit('manage')"><FolderPlus/>新建分组</button>
      </template>
    </div>
  </div>
</template>
<style src="./start.css"></style>
