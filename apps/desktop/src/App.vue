<script setup lang="ts">
import {computed, onMounted, onUnmounted, ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen, type UnlistenFn} from '@tauri-apps/api/event'
import {Activity, Blocks, ChevronRight, Code2, Folder, LayoutGrid, Monitor, Palette, Plus, Search, Settings, Sparkles, SquareTerminal, Terminal, X} from 'lucide-vue-next'
type Plugin={id:string;name:string;installed:boolean;enabled:boolean;blocked:boolean;requires:string[];description:string}
type Metric={cpu:number;memory_used:number;memory_total:number;stale:boolean}
const apps=[['VS Code','vscode'],['GitHub','github'],['Docker','docker'],['Postman','postman'],['Git','git'],['终端','terminal'],['Chrome','chrome'],['Figma','figma'],['Notion','notion'],['Slack','slack'],['Firefox','firefox'],['Blender','blender']]
const cfg=ref<any>({enabled:{},pins:[],groups:{},projects:[],tools:{},recent:[],theme:{}})
const plugins=ref<Plugin[]>([]), metric=ref<Metric>({cpu:0,memory_used:0,memory_total:0,stale:true}), dialog=ref<'launcher'|'plugins'|'settings'|'ai'|null>(null), query=ref(''),project=ref(''),tool=ref('opencode'),error=ref(''),quiet=ref(false)
let stop:UnlistenFn|undefined
const mb=(n:number)=>`${(n/1024/1024/1024).toFixed(1)} GB`
const cpu= computed(()=>Math.round(metric.value.cpu))
const memory= computed(()=>metric.value.memory_total?Math.round(metric.value.memory_used/metric.value.memory_total*100):0)
const projectName=(p:string)=>p.split(/[\\/]/).pop()||p
async function refresh(){try{const [p,c,m]=await Promise.all([invoke<Plugin[]>('get_plugins'),invoke<any>('get_config'),invoke<Metric>('system_metrics')]);plugins.value=p;cfg.value=c;metric.value=m;project.value=c.projects?.[0]||''}catch(e){error.value=String(e)}}
async function toggle(p:Plugin){try{error.value='';plugins.value=await invoke<Plugin[]>('set_plugin',{id:p.id,op:p.installed?(p.enabled?'disable':'enable'):'install'});await refresh()}catch(e){error.value=String(e)}}
async function remove(p:Plugin){try{plugins.value=await invoke<Plugin[]>('set_plugin',{id:p.id,op:'remove'});await refresh()}catch(e){error.value=String(e)}}
async function launch(path:string){try{await invoke('launch_app',{path});dialog.value=null}catch(e){error.value=String(e)}}
async function launchAi(){try{error.value='';await invoke('launch_ai',{request:{project:project.value,tool:tool.value}});dialog.value=null;await refresh()}catch(e){error.value=String(e)}}
async function editor(){try{await invoke('open_editor')}catch(e){error.value=String(e)}}
function iconAsset(key:string){return key==='terminal'?undefined:`/assets/${key}.svg`}
function longPress(){window.dispatchEvent(new CustomEvent('dock-edit'))}
onMounted(async()=>{await refresh();stop=await listen<Metric>('metrics',e=>metric.value=e.payload)})
onUnmounted(()=>stop?.())
</script>
<template>
 <main class="app-shell" :class="{quiet}">
  <div class="backdrop"></div>
  <section class="dashboard">
   <div class="clock"><time>{{new Date().toTimeString().slice(0,5)}}</time><small>{{new Date().toLocaleDateString('zh-CN',{month:'long',day:'numeric',weekday:'long'})}}</small></div>
   <div class="column left">
    <article class="panel"><h3><Code2/>开发工具 <button @click="dialog='launcher'"><ChevronRight/></button></h3><div class="app-grid"> <button v-for="(a,i) in apps.slice(0,6)" :key="a[0]" @click="launch(''+a[0])"><span class="app-icon"><img v-if="iconAsset(a[1])" :src="iconAsset(a[1])" :alt="a[0]"/><Terminal v-else/></span><small>{{a[0]}}</small></button></div></article>
    <article class="panel"><h3><LayoutGrid/>日常应用 <button @click="dialog='launcher'"><ChevronRight/></button></h3><div class="app-grid"><button v-for="a in apps.slice(6)" :key="a[0]" @click="launch(''+a[0])"><span class="app-icon"><img :src="iconAsset(a[1])" :alt="a[0]"/></span><small>{{a[0]}}</small></button></div></article>
   </div>
   <div class="column right">
    <article class="panel resources"><h3><Activity/>系统资源 <button @click="dialog='settings'"><ChevronRight/></button></h3><div class="stat"><span>CPU</span><b>{{cpu}}%</b><i :style="{width:cpu+'%'}"></i></div><div class="stat cyan"><span>内存</span><b>{{memory}}%</b><i :style="{width:memory+'%'}"></i></div><div class="stat pink"><span>GPU</span><b>—</b><i style="width:16%"></i></div><small v-if="metric.stale" class="muted">正在采集系统数据…</small></article>
    <article class="panel ai"><h3><Sparkles/>AI 工作空间 <button @click="dialog='ai'"><Plus/></button></h3><button v-for="r in cfg.recent?.slice(0,2)" :key="r[0]+r[1]" class="session" @click="project=r[0];tool=r[1];dialog='ai'"><span class="tool-icon"><SquareTerminal/></span><span><b>{{r[1]}}</b><small>{{projectName(r[0])}}</small></span><ChevronRight/></button><p v-if="!cfg.recent?.length" class="muted">还没有最近会话</p><button class="new-session" @click="dialog='ai'"><Plus/>新建会话</button></article>
   </div>
  </section>
  <footer class="dock" @contextmenu.prevent @dblclick="longPress" title="双击编辑 Dock；桌面版将支持长按编辑"><button class="brand" @click="dialog='launcher'" title="应用启动台"><svg viewBox="0 0 40 40"><path fill="currentColor" d="M2 3Q20 16 35 1Q23 20 39 36Q20 24 3 39Q16 20 2 3"/><path fill="#171635" d="M0 30L40 8 23 22Z"/></svg></button><em></em><button v-for="i in cfg.pins?.slice(0,7)" :key="i" @click="launch(i)" class="dock-app">{{apps.find(a=>a[0]===i)?.[0]||i}}</button></footer>
  <div v-if="error" class="toast" @click="error=''">{{error}} <X/></div>
 </main>
 <dialog :open="dialog!==null" @click.self="dialog=null">
  <template v-if="dialog==='launcher'"><header><h2>应用启动台</h2><button @click="dialog=null"><X/></button></header><label class="search"><Search/><input v-model="query" autofocus placeholder="搜索应用"/></label><div class="launcher-grid"><button v-for="a in apps.filter(a=>a[0].toLowerCase().includes(query.toLowerCase()))" :key="a[0]" @click="launch(a[0])"><span class="app-icon"><img v-if="iconAsset(a[1])" :src="iconAsset(a[1])"/><Terminal v-else/></span>{{a[0]}}</button></div><p v-if="!apps.some(a=>a[0].toLowerCase().includes(query.toLowerCase()))" class="muted">未找到匹配的应用</p><div class="dialog-tools"><button @click="editor"><Palette/>外观</button><button @click="dialog='plugins'"><Blocks/>插件中心</button><button @click="dialog='settings'"><Settings/>设置</button></div></template>
  <template v-else-if="dialog==='plugins'"><header><h2>插件中心</h2><button @click="dialog=null"><X/></button></header><p class="muted">官方插件 · Windows MVP</p><div v-for="p in plugins" :key="p.id" class="plugin-row"><span><b>{{p.name}}</b><small>{{p.description}}</small></span><button @click="toggle(p)" :class="{active:p.enabled}">{{p.blocked?'修复':p.enabled?'已启用':p.installed?'启用':'安装'}}</button><button v-if="p.installed" @click="remove(p)">卸载</button></div></template>
  <template v-else-if="dialog==='settings'"><header><h2>设置</h2><button @click="dialog=null"><X/></button></header><button class="setting" @click="editor"><Palette/>外观与主题工坊<ChevronRight/></button><button class="setting" @click="dialog='plugins'"><Blocks/>插件中心<ChevronRight/></button><button class="setting" @click="dialog='launcher'"><LayoutGrid/>应用启动台<ChevronRight/></button><p class="muted">配置和插件数据保存在当前 Windows 用户的本地应用目录。</p></template>
  <template v-else-if="dialog==='ai'"><header><h2>新建 AI 会话</h2><button @click="dialog=null"><X/></button></header><label>项目目录<select v-model="project"><option v-for="p in cfg.projects" :value="p">{{p}}</option></select></label><label>编程工具<select v-model="tool"><option v-for="p in plugins.filter(p=>['opencode','codex'].includes(p.id)&&p.enabled)" :value="p.id">{{p.name}}</option></select></label><button class="primary" @click="launchAi"><SquareTerminal/>启动交互会话</button><p class="muted">会以所选目录作为工作目录打开外部 CLI。</p></template>
 </dialog>
</template>
