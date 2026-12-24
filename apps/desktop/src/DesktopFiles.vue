<script setup lang="ts">
import {computed, nextTick, onMounted, onUnmounted, ref, type Component} from 'vue'
import {files,icons,refreshFiles,fileLabel as label,hiddenFiles,setFileVisibility,fileKey,type DesktopEntry as Entry} from './fileLibrary'
import type {Card} from './programs'
import {invoke} from '@tauri-apps/api/core'
import {useIconLayout} from './iconLayout'
import {Copy, Scissors, ClipboardPaste, FolderPlus, Pencil, Grid3X3, RotateCcw, Layers, Plus} from 'lucide-vue-next'
declare function toast(message:string):void
import {ArrowUpRight, File, Folder, FolderOpen, Monitor, Palette, RefreshCw, ArrowLeft, Settings, Trash2, Eye, EyeOff, PanelsTopLeft, ArrowDownAZ} from 'lucide-vue-next'

type CardTypeOption={id:string;label:string;icon:Component;disabled?:boolean;reason?:string;added?:boolean}
const props=defineProps<{quiet:boolean;cards:Card[];showItems:boolean;cardTypes:CardTypeOption[]}>()
const emit=defineEmits<{settings:[],organize:[],studio:[],hide:[],toggleQuiet:[],toggleItems:[],error:[error:unknown],add:[group:string,keys:string[]],rename:[oldKey:string,newKey:string],addCard:[type:string]}>()
const visible=computed(()=>files.value.filter(f=>!hiddenFiles.value.has(f.id)))
const hidden=computed(()=>files.value.filter(f=>hiddenFiles.value.has(f.id)))
const submenu=ref<'groups'|'hidden'|'cards'|''>('')
const builtins:Entry[]=['此电脑','回收站'].map((name,i)=>({name,id:i?'recycle':'computer',folder:false,public:false,modified:0}))
const error=ref(''),menu=ref<HTMLElement>()
const target=ref<Entry>(),menuPoint=ref<{left:number;top:number}>()
const byDate=ref(localStorage.getItem('xstar-sort')==='date')
const collator=new Intl.Collator('zh-CN',{numeric:true,sensitivity:'base'})
const sorted=computed(()=>[...builtins,...visible.value.slice().sort((a,b)=>
  (byDate.value?b.modified-a.modified:Number(b.folder)-Number(a.folder))||collator.compare(a.name,b.name))])
const {selected,snap,marquee,style,select,reset,toggleSnap,cancel,nudge,transfer,dragging,canOpen}=useIconLayout(sorted,toast)
const chosen=computed(()=>visible.value.filter(v=>selected.value.has(v.id)))
const keys=computed(()=>chosen.value.map(v=>fileKey(v.id)))
const writable=computed(()=>chosen.value.length>0&&chosen.value.every(v=>!v.public))
const operation=ref<'rename'|'mkdir'|'recycle'>(),form=ref<HTMLDialogElement>(),input=ref<HTMLInputElement>()
const filename=ref(''),operationError=ref(''),busy=ref(false),cut=ref<string[]>([]),snapshot=ref<Entry[]>([])
let copiedIds:string[]=[]
const prompts={rename:'重命名',mkdir:'新建文件夹',recycle:'移到回收站'}
async function prompt(op:'rename'|'mkdir'|'recycle'){
  if(busy.value)return
  closeMenu()
  if(op!=='mkdir'&&!writable.value)return toast('请选择个人桌面上的项目')
  if(op==='rename'&&chosen.value.length!==1)return toast('请选择一个项目重命名')
  snapshot.value=op==='mkdir'?[]:[...chosen.value]
  operation.value=op;operationError.value=''
  filename.value=op==='rename'?snapshot.value[0].name:'新建文件夹'
  await nextTick();form.value?.showModal();input.value?.focus()
  const dot=filename.value.lastIndexOf('.')
  input.value?.setSelectionRange(0,dot>0&&!snapshot.value[0]?.folder?dot:filename.value.length)
}
async function edit(op:'copy'|'cut'|'paste'|'rename'|'mkdir'|'recycle',folder?:Entry){
  if(busy.value)return
  closeMenu()
  const source=op==='paste'?(folder?[folder]:[]):op==='copy'||op==='cut'?chosen.value:snapshot.value
  const ids=source.map(v=>v.id)
  if((op==='copy'||op==='cut')&&!ids.length)return toast('请先选择文件或文件夹')
  busy.value=true;operationError.value=''
  try{
    await invoke('desktop_edit',{op,ids,name:filename.value})
    form.value?.close()
    cut.value=op==='cut'?ids:[]
    if(op==='copy'||op==='cut'){copiedIds=ids;toast(`${op==='copy'?'已复制':'已剪切'} ${ids.length} 项`);return}
    await refresh(true)
    if(op==='rename'||op==='mkdir'){
      const next=files.value.find(item=>!item.public&&item.name===filename.value)
      if(next){transfer(ids[0]??'',next.id);if(op==='rename')emit('rename',fileKey(ids[0]),fileKey(next.id))}
    }else select('')
  }catch(e){if(form.value?.open)operationError.value=String(e);else emit('error',e);void refresh(true)}
  finally{busy.value=false}
}
const title=(item:Entry)=>item.name+(item.public?' · 公共桌面':'')
let timer=0

async function refresh(force=false){
  try{await refreshFiles(force);error.value=''}catch(e){error.value=String(e)}
}
async function open(id:string,reveal=false){
  closeMenu()
  try{await invoke('desktop_open',{id,reveal})}
  catch(e){emit('error',e);void refresh()}
}
function closeMenu(){menuPoint.value=undefined}
function outside(e:PointerEvent){
  const el=e.target as HTMLElement
  if(menu.value?.contains(el))return
  closeMenu()
}
function accessible(){return !document.querySelector('body.editing,dialog[open]')}
async function context(e:MouseEvent){
  const el=e.target as HTMLElement
  if(!accessible()||el.closest('footer,.fallback,section,.desktop-menu'))return
  e.preventDefault()
  const button=el.closest<HTMLElement>('.desktop-entry')
  target.value=sorted.value.find(item=>item.id===button?.dataset.file)
  if(!target.value||!selected.value.has(target.value.id))select(target.value?.id??'')
  menuPoint.value={left:e.clientX,top:e.clientY}
  await showMenu('')
}
async function showMenu(view:typeof submenu.value){
  submenu.value=view
  await nextTick()
  if(!menu.value||!menuPoint.value)return
  const box=menu.value.getBoundingClientRect()
  menuPoint.value={left:Math.max(6,Math.min(menuPoint.value.left,innerWidth-box.width-6)),top:Math.max(6,Math.min(menuPoint.value.top,innerHeight-box.height-6))}
  menu.value.querySelector('button')?.focus({preventScroll:true})
}
function sort(){
  reset()
  byDate.value=!byDate.value
  localStorage.setItem('xstar-sort',byDate.value?'date':'name')
}
function visibility(rows:Entry[],show:boolean){
  try{setFileVisibility(rows.map(f=>f.id),show);toast(show?'已恢复桌面图标':'已从 XStar 桌面隐藏，可右键空白处恢复')}catch(e){emit('error',e)}
}
function key(e:KeyboardEvent){
  if(!accessible())return
  const k=e.key.toLowerCase()
  if(e.ctrlKey&&e.shiftKey&&k==='n'){e.preventDefault();return void prompt('mkdir')}
  if(e.ctrlKey&&k==='a'){e.preventDefault();selected.value=new Set(visible.value.map(item=>item.id));return}
  if(e.ctrlKey&&['c','x','v'].includes(k)){
    e.preventDefault();const folder=chosen.value[0]
    const dest=chosen.value.length===1&&folder.folder&&!copiedIds.includes(folder.id)?folder:undefined
    return void edit(k==='c'?'copy':k==='x'?'cut':'paste',dest)
  }
  if(e.altKey&&e.key.startsWith('Arrow')&&selected.value.size){e.preventDefault();nudge(e.key);return}
  if(e.key==='F2'||e.key==='Delete'){e.preventDefault();if(!e.repeat)void prompt(e.key==='F2'?'rename':'recycle');return}
  if(e.key==='F5'){e.preventDefault();closeMenu();void refresh(true)}
  if(e.key==='Escape'){
    cancel();cut.value=[]
    closeMenu()
    document.querySelector<HTMLElement>('.desktop-entry.selected')?.focus()
  }
  if(menu.value&&['ArrowUp','ArrowDown'].includes(e.key)){
    e.preventDefault()
    const buttons=[...menu.value.querySelectorAll('button')]
    const i=buttons.indexOf(document.activeElement as HTMLButtonElement)
    buttons[(i+buttons.length+(e.key==='ArrowUp'?-1:1))%buttons.length].focus()
  }
}
function focus(){if(!document.hidden)void refresh()}
function refocus(){copiedIds=[];focus()}
onMounted(()=>{
  void refresh()
  timer=window.setInterval(focus,6000)
  window.addEventListener('contextmenu',context)
  window.addEventListener('pointerdown',outside,true)
  window.addEventListener('keydown',key)
  window.addEventListener('blur',closeMenu)
  window.addEventListener('focus',refocus)
  window.addEventListener('resize',closeMenu)
})
onUnmounted(()=>{
  clearInterval(timer)
  window.removeEventListener('contextmenu',context)
  window.removeEventListener('pointerdown',outside,true)
  window.removeEventListener('keydown',key)
  window.removeEventListener('blur',closeMenu)
  window.removeEventListener('focus',refocus)
  window.removeEventListener('resize',closeMenu)
})
</script>

<template>
  <div class="desktop-files" aria-label="桌面项目" role="group">
      <button v-if="error" class="desktop-retry" :title="error" @click="refresh(true)">读取失败，重试</button>
    <div v-if="props.showItems" class="desktop-grid">
      <div class="desktop-slot" v-for="item in sorted" :key="item.id">
      <button :data-file="item.id" class="desktop-entry" :style="style(item.id)" :class="{selected:selected.has(item.id),cut:cut.includes(item.id)}" :title="title(item)" :aria-pressed="selected.has(item.id)"
        @click="e=>{if(e.detail===0)open(item.id)}" @keydown.space.prevent="select(item.id,true)" @dblclick="canOpen()&&open(item.id)">
        <img v-if="icons.get(item.id)" :src="icons.get(item.id)" draggable="false" alt="">
        <component v-else :is="item.id==='computer'?Monitor:item.id==='recycle'?Trash2:item.folder?Folder:File"/>
        <span>{{label(item)}}</span>
      </button></div>
    </div>
  </div>
  <Teleport to="body">
    <div v-if="marquee" class="selection-rect" :style="{left:marquee.left+'px',top:marquee.top+'px',width:marquee.width+'px',height:marquee.height+'px'}"></div>
    <dialog ref="form" class="file-action" aria-labelledby="file-op-title" @cancel="busy&&$event.preventDefault()">
      <form v-if="operation" @submit.prevent="edit(operation)">
        <h2 id="file-op-title">{{prompts[operation]}}</h2>
        <template v-if="operation==='recycle'"><p>确认将这 {{snapshot.length}} 个项目移到回收站？</p><ul><li v-for="entry in snapshot" :key="entry.id">{{entry.name}}</li></ul></template>
        <input v-else ref="input" v-model="filename" required maxlength="255" :aria-label="prompts[operation]" />
        <p v-if="operationError" role="alert">{{operationError}}</p>
        <div class="choices"><button type="button" :disabled="busy" @click="form?.close()">取消</button><button class="primary" :disabled="busy">{{busy?'处理中…':operation==='recycle'?'移到回收站':'确定'}}</button></div>
      </form>
    </dialog>
    <div v-if="menuPoint" ref="menu" class="desktop-menu" role="group" aria-label="桌面操作" :style="{left:menuPoint.left+'px',top:menuPoint.top+'px'}" @click="closeMenu" @contextmenu.prevent @focusout="e=>{if(e.relatedTarget && !menu?.contains(e.relatedTarget as Node))closeMenu()}">
      <template v-if="submenu">
        <button @click.stop="showMenu('')"><ArrowLeft/>{{submenu==='groups'?'添加到分组':submenu==='cards'?'添加卡片':'已隐藏的项目'}}</button><hr>
        <template v-if="submenu==='groups'">
          <button v-for="c in cards" :key="c.id" :disabled="keys.every(k=>c.apps.includes(k))" @click="emit('add',c.id,keys)"><Layers/><span>{{c.name}}</span></button>
          <button @click="emit('organize')"><FolderPlus/>管理分组</button>
        </template>
        <template v-else-if="submenu==='cards'">
          <button v-for="t in props.cardTypes" :key="t.id" :disabled="t.disabled" :title="t.reason||t.label" @click="emit('addCard',t.id)">
            <component :is="t.icon"/><span>{{t.label}}</span><kbd v-if="t.added">✓</kbd>
          </button>
        </template>
        <template v-else>
          <button @click="visibility(hidden,true)"><Eye/>全部恢复</button>
          <button v-for="f in hidden" :key="f.id" :title="title(f)" @click="visibility([f],true)"><Eye/><span>{{label(f)}}</span></button>
        </template>
      </template>
      <template v-else-if="target">
        <button @click="open(target.id)"><ArrowUpRight/>打开</button>
        <button v-if="!builtins.some(b=>b.id===target?.id)" @click="open(target.id,true)"><FolderOpen/>在资源管理器中显示</button>
        <template v-if="chosen.length">
          <button v-if="cards.length" @click.stop="showMenu('groups')"><Layers/>添加到分组<kbd>›</kbd></button>
          <button v-else @click="emit('organize')"><Layers/>整理应用</button>
          <button @click="visibility(chosen,false)"><EyeOff/>从桌面隐藏 {{chosen.length}} 项</button>
          <hr><button @click="edit('copy')"><Copy/>复制 {{chosen.length}} 项<kbd>Ctrl+C</kbd></button>
          <button v-if="writable" @click="edit('cut')"><Scissors/>剪切<kbd>Ctrl+X</kbd></button>
          <button v-if="target.folder&&!target.public" @click="edit('paste',target)"><ClipboardPaste/>粘贴到此文件夹</button>
          <button v-if="writable&&chosen.length===1" @click="prompt('rename')"><Pencil/>重命名<kbd>F2</kbd></button>
          <button v-if="writable" @click="prompt('recycle')"><Trash2/>移到回收站<kbd>Del</kbd></button>
        </template>
      </template>
      <template v-else>
        <button @click.stop="showMenu('cards')"><Plus/>添加卡片<kbd>{{cardTypes.length}} ›</kbd></button>
        <hr>
        <button v-if="hidden.length" @click.stop="showMenu('hidden')"><Eye/>恢复隐藏项目<kbd>{{hidden.length}} ›</kbd></button>
        <button @click="refresh(true)"><RefreshCw/>刷新<kbd>F5</kbd></button>
        <button @click="prompt('mkdir')"><FolderPlus/>新建文件夹<kbd>Ctrl+Shift+N</kbd></button>
        <button @click="edit('paste')"><ClipboardPaste/>粘贴<kbd>Ctrl+V</kbd></button>
        <button :aria-pressed="snap" @click="toggleSnap"><Grid3X3/>网格吸附<kbd>{{snap?'开':'关'}}</kbd></button>
        <button @click="reset"><RotateCcw/>重置图标位置</button>
        <button @click="sort"><ArrowDownAZ/>按{{byDate?'名称':'修改时间'}}排序</button>
        <button @click="open('desktop')"><FolderOpen/>打开桌面文件夹</button>
        <hr>
        <button @click="emit('organize')"><Layers/>整理应用</button>
        <button @click="emit('toggleItems')"><component :is="props.showItems?EyeOff:Eye"/>{{props.showItems?'隐藏':'显示'}}桌面文件和快捷方式</button>
        <button @click="emit('toggleQuiet')"><component :is="quiet?Eye:EyeOff"/>{{quiet?'显示':'隐藏'}}桌面组件</button>
        <button @click="emit('studio')"><Palette/>主题工坊</button>
        <button @click="emit('settings')"><Settings/>桌面设置</button>
        <hr>
        <button @click="emit('hide')"><PanelsTopLeft/>返回 Windows 桌面</button>
      </template>
    </div>
  </Teleport>
</template>

<style>
.desktop-slot{height:88px;min-width:0}
.desktop-slot .desktop-entry{touch-action:none}
.desktop-entry[style*='fixed']{width:84px}
.desktop-entry.cut{opacity:.5}
body.desktop-mode:not(.editing) #desk { user-select:none }
.selection-rect{position:fixed;z-index:7;pointer-events:none;border:1px solid var(--accent);background:color-mix(in srgb,var(--accent) 18%,transparent)}
.file-action form{display:grid;grid-template-columns:minmax(0,1fr);gap:14px;margin:0}.file-action :is(h2,p,ul){margin:0}.file-action ul{max-height:30vh;overflow:auto;overflow-wrap:anywhere}
.file-action .choices .primary{background:var(--accent);color:#17172c}.file-action input{padding-inline:12px}
.desktop-menu kbd{font-size:11px}
body.desktop-mode { --file-cols:1; --file-width:calc(var(--file-cols) * 88px + 14px); --dock-offset:0px }
body.desktop-mode[data-dock='2'] { --dock-offset:96px }
@media(min-width:1240px){body.desktop-mode { --file-cols:2 }}
@media(min-width:1920px) and (max-height:1100px){body.desktop-mode { --file-cols:3 }}
body.desktop-mode:not(.editing) #desk main { margin-left:calc(var(--file-width) + var(--dock-offset)); padding-inline:2vw }
body.desktop-mode:not(.editing)[data-layout='4'] #desk main { margin-left:calc(var(--file-width) + var(--dock-offset) + 12px); padding-inline:0 }
.editing .desktop-files,.editing .desktop-menu { display:none }
.desktop-files { position:fixed; left:calc(8px + var(--dock-offset)); top:14px; bottom:102px; width:var(--file-width); display:flex; flex-direction:column; gap:10px; user-select:none; color:white; z-index:1 }
[data-dock='1'] .desktop-files { top:104px; bottom:16px }
[data-dock='2'] .desktop-files,[data-dock='3'] .desktop-files { bottom:16px }
.desktop-retry { background:#1013295e; border:1px solid #ffffff30; font-size:12px; margin:0 8px; border-radius:18px; backdrop-filter:blur(14px) }
.desktop-grid { display:grid; grid-template-columns:repeat(var(--file-cols),minmax(0,1fr)); gap:5px 2px; overflow-y:auto; scrollbar-width:thin; scrollbar-color:#ffffff50 transparent; padding:4px }
.desktop-entry { width:100%; min-width:0; height:88px; padding:6px 3px; flex-direction:column; justify-content:start; gap:5px; font:12px/16px 'Segoe UI','Microsoft Yahei',sans-serif; text-shadow:0 1px 4px #000,0 0 3px #000; border:1px solid transparent }
.desktop-entry.selected,.desktop-entry:hover { background:#ffffff24; border-color:#ffffff42 }
.desktop-entry :is(svg,img) { width:38px; height:38px; flex:none; filter:drop-shadow(0 2px 3px #0006) }
.desktop-entry span { max-width:100%; overflow:hidden; display:-webkit-box; -webkit-box-orient:vertical; -webkit-line-clamp:2; overflow-wrap:anywhere }
.desktop-menu { position:fixed; z-index:20; width:230px; max-height:calc(100vh - 12px); overflow:auto; background:#13172ced; color:white; padding:6px; border-radius:14px; border:1px solid #ffffff36; backdrop-filter:blur(26px); box-shadow:0 15px 44px #05071955 }
.desktop-menu button { width:100%; justify-content:start; font-size:13px; min-height:36px }
.desktop-menu button:hover { background:#ffffff1a }
.desktop-menu kbd { margin-left:auto; opacity:.75 }
.desktop-menu hr { border:0; border-top:1px solid #ffffff24; margin:5px }
.desktop-menu button span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.desktop-menu button:disabled{opacity:.5}
</style>
