<script setup lang="ts">
import {computed,onMounted,onUnmounted,ref,watch} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen,type UnlistenFn} from '@tauri-apps/api/event'
import {Activity,Bell,Blocks,Check,ChevronRight,Clock3,Eye,EyeOff,FolderOpen,FolderPlus,Hexagon,Image as ImageIcon,ImagePlus,Images,Keyboard,Layers,LayoutDashboard,ListTodo,Monitor,Music2,Palette,PanelBottom,PanelsTopLeft,Power,RefreshCw,Search,Settings,SlidersHorizontal,Sparkles,SquareTerminal,Store,Timer,Trash2} from 'lucide-vue-next'
import type {DesktopMode} from './resident'
import {MONITOR_CARD_DATA_ITEMS,MONITOR_CARD_TEMP_ITEMS,type MonitorCardConfig,type MonitorCardItemKey} from './monitor'
import TrayPanel from './TrayPanel.vue'
import WorkshopPanel from './WorkshopPanel.vue'

type Plugin={id:string;name:string;installed:boolean;enabled:boolean;blocked:boolean;description:string}
type WallpaperItem={id:string;name:string;src:string;path:string;missing:boolean}
type WallpaperFolder={id:string;name:string;path:string;missing:boolean;items:WallpaperItem[]}
type WallpaperLibrary={singles:WallpaperItem[];folders:WallpaperFolder[]}
type WeWallpaper={id:string;title:string;kind:string;src:string;preview:string|null;path:string}
type WeLibrary={available:boolean;install_dir:string|null;wallpapers:WeWallpaper[];error:string|null}
const props=defineProps<{
  page:'plugins'|'settings';plugins:Plugin[];safe:boolean;mode:DesktopMode;bar:boolean;dock:boolean;quiet:boolean;interval:number;monitorCard:MonitorCardConfig;dockTop:boolean;winDAppDesktop:boolean;hideNativeTaskbar:boolean
  keys:boolean;shortcuts:string[];auto:boolean|null;busy:boolean;initialTab?:string
}>()
const emit=defineEmits<{
  plugin:[plugin:Plugin,remove?:boolean];mode:[mode:DesktopMode];bar:[];keys:[];auto:[];quiet:[];hide:[];dockTop:[];winDAppDesktop:[];hideNativeTaskbar:[]
   system:[action:string];studio:[tab:number];page:[page:'settings'|'plugins'|'group'|'metrics',index?:string];interval:[seconds:number];monitorCardItem:[key:MonitorCardItemKey,enabled:boolean];exitSafe:[]
}>()
const categories={desktop:['桌面与外观',Monitor],wallpapers:['壁纸管理',ImageIcon],dock:['Dock 与任务栏',PanelBottom],display:['多屏显示',Monitor],monitor:['资源监控',Activity],keys:['快捷键',Keyboard],system:['启动与托盘',Power]} as const
type DisplayConfig={desktop:'primary'|'all';dock:'primary'|'per_monitor';notifications:'primary'|'source';cards:'shared'|'per_monitor'}
type DisplayMonitor={key:string;name:string;primary:boolean;width:number;height:number;scale:number}
const displayConfig=ref<DisplayConfig>({desktop:'primary',dock:'primary',notifications:'primary',cards:'shared'})
const displayMonitors=ref<DisplayMonitor[]>([])
const displayBusy=ref(false),displayError=ref('')
async function refreshDisplays(){
  try{
    const payload=await invoke<{monitors:DisplayMonitor[];config:DisplayConfig}>('display_list')
    displayMonitors.value=payload.monitors
    displayConfig.value=payload.config
    displayError.value=''
  }catch(e){displayError.value=String(e)}
}
async function applyDisplay(next:DisplayConfig){
  if(displayBusy.value)return
  displayBusy.value=true;displayError.value=''
  try{displayConfig.value=await invoke<DisplayConfig>('set_display_config',{config:next})}
  catch(e){displayError.value=String(e);await refreshDisplays()}
  finally{displayBusy.value=false}
}
let stopDisplayConfig:UnlistenFn|undefined
const initialTab=props.safe?'system':(props.initialTab&&props.initialTab in categories?props.initialTab as keyof typeof categories:'desktop')
const tab=ref<keyof typeof categories>(initialTab)
const modes={desktop:['完整桌面','显示壁纸、组件和 Windows 桌面文件。'],wallpaper:['壁纸和组件','只显示壁纸和组件，保留分组中的文件。'],widgets:['透明组件','使用 Windows 桌面，空白区域可点击穿透。']}
const keyHelp={'Ctrl+Alt+Space':'全局搜索','Ctrl+Alt+X':'开始','Ctrl+Alt+S':'设置','Ctrl+Alt+R':'恢复系统任务栏'}
const art:Record<string,[typeof Monitor,string]>={dock:[PanelBottom,'#87bcff'],apps:[Layers,'#b49aff'],clock:[Clock3,'#ffba82'],monitor:[Activity,'#5cd9bb'],ai:[Sparkles,'#ef9be6'],todo:[ListTodo,'#7dd3fc'],pomodoro:[Timer,'#ff9b86'],fnmusic:[Music2,'#78dce6'],opencode:[SquareTerminal,'#9bb6ff'],codex:[Hexagon,'#81d9ee']}
const filter=ref('全部'),query=ref('')
const filters=['全部','已启用','未启用']
const enabled=computed(()=>props.plugins.filter(p=>p.enabled).length)
const results=computed(()=>props.plugins.filter(p=>(filter.value==='全部'||p.enabled===(filter.value==='已启用'))&&
  `${p.name} ${p.description}`.toLowerCase().includes(query.value.trim().toLowerCase())))
const PREF_DEFAULT=204,PREF_MIN=152,PREF_MAX=320
const clampPrefWidth=(value:number)=>Math.max(PREF_MIN,Math.min(PREF_MAX,Math.round(value)))
const prefWidth=ref(clampPrefWidth(Number(localStorage.getItem('xstar-settings-sidebar-width'))||PREF_DEFAULT))
const prefResizing=ref(false)
function savePrefWidth(){localStorage.setItem('xstar-settings-sidebar-width',String(prefWidth.value))}
function startPrefResize(e:PointerEvent){
  if(e.button!==0||!e.isPrimary)return
  e.preventDefault()
  const handle=e.currentTarget as HTMLElement
  const startX=e.clientX,startWidth=prefWidth.value,pointerId=e.pointerId
  prefResizing.value=true
  document.body.classList.add('resizing-sidebar')
  handle.setPointerCapture(pointerId)
  const move=(event:PointerEvent)=>{
    if(event.pointerId!==pointerId)return
    prefWidth.value=clampPrefWidth(startWidth+event.clientX-startX)
  }
  const end=(event:PointerEvent)=>{
    if(event.pointerId!==pointerId)return
    handle.removeEventListener('pointermove',move)
    handle.removeEventListener('pointerup',end)
    handle.removeEventListener('pointercancel',end)
    if(handle.hasPointerCapture(pointerId))handle.releasePointerCapture(pointerId)
    prefResizing.value=false
    document.body.classList.remove('resizing-sidebar')
    savePrefWidth()
  }
  handle.addEventListener('pointermove',move)
  handle.addEventListener('pointerup',end)
  handle.addEventListener('pointercancel',end)
}
function resetPrefWidth(){prefWidth.value=PREF_DEFAULT;savePrefWidth()}
function resizePrefBy(delta:number){prefWidth.value=clampPrefWidth(prefWidth.value+delta);savePrefWidth()}
function prefResizeKey(e:KeyboardEvent){
  if(e.key==='ArrowLeft'){resizePrefBy(-16);e.preventDefault()}
  else if(e.key==='ArrowRight'){resizePrefBy(16);e.preventDefault()}
  else if(e.key==='Home'){prefWidth.value=PREF_MIN;savePrefWidth();e.preventDefault()}
  else if(e.key==='End'){prefWidth.value=PREF_MAX;savePrefWidth();e.preventDefault()}
}
const wallpapers=ref<WallpaperLibrary>({singles:[],folders:[]})
const engineWallpapers=ref<WeWallpaper[]>([]),engineAvailable=ref(false),engineLoading=ref(false)
const engineKindLabels:Record<string,string>={scene:'场景',video:'视频',web:'网页',image:'图片'}
function thumbSrc(src:string,width=320){return /^https?:/i.test(src)?`${src}${src.includes('?')?'&':'?'}thumb=1&w=${width}`:src}
const wallpaperLoading=ref(false),wallpaperBusy=ref(''),wallpaperError=ref(''),wallpaperNotice=ref('')
let wallpaperNoticeTimer=0
const wallTab=ref<'library'|'workshop'>('library')
const wallFilter=ref<'all'|'engine'|'folders'|'singles'>('all')
const wallpaperEmpty=computed(()=>!wallpapers.value.singles.length&&!wallpapers.value.folders.length&&!engineWallpapers.value.length)
const wallLibraryTotal=computed(()=>engineWallpapers.value.length+wallpapers.value.folders.length+wallpapers.value.singles.length)
async function loadEngineWallpapers(){
  if(engineLoading.value)return
  engineLoading.value=true
  try{const view=await invoke<WeLibrary>('wallpaper_engine_scan');engineWallpapers.value=view.wallpapers;engineAvailable.value=view.available}
  catch(e){/* keep local library usable even if Steam/WE discovery fails */}
  finally{engineLoading.value=false}
}
async function onWorkshopDownloaded(){
  await loadEngineWallpapers()
  notifyWallpaper('创意工坊壁纸已下载并加入壁纸库，可在「壁纸库 → Wallpaper Engine」中查看')
}
const wallpaperImageCount=computed(()=>wallpapers.value.singles.length+wallpapers.value.folders.reduce((total,folder)=>total+folder.items.length,0))
function notifyWallpaper(text:string){
  wallpaperNotice.value=text
  window.clearTimeout(wallpaperNoticeTimer)
  wallpaperNoticeTimer=window.setTimeout(()=>{if(wallpaperNotice.value===text)wallpaperNotice.value=''},2600)
}
async function loadWallpapers(){
  if(wallpaperLoading.value)return
  wallpaperLoading.value=true;wallpaperError.value=''
  try{
    const [library]=await Promise.all([invoke<WallpaperLibrary>('wallpaper_library'),loadEngineWallpapers()])
    wallpapers.value=library
  }
  catch(e){wallpaperError.value=String(e)}
  finally{wallpaperLoading.value=false}
}
async function wallpaperAction(kind:'files'|'folder'|'refresh'){
  if(wallpaperBusy.value)return
  wallpaperBusy.value=kind;wallpaperError.value=''
  try{
    const before=wallpapers.value.singles.length+wallpapers.value.folders.length
    const view=kind==='files'?await invoke<WallpaperLibrary>('wallpaper_add_files')
      :kind==='folder'?await invoke<WallpaperLibrary>('wallpaper_add_folder')
      :await invoke<WallpaperLibrary>('wallpaper_library')
    wallpapers.value=view
    if(kind==='refresh')void loadEngineWallpapers()
    const after=view.singles.length+view.folders.length
    if(kind==='refresh')notifyWallpaper('壁纸库已刷新')
    else if(after===before)notifyWallpaper(kind==='files'?'没有新的壁纸可添加（可能已存在或已取消）':'没有新的文件夹可添加（可能已存在或已取消）')
    else notifyWallpaper(kind==='files'?'已添加壁纸':'已添加文件夹，并读取其中的壁纸')
  }catch(e){wallpaperError.value=String(e)}
  finally{wallpaperBusy.value=''}
}
async function removeWallpaperItem(item:WallpaperItem){
  if(wallpaperBusy.value)return
  wallpaperBusy.value='remove';wallpaperError.value=''
  try{
    wallpapers.value=await invoke<WallpaperLibrary>('wallpaper_remove_single',{id:item.id})
    notifyWallpaper('已从壁纸库移除壁纸')
  }catch(e){wallpaperError.value=String(e)}
  finally{wallpaperBusy.value=''}
}
async function removeWallpaperFolder(folder:WallpaperFolder){
  if(wallpaperBusy.value)return
  wallpaperBusy.value='remove';wallpaperError.value=''
  try{
    wallpapers.value=await invoke<WallpaperLibrary>('wallpaper_remove_folder',{id:folder.id})
    notifyWallpaper('已从壁纸库移除文件夹')
  }catch(e){wallpaperError.value=String(e)}
  finally{wallpaperBusy.value=''}
}
watch(tab,value=>{if(value==='wallpapers')void loadWallpapers();if(value==='display')void refreshDisplays()})
onMounted(()=>{
  if(tab.value==='wallpapers')void loadWallpapers()
  void listen('display-config',()=>void refreshDisplays()).then(stop=>stopDisplayConfig=stop)
})
onUnmounted(()=>stopDisplayConfig?.())
</script>

<template>
  <div v-if="page==='plugins'" class="center plugins">
    <div class="catalog-tools">
      <button v-for="f in filters" :key="f" :aria-pressed="filter===f" @click="filter=f">{{f}}</button>
      <label><Search/><input type="search" v-model="query" aria-label="搜索插件" placeholder="搜索插件"></label>
    </div>
    <div class="catalog-scroll">
      <div class="catalog">
        <article v-for="p in results" :key="p.id" :style="{'--art':art[p.id][1]}">
          <div class="plug-top"><span class="plug-icon"><component :is="art[p.id][0]"/></span><b>{{p.name}}</b>
            <button v-if="p.installed" class="uninstall" :disabled="busy" :aria-label="'卸载'+p.name" title="卸载" @click="emit('plugin',p,true)"><Trash2/></button>
          </div>
          <p>{{p.id==='apps'?'在桌面分组中打开应用和文件':p.description}}</p>
          <button v-if="p.blocked||!p.installed" class="install" :disabled="busy" @click="emit('plugin',p)">{{p.blocked?'修复插件':'安装插件'}}</button>
          <button v-else class="plug-switch" role="switch" :aria-label="p.name" :aria-checked="p.enabled" :disabled="busy" @click="emit('plugin',p)">{{p.enabled?'已启用':'已停用'}}<i class="switch-track"/></button>
        </article>
      </div>
      <div v-if="!results.length" class="no-results"><Blocks/>没有匹配的插件<button @click="query='';filter='全部'">查看全部</button></div>
    </div>
    <div class="catalog-bottom">官方插件 · 已启用 {{enabled}} / {{plugins.length}}<button @click="emit('page','settings')"><Settings/>设置</button></div>
  </div>
  <div v-else class="center preferences" :style="{'--pref-sidebar-width':prefWidth+'px'}">
    <div class="pref-sidebar">
      <template v-for="([label,icon],id) in categories" :key="id">
        <button v-if="!safe||id==='system'" :aria-pressed="tab===id" @click="tab=id"><component :is="icon"/>{{label}}</button>
      </template>
      <button @click="emit('page','plugins')"><Blocks/>插件中心<ChevronRight/></button>
    </div>
    <div class="pref-resizer" :class="{dragging:prefResizing}" role="separator" aria-orientation="vertical" aria-label="调整设置侧边栏宽度" :aria-valuenow="prefWidth" :aria-valuemin="PREF_MIN" :aria-valuemax="PREF_MAX" tabindex="0" title="拖动调整侧边栏宽度，双击恢复默认" @pointerdown="startPrefResize" @dblclick="resetPrefWidth" @keydown="prefResizeKey"></div>
    <div class="pref-scroll" :class="{'wall-scroll':tab==='wallpapers'}" :key="tab">
      <div class="pref-title">{{categories[tab][0]}}</div>
      <template v-if="tab==='desktop'">
        <div class="mode-picker" role="group" aria-label="桌面模式">
          <button v-for="([label],id) in modes" :key="id" :aria-pressed="mode===id" @click="emit('mode',id)">
            <span class="mode-preview" :class="id" aria-hidden="true"><i/><i/><i/><Check v-if="id===mode"/></span>{{label}}
          </button>
        </div>
        <p>{{modes[mode][1]}}</p>
        <div class="pref-label">Win+D 行为</div>
        <div class="pref-box">
          <button role="switch" :aria-checked="winDAppDesktop" :disabled="busy" @click="emit('winDAppDesktop')">按 Win+D 返回 XStar 桌面<i class="switch-track"/></button>
        </div>
        <p>{{winDAppDesktop?'Win+D 会停留在 XStar 桌面，Dock 始终保留；再次按下恢复其他窗口。':'Win+D 会显示 Windows 原生桌面，Dock 仍保持在桌面层；再次按下恢复 XStar 桌面和窗口。'}}</p>
        <div class="pref-label">个性化</div>
        <div class="pref-box">
          <button @click="emit('studio',0)"><Palette/>主题工坊<ChevronRight/></button>
          <button @click="tab='wallpapers'"><ImageIcon/>壁纸管理<ChevronRight/></button>
          <button @click="emit('quiet')"><component :is="quiet?Eye:EyeOff"/>{{quiet?'显示':'隐藏'}}桌面组件<ChevronRight/></button>
        </div>
      </template>
      <template v-else-if="tab==='wallpapers'">
        <div class="wall-page">
          <header class="wall-header">
            <div class="wall-header-copy">
              <b>壁纸库</b>
              <span>统一管理本地图片、文件夹与 Wallpaper Engine 壁纸。Wallpaper Engine 会自动扫描本机已安装和已订阅的壁纸，应用请前往「外观 → 壁纸」，并可按屏幕分别设置独立壁纸。</span>
            </div>
            <div v-if="wallTab==='library'" class="wall-manager-actions">
              <button class="wall-add primary" :disabled="!!wallpaperBusy" @click="wallpaperAction('files')"><ImagePlus/>{{wallpaperBusy==='files'?'选择中…':'添加壁纸'}}</button>
              <button class="wall-add" :disabled="!!wallpaperBusy" @click="wallpaperAction('folder')"><FolderPlus/>{{wallpaperBusy==='folder'?'选择中…':'添加文件夹'}}</button>
              <button class="wall-icon-btn" :disabled="!!wallpaperBusy" aria-label="刷新壁纸库" title="刷新壁纸库" @click="wallpaperAction('refresh')"><RefreshCw :class="{spinning:wallpaperBusy==='refresh'}"/></button>
            </div>
          </header>

          <div class="wall-tabs" role="tablist" aria-label="壁纸管理">
            <button type="button" role="tab" :aria-selected="wallTab==='library'" :class="{active:wallTab==='library'}" @click="wallTab='library'">
              <span class="wall-tab-icon"><Images/></span>
              <span class="wall-tab-text"><b>壁纸库</b><small>Wallpaper Engine · 文件夹 · 本地图片</small></span>
              <span class="tab-count">{{wallLibraryTotal}}</span>
            </button>
            <button type="button" role="tab" :aria-selected="wallTab==='workshop'" :class="{active:wallTab==='workshop'}" @click="wallTab='workshop'">
              <span class="wall-tab-icon"><Store/></span>
              <span class="wall-tab-text"><b>创意工坊</b><small>搜索并下载 Steam 创意工坊壁纸</small></span>
            </button>
          </div>

          <p v-if="wallpaperError" class="wall-error" role="alert">{{wallpaperError}}</p>
          <p v-if="wallpaperNotice" class="wall-notice" role="status">{{wallpaperNotice}}</p>

          <template v-if="wallTab==='workshop'">
            <WorkshopPanel @downloaded="onWorkshopDownloaded"/>
          </template>
          <template v-else>
            <div v-if="wallpaperEmpty&&(wallpaperLoading||engineLoading)" class="wall-empty">
              <span class="wall-empty-icon"><RefreshCw class="spinning"/></span>
              <b>正在读取壁纸库…</b>
            </div>
            <div v-else-if="wallpaperEmpty" class="wall-empty">
              <span class="wall-empty-icon"><ImageIcon/></span>
              <b>还没有壁纸</b>
              <span>添加几张壁纸或一个文件夹。文件夹会按组展示其中的所有图片，并可在外观设置中作为自动轮播来源。</span>
              <div>
                <button class="wall-add primary" :disabled="!!wallpaperBusy" @click="wallpaperAction('files')"><ImagePlus/>添加壁纸</button>
                <button class="wall-add" :disabled="!!wallpaperBusy" @click="wallpaperAction('folder')"><FolderPlus/>添加文件夹</button>
                <button class="wall-add" @click="wallTab='workshop'"><Store/>去创意工坊</button>
              </div>
            </div>
            <template v-else>
              <div class="wall-library-bar">
                <div class="wall-filter" role="group" aria-label="筛选壁纸来源">
                  <button type="button" :aria-pressed="wallFilter==='all'" @click="wallFilter='all'">全部 <b>{{wallLibraryTotal}}</b></button>
                  <button type="button" :aria-pressed="wallFilter==='engine'" @click="wallFilter='engine'"><Layers/>Wallpaper Engine <b>{{engineWallpapers.length}}</b></button>
                  <button type="button" :aria-pressed="wallFilter==='folders'" @click="wallFilter='folders'"><FolderOpen/>文件夹 <b>{{wallpapers.folders.length}}</b></button>
                  <button type="button" :aria-pressed="wallFilter==='singles'" @click="wallFilter='singles'"><ImagePlus/>单张壁纸 <b>{{wallpapers.singles.length}}</b></button>
                </div>
                <span class="wall-total-note"><ImageIcon/>本地图片 {{wallpaperImageCount}} 张</span>
              </div>

              <div class="wall-sections">
                <section v-if="wallFilter==='engine'||(wallFilter==='all'&&engineWallpapers.length)" class="wall-section">
                  <header class="wall-section-head">
                    <span class="wall-section-icon"><Layers/></span>
                    <div>
                      <h3>Wallpaper Engine <small>{{engineWallpapers.length}}</small></h3>
                      <p>自动扫描本机已安装和已订阅的壁纸，应用请前往「外观 → 壁纸 → WE」。</p>
                    </div>
                  </header>
                  <p v-if="!engineWallpapers.length" class="wall-empty wall-empty-inline">{{engineLoading?'正在扫描 Wallpaper Engine 壁纸…':engineAvailable?'未发现已订阅或本地壁纸':'未检测到 Wallpaper Engine 安装或创意工坊内容'}}</p>
                  <div v-else class="wall-singles">
                    <figure v-for="item in engineWallpapers" :key="item.id" class="wall-card" :title="item.path">
                      <div class="wall-card-img">
                        <img v-if="item.preview||item.kind==='image'" :src="thumbSrc(item.preview||item.src)" :alt="item.title" loading="lazy" decoding="async" fetchpriority="low" draggable="false">
                        <ImageIcon v-else/>
                        <span class="wall-kind-badge">{{engineKindLabels[item.kind]||item.kind}}</span>
                      </div>
                      <figcaption><span>{{item.title}}</span></figcaption>
                    </figure>
                  </div>
                </section>

                <section v-if="wallFilter==='folders'||(wallFilter==='all'&&wallpapers.folders.length)" class="wall-section">
                  <header class="wall-section-head">
                    <span class="wall-section-icon"><FolderOpen/></span>
                    <div>
                      <h3>文件夹 <small>{{wallpapers.folders.length}}</small></h3>
                      <p>按文件夹分组展示本地图片，可作为外观设置中的自动轮播来源。</p>
                    </div>
                  </header>
                  <p v-if="!wallpapers.folders.length" class="wall-empty wall-empty-inline">还没有添加文件夹，点击上方「添加文件夹」选择本地壁纸目录。</p>
                  <div v-else class="wall-folders">
                    <section v-for="folder in wallpapers.folders" :key="folder.id" class="wall-folder">
                      <header>
                        <span class="wall-folder-icon"><FolderOpen/></span>
                        <div><b>{{folder.name}}</b><small :title="folder.path">{{folder.path}} · {{folder.items.length}} 张</small></div>
                        <button class="wall-remove" :disabled="!!wallpaperBusy" :aria-label="'移除文件夹 '+folder.name" title="移除文件夹" @click="removeWallpaperFolder(folder)"><Trash2/></button>
                      </header>
                      <p v-if="folder.missing" class="wall-folder-note">文件夹不存在或无法读取</p>
                      <p v-else-if="!folder.items.length" class="wall-folder-note">文件夹内没有支持的图片格式（JPG / PNG / WebP / GIF / BMP）</p>
                      <div v-else class="wall-thumbs">
                        <figure v-for="item in folder.items" :key="item.id" :title="item.name">
                          <img :src="thumbSrc(item.src)" :alt="item.name" loading="lazy" decoding="async" fetchpriority="low" draggable="false">
                          <figcaption>{{item.name}}</figcaption>
                        </figure>
                      </div>
                    </section>
                  </div>
                </section>

                <section v-if="wallFilter==='singles'||(wallFilter==='all'&&wallpapers.singles.length)" class="wall-section">
                  <header class="wall-section-head">
                    <span class="wall-section-icon"><ImagePlus/></span>
                    <div>
                      <h3>单张壁纸 <small>{{wallpapers.singles.length}}</small></h3>
                      <p>单独添加的本地图片文件，可在外观设置中直接选用。</p>
                    </div>
                  </header>
                  <p v-if="!wallpapers.singles.length" class="wall-empty wall-empty-inline">还没有添加单张壁纸，点击上方「添加壁纸」选择图片文件。</p>
                  <div v-else class="wall-singles">
                    <figure v-for="item in wallpapers.singles" :key="item.id" class="wall-card" :title="item.path">
                      <div class="wall-card-img">
                        <img v-if="!item.missing" :src="thumbSrc(item.src)" :alt="item.name" loading="lazy" decoding="async" fetchpriority="low" draggable="false">
                        <ImageIcon v-else/>
                        <span v-if="item.missing" class="wall-missing">文件已丢失</span>
                      </div>
                      <figcaption><span>{{item.name}}</span><button class="wall-remove" :disabled="!!wallpaperBusy" aria-label="移除壁纸" title="移除壁纸" @click="removeWallpaperItem(item)"><Trash2/></button></figcaption>
                    </figure>
                  </div>
                </section>
              </div>
            </template>
          </template>
        </div>
      </template>
      <template v-else-if="tab==='dock'">
        <div class="pref-box">
          <button :disabled="!dock" @click="emit('page','group','dock')"><Layers/>管理 Dock 固定应用<ChevronRight/></button>
          <button :disabled="!dock" @click="emit('page','group','dock-add')"><LayoutDashboard/>从应用列表添加<ChevronRight/></button>
          <button @click="emit('studio',3)"><PanelBottom/>桌面 Dock 外观<ChevronRight/></button>
          <button @click="emit('studio',4)"><Layers/>托盘 Dock 外观<ChevronRight/></button>
           <button role="switch" :aria-checked="bar" :disabled="busy||!dock" @click="emit('bar')">XStar 任务栏<i class="switch-track"/></button>
           <button role="switch" :aria-checked="dockTop" :disabled="busy||!dock" @click="emit('dockTop')">Dock 置顶显示<i class="switch-track"/></button>
           <button role="switch" :aria-checked="hideNativeTaskbar" :disabled="busy||safe" @click="emit('hideNativeTaskbar')">隐藏 Windows 原生任务栏<i class="switch-track"/></button>
        </div>
        <p>{{dock?'仅本次运行生效，覆盖主屏底部任务区，保留系统托盘。':'请先在插件中心启用 Dock 任务栏。'}}{{hideNativeTaskbar?' 原生任务栏（含系统托盘）已隐藏，系统区可从 XStar 任务栏或 Dock 打开；退出或隐藏到托盘时自动恢复。':''}}</p>
         <div class="pref-label">Windows</div>
         <TrayPanel/>
         <div class="pref-box">
           <button @click="emit('system','tray-settings')"><Settings/>系统图标与任务栏设置<ChevronRight/></button>
          <button @click="emit('system','quick')"><SlidersHorizontal/>快速设置<ChevronRight/></button>
          <button @click="emit('system','notifications')"><Bell/>通知中心<ChevronRight/></button>
        </div>
      </template>
      <template v-else-if="tab==='display'">
        <div v-if="displayMonitors.length" class="pref-box display-monitors">
          <div v-for="monitor in displayMonitors" :key="monitor.key">
            <Monitor/><span>{{monitor.name||monitor.key}}<small v-if="monitor.primary">主屏</small></span>
            <small>{{monitor.width}} × {{monitor.height}} · {{Math.round(monitor.scale*100)}}%</small>
          </div>
        </div>
        <div class="pref-label">桌面层</div>
        <div class="display-options" role="group" aria-label="桌面显示范围">
          <button :aria-pressed="displayConfig.desktop==='primary'" :disabled="displayBusy" @click="applyDisplay({...displayConfig,desktop:'primary'})">仅主屏</button>
          <button :aria-pressed="displayConfig.desktop==='all'" :disabled="displayBusy" @click="applyDisplay({...displayConfig,desktop:'all'})">每块屏独立桌面</button>
        </div>
        <p>{{displayConfig.desktop==='all'?'每个桌面拆分为「仅桌面（背景）」和「卡片」两个独立窗口层；每块屏都有独立的桌面图标位置与显示状态，可在「外观 → 壁纸」中为每块屏单独设置壁纸。':'副屏保持 Windows 原生桌面，仅主屏显示 XStar 桌面；主屏同样拆分为背景层和卡片层。'}}</p>
        <div class="pref-label">桌面卡片</div>
        <div class="display-options" role="group" aria-label="桌面卡片共享范围">
          <button :aria-pressed="displayConfig.cards!=='per_monitor'" :disabled="displayBusy" @click="applyDisplay({...displayConfig,cards:'shared'})">所有桌面共享</button>
          <button :aria-pressed="displayConfig.cards==='per_monitor'" :disabled="displayBusy" @click="applyDisplay({...displayConfig,cards:'per_monitor'})">每块屏独立卡片</button>
        </div>
        <p>{{displayConfig.cards==='per_monitor'?'每块屏拥有自己的卡片：卡片只显示在所属桌面，拖动到另一块屏或用卡片右键菜单可移动卡片，默认归属主屏。':'所有桌面显示同一组卡片内容，各屏的卡片位置分别保存。'}}</p>
        <div class="pref-label">Dock 与任务栏</div>
        <div class="display-options" role="group" aria-label="Dock 显示范围">
          <button :aria-pressed="displayConfig.dock==='primary'" :disabled="displayBusy" @click="applyDisplay({...displayConfig,dock:'primary'})">仅主屏</button>
          <button :aria-pressed="displayConfig.dock==='per_monitor'" :disabled="displayBusy" @click="applyDisplay({...displayConfig,dock:'per_monitor'})">每块屏一个</button>
        </div>
        <p>{{displayConfig.dock==='per_monitor'?'每块屏都有独立 Dock/任务栏，各自的屏幕边缘位置分别保存；隐藏原生任务栏时会在每块屏隐藏。':'只在主屏显示 Dock/任务栏，副屏保留 Windows 原生任务栏。'}}</p>
        <div class="pref-label">通知、开始菜单与弹层</div>
        <div class="display-options" role="group" aria-label="通知与弹层显示范围">
          <button :aria-pressed="displayConfig.notifications==='primary'" :disabled="displayBusy" @click="applyDisplay({...displayConfig,notifications:'primary'})">仅主屏</button>
          <button :aria-pressed="displayConfig.notifications==='source'" :disabled="displayBusy" @click="applyDisplay({...displayConfig,notifications:'source'})">跟随鼠标所在屏幕</button>
        </div>
        <p>{{displayConfig.notifications==='source'?'通知、通知面板和托盘 Dock 出现在鼠标所在的屏幕；手动拖动托盘 Dock 后会固定在其所在屏幕，切换到仅主屏再切回可恢复跟随鼠标。开始菜单和设置页始终在触发它的屏幕打开。':'通知、通知面板和托盘 Dock 固定显示在主屏；开始菜单和设置页仍在触发它的屏幕打开。'}}</p>
        <p v-if="displayError" class="shell-error" role="alert">{{displayError}}</p>
        <p>修改立即生效，无需重启。拔掉显示器后，该屏的布局会保留，重新接入时恢复。</p>
      </template>
      <template v-else-if="tab==='monitor'">
        <div class="pref-label">刷新间隔</div>
        <div class="pref-box monitor-intervals" role="group" aria-label="系统资源刷新间隔">
          <button v-for="seconds in [1,2,5]" :key="seconds" type="button" :aria-pressed="interval===seconds" @click="emit('interval',seconds)">
            <Activity/>每 {{seconds}} 秒刷新
          </button>
        </div>
        <p>刷新越快，曲线越细腻；后台只会在桌面卡片或资源详情页正在显示时采样，隐藏后自动停止。</p>
        <div class="pref-label">卡片展示项</div>
        <div class="pref-box monitor-card-items" role="group" aria-label="桌面系统资源卡片展示项">
          <button v-for="item in MONITOR_CARD_DATA_ITEMS" :key="item.key" type="button" role="switch" :aria-checked="monitorCard[item.key]" @click="emit('monitorCardItem',item.key,!monitorCard[item.key])">{{item.label}}<i class="switch-track"/></button>
        </div>
        <div class="pref-label">温度展示项</div>
        <div class="pref-box monitor-card-items" role="group" aria-label="桌面系统资源卡片温度展示项">
          <button v-for="item in MONITOR_CARD_TEMP_ITEMS" :key="item.key" type="button" role="switch" :aria-checked="monitorCard[item.key]" @click="emit('monitorCardItem',item.key,!monitorCard[item.key])">{{item.label}}<i class="switch-track"/></button>
        </div>
        <p>选择桌面系统资源卡片中显示的项目。主板、内存和硬盘温度需要安装温度组件后才会显示读数。</p>
        <div class="pref-label">传感器与温度</div>
        <div class="pref-box">
          <button type="button" @click="emit('page','metrics')"><Activity/>打开系统资源与温度组件<ChevronRight/></button>
        </div>
        <p>CPU、主板、内存和硬盘温度需要可选的温度组件。可在资源详情页的“温度”标签中查看状态并安装，安装时需管理员授权一次，并会一并安装 PawnIO 只读硬件访问驱动。</p>
      </template>
      <template v-else-if="tab==='keys'">
        <div class="pref-box"><button role="switch" :aria-checked="keys" :disabled="busy" @click="emit('keys')">全局快捷键<i class="switch-track"/></button></div>
        <div class="pref-label">键盘组合</div>
        <div class="pref-box"><div v-for="(label,key) in keyHelp" :key="key">{{label}}<kbd>{{key}}{{keys&&!shortcuts.includes(key)?' · 不可用':''}}</kbd></div></div>
      </template>
      <template v-else>
        <div v-if="safe" class="safe-notice"><div><b>安全模式</b><span>桌面组件、应用和文件搜索已暂停</span></div><button :disabled="busy" @click="emit('exitSafe')"><RefreshCw/>退出并重启</button></div>
        <div class="pref-box">
          <button role="switch" :aria-checked="!!auto" :disabled="busy||auto===null" @click="emit('auto')">登录 Windows 时启动<i class="switch-track"/></button>
          <button @click="emit('hide')"><PanelsTopLeft/>隐藏到托盘<ChevronRight/></button>
        </div>
        <p>单击托盘图标恢复 XStar，右键可切换模式或退出。</p>
      </template>
    </div>
  </div>
</template>

<style>
.center{flex:1;min-height:0;font-size:14px;--surface:color-mix(in srgb,currentColor 4%,transparent);--knob:#191c32}
[data-style='2'] .center{--knob:white}
.center button{padding:9px 12px;font-size:14px;gap:9px;border-radius:10px;white-space:nowrap}
.center button:focus-visible{outline:2px solid var(--org-accent);outline-offset:-2px}
.center button[aria-pressed=true],.center .install{background:var(--org-tint);color:var(--org-accent);font-weight:600}
.center svg{width:17px;height:17px;flex:none}
[data-style='2'] .native-panel .center svg,.native-panel[data-style='2'] .center svg{filter:none}
.center p{color:var(--org-muted);margin:10px 0;opacity:1;font-size:13px}
.switch-track{width:36px;height:20px;display:flex;align-items:center;border-radius:20px;background:color-mix(in srgb,currentColor 33%,transparent);padding:3px;flex:none;margin-left:auto}
.switch-track::before{content:'';width:14px;height:14px;background:white;border-radius:100%}
[aria-checked=true] .switch-track{background:var(--org-accent)}
[aria-checked=true] .switch-track::before{margin-left:auto;background:var(--knob)}
.preferences{position:relative;display:grid;grid-template-columns:var(--pref-sidebar-width,204px) minmax(0,1fr)}
.pref-sidebar{display:flex;flex-direction:column;gap:4px;padding:18px 12px;background:var(--surface);border-right:1px solid var(--org-line);overflow:auto}
.pref-sidebar button{position:relative;justify-content:start;padding:11px 12px;gap:12px;color:color-mix(in srgb,currentColor 78%,transparent);transition:background .15s,color .15s,box-shadow .15s}
.pref-sidebar button svg{color:color-mix(in srgb,currentColor 65%,transparent);transition:color .15s}
.pref-sidebar button:last-child{margin-top:auto;color:var(--org-muted)}
.pref-sidebar button:last-child svg{color:inherit}
.pref-sidebar button:hover{background:var(--hover);color:inherit}
.pref-sidebar button:hover svg{color:inherit}
.pref-sidebar button:last-child:hover{color:inherit}
.pref-sidebar button[aria-pressed=true]{background:linear-gradient(135deg,color-mix(in srgb,var(--org-accent) 20%,transparent),color-mix(in srgb,var(--org-accent) 8%,transparent));color:var(--org-accent);font-weight:600;box-shadow:inset 0 0 0 1px color-mix(in srgb,var(--org-accent) 26%,transparent),0 8px 18px -14px color-mix(in srgb,var(--accent) 70%,transparent)}
.pref-sidebar button[aria-pressed=true] svg{color:var(--org-accent)}
.pref-sidebar button[aria-pressed=true]::before{content:'';position:absolute;left:0;top:9px;bottom:9px;width:3px;border-radius:0 3px 3px 0;background:var(--org-accent);box-shadow:0 0 10px color-mix(in srgb,var(--accent) 60%,transparent)}
.pref-sidebar svg:last-child:not(:first-child),.pref-box svg:last-child,.pref-box kbd{margin-left:auto;color:var(--org-muted)}
.pref-resizer{position:absolute;top:0;bottom:0;left:calc(var(--pref-sidebar-width,204px) - 4px);width:9px;z-index:4;display:flex;align-items:center;justify-content:center;cursor:col-resize;touch-action:none;outline:none}
.pref-resizer::after{content:'';width:3px;height:38px;border-radius:99px;background:color-mix(in srgb,var(--org-muted) 38%,transparent);transition:background .15s,height .15s}
.pref-resizer:hover::after,.pref-resizer:focus-visible::after,.pref-resizer.dragging::after{background:var(--org-accent);height:56px}
.pref-scroll,.catalog-scroll{overflow:auto;scrollbar-color:var(--org-line) transparent;scrollbar-width:thin;min-height:0}
.pref-scroll{padding:26px clamp(18px,4vw,44px);width:min(100%,820px);justify-self:center}
.pref-title{font-size:20px;font-weight:600;margin:0 0 20px}
.pref-label{color:var(--org-muted);font-weight:600;font-size:13px;margin:26px 0 10px}
.pref-box{border-radius:16px;border:1px solid var(--org-line);padding:4px 8px;background:var(--surface)}
.pref-box>*{display:flex;align-items:center;justify-content:start;width:100%;min-height:52px;padding:12px;gap:12px}
.pref-box>*+*{border-top:1px solid var(--org-line);border-radius:0}
.pref-box svg:first-child{color:var(--org-accent)}.pref-box kbd{font-size:12px}
.monitor-intervals button svg{margin-left:0!important;width:16px;height:16px;color:var(--org-accent)}
.mode-picker{display:grid;gap:10px;grid-template-columns:repeat(3,minmax(0,1fr))}
.display-options{display:grid;gap:10px;grid-template-columns:repeat(2,minmax(0,1fr))}
.display-options button{border:1px solid var(--org-line);background:var(--surface);justify-content:center;min-height:46px}
.display-options button[aria-pressed=true]{border-color:var(--org-accent);background:var(--org-tint);color:var(--org-accent);font-weight:600}
.display-monitors div{display:flex;align-items:center;gap:10px}
.display-monitors div small{margin-left:auto;color:var(--org-muted)}
.display-monitors span small{margin-left:6px;padding:1px 6px;border-radius:999px;border:1px solid var(--org-line);color:var(--org-accent)}
.mode-picker button{flex-direction:column;padding:5px 5px 10px;border:1px solid var(--org-line);font-size:13px;border-radius:14px;background:var(--surface)}
.mode-picker button[aria-pressed=true]{border-color:var(--org-accent)}
.mode-preview{position:relative;width:100%;height:clamp(66px,12vw,118px);border-radius:10px;overflow:hidden;background:radial-gradient(ellipse at 42% 75%,#ffc19d,transparent 45%),linear-gradient(#343976,#9a76b8 44%,#f09ca7 70%,#665589 71%,#312e69)}
.mode-preview:not(.widgets)::before{content:'';position:absolute;inset:0;background:#3f346b;clip-path:polygon(0 46%,32% 68%,60% 66%,85% 40%,100% 48%,100% 72%,0 71%)}
.mode-preview.widgets{background:linear-gradient(135deg,#153e74,#367cc5 60%,#364799)}
.mode-preview i{position:absolute;background:#ffffff4d;border:1px solid #ffffff66;border-radius:4px;left:16%;width:25%;height:35%;top:29%}
.mode-preview i+i{left:auto;right:7%;height:42%}.mode-preview i:last-of-type{width:42%;height:10%;top:84%;left:29%}
.mode-preview.desktop:after{content:'';position:absolute;left:5%;top:9%;width:6px;height:7px;border-radius:1px;background:#fff;box-shadow:0 12px #ffe38b,0 24px #e4f4ff,0 36px #96ebff}
 .mode-preview svg{position:absolute;right:6px;top:6px;border-radius:50%;background:white;color:#403873;padding:2px;stroke-width:3}
 .logo-picker{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:9px}.logo-picker button{display:grid;justify-items:center;gap:7px;padding:12px 6px;border:1px solid var(--org-line);background:var(--surface);border-radius:14px}.logo-picker button[aria-pressed=true]{border-color:var(--org-accent);background:var(--org-tint)}.logo-picker .logo{width:42px;height:42px;color:var(--org-accent)}.logo-picker small{font-size:11px;color:var(--org-muted)}
.plugins{display:flex;flex-direction:column}
.catalog-tools,.catalog-bottom,.plug-top{display:flex;align-items:center;gap:6px}
.catalog-tools{padding:18px 24px 16px}
.catalog-tools label{display:flex;align-items:center;gap:8px;padding:0 12px;height:37px;border:1px solid var(--org-line);border-radius:12px;background:var(--surface);margin-left:auto;width:min(36%,250px);color:var(--org-muted)}
.catalog-tools label:focus-within{border-color:var(--org-accent)}
.catalog-tools input[type=search]{background:transparent;outline:none;border:none;margin:0;padding:0;color:var(--ink)}
.catalog-scroll{flex:1;padding:0 24px 16px}
.catalog{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,226px),1fr));gap:12px}
.catalog article{display:flex;flex-direction:column;background:linear-gradient(135deg,color-mix(in srgb,var(--art) 7%,transparent),transparent 62%),var(--surface);border:1px solid var(--org-line);border-radius:17px;padding:15px 16px 10px}
.plug-icon{width:36px;height:36px;display:grid;place-items:center;background:color-mix(in srgb,var(--art) 15%,transparent);color:var(--art);border-radius:11px;margin-right:4px}
.plug-icon svg{width:21px;height:21px}
[data-style='2'] .plug-icon{color:color-mix(in srgb,var(--art) 55%,black);background:color-mix(in srgb,var(--art) 24%,white)}
.plug-top b{font-size:15px}.plug-top .uninstall{margin-left:auto;padding:8px;color:var(--org-muted)}
.plug-top .uninstall:hover{background:#ef536f25;color:#fe879d}[data-style='2'] .uninstall:hover{color:#992d4a}
.catalog article p{flex:1;margin:12px 0;line-height:1.55}
.catalog .plug-switch{color:var(--org-muted);justify-content:space-between;font-size:13px;margin:0 -6px;padding:7px 6px}
.catalog .plug-switch[aria-checked=true]{color:var(--org-accent)}
.catalog-bottom{border-top:1px solid var(--org-line);padding:8px 22px;color:var(--org-muted);font-size:13px}
.safe-notice{display:flex;align-items:center;justify-content:space-between;gap:14px;padding:14px 15px;margin-bottom:16px;border:1px solid color-mix(in srgb,#f4c56a 42%,var(--org-line));border-radius:15px;background:color-mix(in srgb,#f4c56a 10%,transparent)}.safe-notice>div{display:grid;gap:4px;min-width:0}.safe-notice b{color:#ffd98a;font-size:14px}.safe-notice span{color:var(--org-muted);font-size:12px}.safe-notice button{flex:none;background:color-mix(in srgb,#f4c56a 16%,transparent);color:#ffd98a;border:1px solid color-mix(in srgb,#f4c56a 34%,transparent)}
.catalog-bottom button{margin-left:auto}.no-results{display:grid;justify-items:center;gap:16px;margin-top:12vh;color:var(--org-muted)}
.pref-scroll.wall-scroll{width:min(100%,1040px);padding-bottom:40px}
.wall-page{display:grid;gap:14px;min-width:0}
.wall-header{display:flex;align-items:flex-start;justify-content:space-between;gap:18px;height:auto;min-height:0;padding:0;background:none;border:0}
.wall-header-copy{display:grid;gap:5px;min-width:0}
.wall-header-copy b{font-size:15px;letter-spacing:.01em}
.wall-header-copy span{max-width:660px;color:var(--org-muted);font-size:12.5px;line-height:1.6}
.wall-manager-actions{display:flex;align-items:center;justify-content:flex-end;gap:8px;flex:none;flex-wrap:wrap}
.center .wall-add{display:inline-flex;align-items:center;gap:7px;min-height:38px;padding:8px 13px;border:1px solid var(--org-line);border-radius:11px;background:var(--surface);color:inherit;font-size:12.5px;white-space:nowrap;cursor:pointer;transition:border-color .15s,background .15s,color .15s}
.center .wall-add:hover:not(:disabled){border-color:color-mix(in srgb,var(--org-accent) 38%,transparent);color:var(--org-accent)}
.center .wall-add.primary{border-color:color-mix(in srgb,var(--org-accent) 42%,transparent);background:linear-gradient(135deg,color-mix(in srgb,var(--org-accent) 24%,transparent),color-mix(in srgb,var(--org-accent) 10%,transparent));color:var(--org-accent);font-weight:600}
.center .wall-add:disabled{opacity:.55;cursor:default}
.center .wall-add svg,.center .wall-icon-btn svg{width:15px;height:15px}
.center .wall-icon-btn{display:grid;place-items:center;width:38px;height:38px;padding:0;border:1px solid var(--org-line);border-radius:11px;background:var(--surface);color:var(--org-muted);cursor:pointer;transition:border-color .15s,color .15s}
.center .wall-icon-btn:hover:not(:disabled){border-color:color-mix(in srgb,var(--org-accent) 38%,transparent);color:var(--org-accent)}
.wall-icon-btn .spinning,.wall-empty-icon .spinning{animation:wall-spin .8s linear infinite}
@keyframes wall-spin{to{transform:rotate(360deg)}}
.center .wall-error,.center .wall-notice{display:flex;align-items:center;gap:7px;margin:0;padding:10px 12px;border-radius:11px;font-size:12.5px;opacity:1}
.center .wall-error{border:1px solid color-mix(in srgb,#f48a9a 40%,transparent);background:color-mix(in srgb,#f48a9a 10%,transparent);color:#ffb3bf}
.center .wall-notice{border:1px solid color-mix(in srgb,var(--org-accent) 30%,transparent);background:color-mix(in srgb,var(--org-accent) 8%,transparent);color:var(--org-accent)}
.wall-tabs{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:8px}
.center .wall-tabs button{display:flex;align-items:center;gap:11px;width:100%;min-width:0;min-height:58px;padding:10px 12px;border:1px solid var(--org-line);border-radius:14px;background:var(--surface);color:var(--org-muted);font-size:12.5px;font-weight:500;text-align:left;white-space:normal;cursor:pointer;transition:border-color .15s,background .15s,box-shadow .15s,color .15s}
.center .wall-tabs button:hover{color:inherit;border-color:color-mix(in srgb,var(--org-accent) 26%,var(--org-line))}
.center .wall-tabs button.active{border-color:color-mix(in srgb,var(--org-accent) 46%,transparent);background:linear-gradient(135deg,color-mix(in srgb,var(--org-accent) 16%,transparent),color-mix(in srgb,var(--org-accent) 5%,transparent));color:inherit;box-shadow:0 10px 24px -20px color-mix(in srgb,var(--accent) 80%,transparent)}
.wall-tab-icon{display:grid;place-items:center;flex:none;width:36px;height:36px;border-radius:10px;background:color-mix(in srgb,currentColor 8%,transparent);color:var(--org-muted);transition:background .15s,color .15s}
.center .wall-tabs .wall-tab-icon svg{width:18px;height:18px}
.center .wall-tabs button.active .wall-tab-icon{background:color-mix(in srgb,var(--org-accent) 20%,transparent);color:var(--org-accent)}
.wall-tab-text{display:grid;gap:2px;min-width:0;flex:1}
.wall-tab-text b{font-size:13.5px;font-weight:600;color:inherit}
.center .wall-tabs button.active .wall-tab-text b{color:var(--org-accent)}
.wall-tab-text small{overflow:hidden;color:var(--org-muted);font-size:11px;font-weight:400;text-overflow:ellipsis;white-space:nowrap}
.wall-tabs button .tab-count{display:grid;place-items:center;flex:none;min-width:26px;height:22px;padding:0 7px;border-radius:999px;background:color-mix(in srgb,currentColor 8%,transparent);font-size:11px;font-weight:600;opacity:.85}
.wall-empty{display:grid;justify-items:center;gap:9px;padding:48px 20px;border:1px dashed var(--org-line);border-radius:20px;background:radial-gradient(ellipse at 50% 0,var(--org-tint),transparent 62%),var(--surface);text-align:center;color:var(--org-muted)}
.wall-empty b{color:inherit;font-size:15px}
.wall-empty>span:not(.wall-empty-icon){max-width:430px;font-size:12.5px;line-height:1.6}
.wall-empty-icon{display:grid;place-items:center;width:48px;height:48px;border-radius:15px;background:var(--org-tint);color:var(--org-accent)}
.center .wall-empty-icon svg{width:22px;height:22px}
.wall-empty>div{display:flex;gap:8px;margin-top:6px;flex-wrap:wrap;justify-content:center}
.center .wall-empty{margin:0;opacity:1}
.wall-empty-inline{padding:26px 16px;border-radius:16px}
.wall-library-bar{display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap;min-width:0}
.wall-filter{display:flex;gap:6px;flex-wrap:wrap;min-width:0}
.center .wall-filter button{display:inline-flex;align-items:center;gap:6px;height:32px;min-height:0;padding:0 11px;border:1px solid var(--org-line);border-radius:999px;background:transparent;color:var(--org-muted);font-size:12px;font-weight:500;white-space:nowrap;cursor:pointer;transition:border-color .15s,background .15s,color .15s}
.center .wall-filter button b{font-size:11px;font-weight:600;opacity:.8}
.center .wall-filter button:hover{border-color:color-mix(in srgb,var(--org-accent) 32%,var(--org-line));color:inherit}
.center .wall-filter button[aria-pressed=true]{border-color:color-mix(in srgb,var(--org-accent) 42%,transparent);background:var(--org-tint);color:var(--org-accent);font-weight:600}
.center .wall-filter button svg{width:13px;height:13px}
.wall-total-note{display:inline-flex;align-items:center;gap:6px;color:var(--org-muted);font-size:11.5px;white-space:nowrap}
.center .wall-total-note svg{width:13px;height:13px}
.wall-sections{display:grid;gap:20px;min-width:0}
.wall-section{display:grid;gap:10px;min-width:0;padding:0;background:none;border:0;border-radius:0;box-shadow:none;backdrop-filter:none}
.wall-section-head{display:flex;align-items:center;gap:10px;min-width:0;height:auto;padding:0;background:none;border:0}
.wall-section-icon{display:grid;place-items:center;flex:none;width:34px;height:34px;border-radius:10px;background:var(--org-tint);color:var(--org-accent)}
.center .wall-section-icon svg{width:17px;height:17px}
.wall-section-head>div{display:grid;gap:2px;min-width:0}
.wall-section-head h3{display:flex;align-items:center;gap:7px;margin:0;font-size:13.5px;font-weight:600}
.wall-section-head h3 small{display:inline-grid;place-items:center;min-width:20px;height:18px;margin-top:0;padding:0 6px;border-radius:999px;background:color-mix(in srgb,currentColor 8%,transparent);color:var(--org-muted);font-size:10.5px;font-weight:600;opacity:1}
.wall-section-head p{margin:0;color:var(--org-muted);font-size:11.5px;line-height:1.5;opacity:1}
.pref-label small{margin-left:6px;font-weight:400;color:var(--org-muted)}
.wall-folders{display:grid;gap:10px}
.wall-folder{padding:0;border:1px solid var(--org-line);border-radius:16px;background:var(--surface);box-shadow:none;backdrop-filter:none;overflow:hidden;transition:border-color .15s}
.wall-folder:hover{border-color:color-mix(in srgb,var(--org-accent) 25%,var(--org-line))}
.wall-folder>header{display:flex;align-items:center;gap:10px;height:auto;padding:11px 12px 11px 14px;background:none;border-bottom:1px solid var(--org-line)}
.wall-folder-icon{display:grid;place-items:center;flex:none;width:32px;height:32px;border-radius:10px;background:var(--org-tint);color:var(--org-accent)}
.center .wall-folder-icon svg{width:16px;height:16px}
.wall-folder>header>div{display:grid;gap:2px;min-width:0;flex:1}
.wall-folder>header b{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-size:13px}
.wall-folder>header small{display:block;margin-top:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:var(--org-muted);font-size:11px;opacity:1}
.center .wall-remove{display:grid;place-items:center;flex:none;width:30px;height:30px;padding:0;border:1px solid transparent;border-radius:9px;background:transparent;color:var(--org-muted);cursor:pointer}
.center .wall-remove svg{width:15px;height:15px}
.center .wall-remove:hover:not(:disabled){border-color:color-mix(in srgb,#ef536f 32%,transparent);background:color-mix(in srgb,#ef536f 14%,transparent);color:#ff879b}
.center .wall-folder-note{margin:0;padding:14px;color:var(--org-muted);font-size:12.5px;opacity:1}
.wall-thumbs{display:grid;grid-template-columns:repeat(auto-fill,minmax(104px,1fr));gap:8px;padding:10px 12px 12px;max-height:310px;overflow:auto;overscroll-behavior:contain;scrollbar-gutter:stable;scrollbar-width:thin;scrollbar-color:var(--org-line) transparent}
.wall-thumbs figure{display:flex;flex-direction:column;gap:4px;min-width:0;margin:0;content-visibility:auto;contain-intrinsic-size:104px 86px}
.wall-thumbs img{display:block;width:100%;height:auto;aspect-ratio:16/10;object-fit:cover;border:1px solid var(--org-line);border-radius:9px;background:#10111a;transition:border-color .15s,transform .15s}
.wall-thumbs figure:hover img{border-color:color-mix(in srgb,var(--org-accent) 36%,transparent);transform:translateY(-1px)}
.wall-thumbs figcaption{overflow:hidden;color:var(--org-muted);font-size:10.5px;text-overflow:ellipsis;white-space:nowrap}
.wall-singles{display:grid;grid-template-columns:repeat(auto-fill,minmax(176px,1fr));gap:11px}
.wall-card{display:flex;flex-direction:column;min-width:0;margin:0;border:1px solid var(--org-line);border-radius:14px;background:var(--surface);overflow:hidden;content-visibility:auto;contain-intrinsic-size:176px 150px;transition:border-color .15s,transform .15s,box-shadow .15s}
.wall-card:hover{border-color:color-mix(in srgb,var(--org-accent) 32%,var(--org-line));transform:translateY(-1px);box-shadow:0 12px 26px -22px #000}
.wall-card-img{position:relative;display:grid;place-items:center;aspect-ratio:16/10;background:#10111a;color:var(--org-muted);overflow:hidden}
.wall-card-img img{display:block;width:100%;height:100%;object-fit:cover;transition:transform .25s ease}
.wall-card:hover .wall-card-img img{transform:scale(1.03)}
.center .wall-card-img>svg{width:32px;height:32px;opacity:.45}
.wall-kind-badge,.wall-missing{position:absolute;padding:2px 7px;border-radius:999px;font-size:10px;line-height:1.6;pointer-events:none}
.wall-kind-badge{left:8px;top:8px;background:#0c0d17cc;color:#fff;backdrop-filter:blur(4px)}
.wall-missing{left:8px;bottom:8px;background:#1b1020dd;color:#ffb3bf}
.wall-card figcaption{display:flex;align-items:center;gap:6px;padding:7px 6px 7px 10px}
.wall-card figcaption>span{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-size:12px}
@media(max-width:760px){.wall-header{flex-direction:column}.wall-manager-actions{justify-content:flex-start;width:100%}.wall-tabs{grid-template-columns:1fr}.wall-thumbs{grid-template-columns:repeat(auto-fill,minmax(86px,1fr))}}
@media(max-width:520px){.wall-tab-text small{display:none}.center .wall-tabs button{min-height:50px}.wall-singles{grid-template-columns:repeat(auto-fill,minmax(136px,1fr))}}
@media(max-width:690px){.preferences{display:flex;flex-direction:column}.pref-resizer{display:none}.pref-sidebar{flex-direction:row;flex:none;padding:7px;border:0;scrollbar-width:thin}.pref-sidebar button{font-size:13px;padding:9px 11px;gap:6px}.pref-sidebar button[aria-pressed=true]::before{display:none}.catalog-tools{padding:12px}.catalog-scroll{padding-inline:12px}.catalog{grid-template-columns:repeat(2,minmax(0,1fr))}.catalog article{padding:12px}.pref-scroll{padding-block:16px}}
@media(max-width:580px){.pref-sidebar button{flex:1;justify-content:center;padding:9px 6px}.pref-sidebar button svg{display:none}.pref-sidebar button:last-child{margin-top:0}.pref-sidebar{gap:2px}}
@media(prefers-reduced-motion:reduce){.native-panel *{transition:none!important;animation:none!important}}
</style>
