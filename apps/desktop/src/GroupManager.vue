<script setup lang="ts">
import {computed,nextTick,onMounted,onUnmounted,ref,watch} from 'vue'
import {ArrowDown,ArrowUp,Check,Ellipsis,Folder,FolderOpen,FolderPlus,LayoutGrid,PanelBottom,PenLine,Plus,Search,SlidersHorizontal,Trash2,X,Eye,EyeOff} from 'lucide-vue-next'
import {files,fileKey,isFileKey,hiddenFiles,setFileVisibility,refreshFiles} from './fileLibrary'
import {alphabetic,loadIcons,programName,refreshPrograms,resolvePin,type Card} from './programs'
import ProgramIcon from './ProgramIcon.vue'

const props=defineProps<{
  cards:Card[];pins:string[];initial:string;canEdit:boolean;dock:boolean;busy:boolean
  save:(cards:Card[],pins:string[])=>Promise<boolean>
}>()
const emit=defineEmits<{done:[],customize:[],plugins:[]}>()
type View='members'|'create'|'rename'|'delete'|'library'
const view=ref<View>('members'),id=ref(props.initial==='dock-add'?'dock':props.initial),more=ref(false)
const name=ref(''),query=ref(''),pending=ref<string[]>([]),loading=ref(false),loadError=ref('')
const input=ref<HTMLInputElement>(),menuButton=ref<HTMLButtonElement>(),panel=ref<HTMLDivElement>()
const current=computed(()=>props.cards.find(c=>c.id===id.value))
const dockMode=computed(()=>id.value==='dock')
const allowed=computed(()=>dockMode.value?props.dock:props.canEdit)
const index=computed(()=>props.cards.findIndex(c=>c.id===id.value))
const list=computed(()=>dockMode.value?props.pins:current.value?.apps??[])
const title=computed(()=>dockMode.value?'Dock':current.value?.name??'桌面分组')
const duplicate=computed(()=>props.cards.some(c=>(view.value==='create'||id.value!==c.id)&&c.name.toLowerCase()===name.value.trim().toLowerCase()))
const limit=256
const included=computed(()=>new Set(dockMode.value?list.value.map(resolvePin):list.value))
const showFiles=ref(false)
const libraryFiles=computed(()=>files.value.map(f=>({id:fileKey(f.id),name:f.name})).sort((a,b)=>a.name.localeCompare(b.name,'zh-CN',{numeric:true})))
const matches=computed(()=>{
  const term=query.value.trim().toLowerCase()
  const all=showFiles.value?libraryFiles.value:alphabetic.value
  return all.filter(p=>p.name.toLowerCase().includes(term))
})
const observer=new IntersectionObserver(entries=>{
  const ids:string[]=[]
  for(const e of entries)if(e.isIntersecting){ids.push((e.target as HTMLElement).dataset.program!);observer.unobserve(e.target)}
  void loadIcons(ids)
},{rootMargin:'160px'})
const vIcon={mounted:(el:HTMLElement)=>observer.observe(el),unmounted:(el:HTMLElement)=>observer.unobserve(el)}
watch([query,showFiles],()=>panel.value?.scrollTo(0,0))
function escape(e:Event){
  if(more.value){e.preventDefault();more.value=false;menuButton.value?.focus()}
  else if(view.value!=='members'){e.preventDefault();if(!props.busy)show('members')}
}
const root=ref<HTMLDivElement>()
let dialog:HTMLDialogElement|null
onMounted(()=>{dialog=root.value!.closest('dialog');dialog?.addEventListener('cancel',escape);if(props.initial==='dock-add'&&allowed.value)void show('library')})
onUnmounted(()=>{observer.disconnect();dialog?.removeEventListener('cancel',escape)})
function pick(key:string){if(!props.busy){id.value=key;show('members')}}
async function show(next:View){
  more.value=false;view.value=next;showFiles.value=false
  name.value=next==='rename'?title.value:''
  pending.value=[];query.value='';loadError.value=''
  await nextTick()
  panel.value?.scrollTo(0,0)
  input.value?.focus();input.value?.select()
  if(next==='library'){
    loading.value=true
    try{await Promise.all([refreshPrograms(),dockMode.value?null:refreshFiles()])}catch(e){loadError.value=String(e)}finally{loading.value=false}
  }
}
async function saveName(){
  const text=name.value.trim()
  if(!text||duplicate.value||props.busy)return
  const create=view.value==='create',key=create?crypto.randomUUID():id.value
  const next=create?[...props.cards,{id:key,name:text,apps:[]}]:props.cards.map(c=>c.id===key?{...c,name:text}:c)
  if(await props.save(next,props.pins))pick(key)
}
async function remove(){
  const next=props.cards.filter(c=>c.id!==id.value)
  const key=next[Math.min(index.value,next.length-1)]?.id??''
  if(await props.save(next,props.pins))pick(key)
}
function shift<T>(rows:T[],pos:number,step:number){
  const next=rows.slice();const [row]=next.splice(pos,1);next.splice(pos+step,0,row);return next
}
function moveGroup(step:number){more.value=false;void props.save(shift(props.cards,index.value,step),props.pins)}
function saveItems(items:string[]){
  if(dockMode.value)return props.save(props.cards,items)
  return props.save(props.cards.map(c=>c.id===id.value?{...c,apps:items}:c),props.pins)
}
function toggle(key:string){pending.value=pending.value.includes(key)?pending.value.filter(k=>k!==key):[...pending.value,key]}
async function add(){
  if(pending.value.length&&await saveItems([...list.value,...pending.value]))show('members')
}
</script>

<template>
  <div ref="root" class="organizer" @pointerdown="e=>{if(!(e.target as Element).closest('.org-more'))more=false}" @focusin="e=>{if(!(e.target as Element).closest('.org-more'))more=false}">
    <div class="org-sidebar" aria-label="分组列表">
      <div class="org-label">桌面分组 <span>{{cards.length}} / 12</span></div>
      <div class="org-groups">
        <button v-for="c in cards" :key="c.id" :aria-pressed="id===c.id&&view!=='create'" :disabled="busy" @click="pick(c.id)">
          <component :is="id===c.id?FolderOpen:Folder"/><span :title="c.name">{{c.name}}</span><small>{{c.apps.length}}</small>
        </button>
        <button v-if="canEdit" class="org-new" :disabled="busy||cards.length>=12" @click="show('create')"><Plus/>新建分组</button>
      </div>
      <button class="org-dock" :aria-pressed="dockMode&&view!=='create'" :disabled="busy" @click="pick('dock')"><PanelBottom/>Dock<small>{{pins.length}}</small></button>
    </div>
    <div class="org-content">
      <template v-if="view==='create'||view==='rename'">
        <form class="org-form" @submit.prevent="saveName">
          <div class="org-symbol"><component :is="view==='create'?FolderPlus:PenLine"/></div>
          <b>{{view==='create'?'新建分组':'重命名分组'}}</b>
          <label>分组名称<input ref="input" v-model="name" required maxlength="24" placeholder="例如：设计、阅读、常用工具"></label>
          <div v-if="duplicate" role="alert">已有同名分组，请换一个名称。</div>
          <div class="org-actions"><button type="button" :disabled="busy" @click="show('members')">取消</button><button class="org-primary" :disabled="busy||!name.trim()||duplicate">{{view==='create'?'创建分组':'保存名称'}}</button></div>
        </form>
      </template>
      <div v-else-if="view==='delete'" class="org-form">
        <div class="org-symbol danger"><Trash2/></div><b>删除「{{title}}」？</b>
        <p>只移除分组卡片，应用和文件都会保留。隐藏的文件可右键桌面空白处恢复。</p>
        <div class="org-actions"><button :disabled="busy" @click="show('members')">取消</button><button class="org-delete" :disabled="busy" @click="remove">删除分组</button></div>
      </div>
      <div v-else-if="!allowed" class="org-empty"><LayoutGrid/><b>{{dockMode?'Dock':'应用分组'}} 已停用</b><button class="org-primary" @click="emit('plugins')">前往插件中心</button></div>
      <template v-else-if="view==='library'">
        <div class="org-head"><b :title="title">添加到「{{title}}」</b><small>已选 {{pending.length}} 项</small></div>
        <div v-if="!dockMode" class="org-source"><button :aria-pressed="!showFiles" @click="showFiles=false;query=''">应用</button><button :aria-pressed="showFiles" @click="showFiles=true;query=''">桌面文件</button></div>
        <label class="launch-search"><Search/><input ref="input" type="search" v-model="query" aria-label="筛选可添加的项目" :placeholder="dockMode?'搜索 Dock 快捷方式':showFiles?'搜索文件、文件夹及快捷方式':'搜索已安装的应用'"></label>
        <div ref="panel" class="org-scroll org-library">
          <p v-if="loading&&!matches.length">正在读取应用…</p>
          <p v-else-if="loadError" role="alert">{{loadError}}</p>
          <p v-else-if="!matches.length">没有匹配的项目</p>
          <button v-for="p in matches" :key="p.id" v-icon :data-program="p.id" :title="p.name" :aria-pressed="pending.includes(p.id)||included.has(p.id)" :disabled="busy||included.has(p.id)||(!pending.includes(p.id)&&list.length+pending.length>=limit)" @click="toggle(p.id)">
            <ProgramIcon :id="p.id"/><span>{{p.name}}</span><EyeOff v-if="showFiles&&hiddenFiles.has(p.id.slice(5))" aria-label="已在桌面隐藏"/><Check v-if="included.has(p.id)||pending.includes(p.id)"/><Plus v-else/>
          </button>
        </div>
        <div class="org-bottom"><span>{{dockMode?'Dock 快捷方式':showFiles?'桌面文件':'已安装应用'}} · {{matches.length}}</span><button :disabled="busy" @click="show('members')">取消</button><button class="org-primary" :disabled="busy||!pending.length" @click="add">确认添加</button></div>
      </template>
      <template v-else>
        <div class="org-head">
          <b :title="title">{{title}}</b>
          <div v-if="current" class="org-more">
            <button ref="menuButton" aria-label="分组操作" title="分组操作" :aria-expanded="more" @click="more=!more"><Ellipsis/></button>
            <div v-if="more" class="org-pop">
              <button @click="show('rename')"><PenLine/>重命名</button>
              <button :disabled="busy||index<=0" @click="moveGroup(-1)"><ArrowUp/>上移分组</button>
              <button :disabled="busy||index===cards.length-1" @click="moveGroup(1)"><ArrowDown/>下移分组</button>
              <button class="danger" @click="show('delete')"><Trash2/>删除分组</button>
            </div>
          </div>
          <button v-if="dockMode" aria-label="Dock 外观与位置" title="Dock 外观与位置" @click="emit('customize')"><SlidersHorizontal/></button>
          <button v-if="list.length" class="org-primary" :disabled="busy||list.length>=limit" @click="show('library')"><Plus/>{{dockMode?'添加应用':'添加项目'}}</button>
        </div>
        <div v-if="!list.length" class="org-empty">
          <div class="org-symbol"><component :is="current||dockMode?LayoutGrid:FolderPlus"/></div>
          <b>{{current?'分组还是空的':dockMode?'还没有添加应用':'创建你的第一个分组'}}</b>
          <p>{{dockMode?'把常用快捷方式固定到 Dock。':current?'添加应用或桌面文件，也可以选择已隐藏的项目。':'按用途收纳应用和文件。'}}</p>
          <button class="org-primary" @click="show(current||dockMode?'library':'create')"><Plus/>{{current?'添加项目':dockMode?'添加应用':'新建分组'}}</button>
        </div>
        <div v-else ref="panel" class="org-scroll org-members">
          <div v-for="(key,i) in list" :key="key" class="org-row">
            <small>{{String(i+1).padStart(2,'0')}}</small><ProgramIcon :id="dockMode?resolvePin(key):key"/><span :title="programName(key)">{{programName(dockMode?resolvePin(key):key)}}</span>
            <button v-if="isFileKey(key)" :title="hiddenFiles.has(key.slice(5))?'在桌面显示':'从桌面隐藏'" :aria-label="hiddenFiles.has(key.slice(5))?'在桌面显示':'从桌面隐藏'" @click="setFileVisibility([key.slice(5)],hiddenFiles.has(key.slice(5)))"><component :is="hiddenFiles.has(key.slice(5))?EyeOff:Eye"/></button>
            <button :disabled="busy||!i" aria-label="上移应用" title="上移" @click="saveItems(shift(list,i,-1))"><ArrowUp/></button>
            <button :disabled="busy||i===list.length-1" aria-label="下移应用" title="下移" @click="saveItems(shift(list,i,1))"><ArrowDown/></button>
            <button :disabled="busy" class="org-remove" :aria-label="'移除 '+programName(key)" title="移除快捷方式" @click="saveItems(list.filter(v=>v!==key))"><X/></button>
          </div>
        </div>
        <div class="org-bottom"><span role="status">{{busy?'正在保存…':`${list.length} 个项目`}}</span><button class="org-done" :disabled="busy" @click="emit('done')">完成</button></div>
      </template>
    </div>
  </div>
</template>

<style>
dialog.group-panel{--org-muted:color-mix(in srgb,currentColor 66%,transparent);--org-line:color-mix(in srgb,currentColor 11%,transparent);--org-accent:color-mix(in srgb,var(--accent) 80%,white);--org-tint:color-mix(in srgb,var(--accent) 15%,transparent);--org-menu:#26283e;width:min(788px,95vw);padding:0;overflow:hidden;border-radius:22px;background:linear-gradient(120deg,#21243af7,#17192bf7);box-shadow:0 26px 90px #03051b66}
[data-style='2'] dialog.group-panel{--org-menu:#fff;--org-accent:#534691;--org-tint:#7560d21c;background:#fafaff}
.group-panel #dialog-title{margin:0;padding:16px 18px 16px 24px;font-size:17px;gap:10px;border-bottom:1px solid var(--org-line)}
.group-panel #dialog-title>svg{color:var(--org-accent);width:21px;height:21px}
.group-panel #dialog-title button{padding:7px}.group-panel>p[role=alert]{margin:6px 16px 10px}
.organizer{display:grid;grid-template-columns:216px minmax(0,1fr);height:clamp(290px,65vh,488px);max-height:calc(92vh - 116px);font-size:14px}
.organizer :is(button,input){font-size:13px;border-radius:9px;gap:8px;transition:background .14s,color .14s}
.organizer button{min-height:34px;padding:7px 11px;white-space:nowrap}
.organizer button:focus-visible{outline:2px solid var(--org-accent);outline-offset:-2px}
.organizer button:disabled{opacity:.38}.organizer button:active{transform:none}
.organizer button svg{width:16px;height:16px}.organizer small{font-size:12px;color:var(--org-muted);font-variant-numeric:tabular-nums;margin:0;opacity:1}
.org-sidebar,.org-content{display:flex;flex-direction:column;min-height:0;min-width:0}
.org-sidebar{background:color-mix(in srgb,currentColor 3%,transparent);border-right:1px solid var(--org-line);padding:18px 12px 12px;gap:10px}
.org-label{display:flex;justify-content:space-between;padding:3px 10px;font-size:12px;color:var(--org-muted)}
.org-groups,.org-scroll{overflow:auto;scrollbar-width:thin;scrollbar-color:var(--org-line) transparent;flex:1;min-height:0}
.org-sidebar button{width:100%;justify-content:start;gap:10px;min-height:40px;margin-bottom:3px}
.org-sidebar small{margin-left:auto}.org-sidebar button[aria-pressed=true]{background:var(--org-tint);color:var(--org-accent);font-weight:600}
.org-sidebar .org-new{color:var(--org-muted);margin-top:6px}.org-dock{border:1px solid var(--org-line)}
.organizer :is(button,.org-row)>span:not(.app),.org-head b{min-width:0;text-overflow:ellipsis;white-space:nowrap;overflow:hidden;text-align:left}
.org-content{padding:0 24px}.org-head,.org-bottom,.org-row,.org-actions{display:flex;align-items:center;gap:8px}
.org-head{min-height:72px;flex:none}.org-head b,.org-form b{font-size:18px;overflow-wrap:anywhere}.org-head .org-primary,.org-head small{margin-left:auto;flex:none}
.organizer .org-primary,.organizer .org-delete{background:var(--org-accent);font-weight:600;color:#151728;padding:8px 15px}
[data-style='2'] .organizer .org-primary{color:white}.organizer .org-primary:hover{filter:brightness(1.08)}
.org-more{position:relative}.org-more>button{padding:6px;color:var(--org-muted)}
.org-more:last-child .org-pop{left:auto;right:0}
.org-head:has(.org-more:last-child) .org-more{margin-left:auto}
.org-pop{position:absolute;z-index:2;top:100%;left:0;background:var(--org-menu);box-shadow:0 12px 30px #0004;border:1px solid var(--org-line);padding:5px;border-radius:12px;min-width:138px}
.org-pop button{width:100%;justify-content:start}.organizer .danger,.org-remove:hover{color:#ff929e}.organizer .org-delete{background:#ff929e}
[data-style='2'] .organizer .danger,[data-style='2'] .org-remove:hover{color:#ac2244}
.org-empty,.org-form{flex:1;min-height:0;display:flex;flex-direction:column;align-items:center;justify-content:safe center;overflow:auto;gap:12px;text-align:center}
.org-empty b{font-size:17px}.organizer p{margin:0;color:var(--org-muted);opacity:1}.org-empty .org-primary{margin-top:8px}
.org-symbol{width:66px;height:66px;border-radius:21px;display:grid;place-items:center;color:var(--org-accent);background:linear-gradient(145deg,var(--org-tint),transparent),var(--org-tint);border:1px solid var(--org-line);margin-bottom:6px;flex:none}
.org-symbol svg{width:30px;height:30px;stroke-width:1.6}
.org-form{margin:0 auto;width:min(320px,100%);gap:18px}.org-form label{width:100%;font-size:13px;text-align:left}.org-form input{margin:8px 0 0;padding:12px}.org-actions{justify-content:flex-end;width:100%}
.org-bottom{flex:none;min-height:64px;border-top:1px solid var(--org-line)}.org-bottom span{margin-right:auto;color:var(--org-muted);font-size:12px}.org-bottom .org-done{background:var(--hover);padding-inline:22px}
.org-content .launch-search{margin:0 0 12px;flex:none}
.org-form{padding:6px}.org-form input:focus{outline:2px solid var(--org-accent);outline-offset:1px}
.org-source{display:flex;gap:6px;margin-bottom:12px}.org-source button[aria-pressed=true]{background:var(--org-tint);color:var(--org-accent)}
.org-library{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:6px;align-content:start;padding:2px 2px 14px}
.org-library button{justify-content:start;min-height:54px;border:1px solid var(--org-line)}.org-library button>svg{margin-left:auto;color:var(--org-muted)}
.org-library button[aria-pressed=true]{border-color:var(--org-accent);background:var(--org-tint)}
.organizer .app{width:30px;height:30px;flex:none}.org-row{min-height:57px;border-top:1px solid var(--org-line);gap:4px;padding:4px 0}
.org-row small{width:28px}.org-row>span:nth-child(3){flex:1;margin-left:10px}.org-row button{padding:8px;color:var(--org-muted)}.org-row .org-remove:hover{color:#ff929e;background:#ff65781c}
@media(max-width:730px){.organizer{grid-template-columns:168px minmax(0,1fr)}.org-content{padding-inline:14px}.org-library{grid-template-columns:1fr}.org-sidebar{padding-inline:8px}.org-row small{display:none}.org-pop{left:auto;right:-66px}}
@media(max-width:540px){.organizer{display:flex;flex-direction:column;height:78vh}.org-sidebar,.org-groups{flex-direction:row;display:flex;gap:4px;padding:0;flex:none}.org-sidebar{overflow:auto;padding:6px}.org-label{display:none}.org-sidebar button,.org-sidebar .org-new{width:auto;margin:0}.org-content{flex:1}.org-head{min-height:56px}.org-bottom{min-height:52px}.org-row{gap:0}.org-row button{padding:5px}}
</style>
