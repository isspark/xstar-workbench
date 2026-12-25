<script setup lang="ts">
import {computed,onBeforeUnmount,onMounted,reactive,ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {ChevronDown,CircleAlert,CircleCheck,CircleUserRound,Download,LoaderCircle,LogIn,LogOut,QrCode,RefreshCw,RotateCcw,Search,Store,Trash2,Wrench,X} from 'lucide-vue-next'

type WorkshopItem={id:string;title:string;previewUrl:string;tags:string[];kind:string;subscriptions:number|null;favorited:number|null;timeCreated:number|null;timeUpdated:number|null;fileSize:number|null;creator:string|null;description:string|null;downloaded:boolean}
type SearchResult={items:WorkshopItem[];total:number;page:number;pageSize:number;hasMore:boolean;truncated:boolean;degraded:boolean}
type ToolStatus={installed:boolean;path:string|null;version:string|null;platformSupported:boolean;installing:boolean;progress:number;message:string;error:string|null;license:string;source:string}
type CredentialsStatus={configured:boolean;username:string;hasToken:boolean;passwordSaved:boolean;hasPassword:boolean}
type QrSnapshot={status:string;qrLines:string[];statusText:string;username:string;error:string;sessionId:string}
type WorkshopTask={id:string;itemId:string;title:string;status:string;progress:number;message:string;error:string|null;guard:string|null;createdAt:number;updatedAt:number}
type DownloadsView={tasks:WorkshopTask[];tool:ToolStatus;maxConcurrent:number}

const emit=defineEmits<{downloaded:[]}>()

const kindLabels:Record<string,string>={scene:'场景',video:'视频',web:'网页',gif:'GIF',application:'应用程序',unknown:'壁纸'}
const sortOptions=[['trend','热门趋势'],['totaluniquesubscribers','最多订阅'],['totalfavorited','最多收藏'],['timecreated','最新发布'],['mostrecent','最近更新']]
const kindOptions=[['all','全部类型'],['scene','场景'],['video','视频'],['web','网页'],['gif','GIF']]
const statusLabels:Record<string,string>={queued:'排队中',authenticating:'登录/验证',downloading:'下载中',installing:'安装中',done:'已完成',failed:'失败',canceled:'已取消'}

const query=ref(''),kind=ref('all'),sort=ref('trend'),days=ref(0)
const searching=ref(false),searchError=ref(''),results=ref<WorkshopItem[]>([]),total=ref(0),hasMore=ref(false),page=ref(1),degraded=ref(false),searched=ref(false)
const tasks=ref<WorkshopTask[]>([]),maxConcurrent=ref(2)
const tool=ref<ToolStatus>({installed:false,path:null,version:null,platformSupported:true,installing:false,progress:0,message:'',error:null,license:'GPL-2.0',source:'https://github.com/SteamRE/DepotDownloader'})
const cred=ref<CredentialsStatus>({configured:false,username:'',hasToken:false,passwordSaved:false,hasPassword:false})
const credForm=reactive({username:'',password:''})
const qr=ref<QrSnapshot>({status:'idle',qrLines:[],statusText:'未开始',username:'',error:'',sessionId:''})
const actionError=ref(''),notice=ref('')
const guardCodes=reactive<Record<string,string>>({})
const detailOpen=ref<Record<string,boolean>>({})
const detailData=ref<Record<string,WorkshopItem>>({})
const detailLoading=ref<Record<string,boolean>>({})
const loginOpen=ref(false)
const seenDone=new Set<string>()
let pollTimer=0,qrPolling=false,downloadsInitialized=false,credentialsInitialized=false

const activeTasks=computed(()=>tasks.value.filter(t=>['queued','authenticating','downloading','installing'].includes(t.status)))
const canSearch=computed(()=>!searching.value)
const hasFinished=computed(()=>tasks.value.some(t=>!isActive(t.status)))

function notify(text:string){notice.value=text;window.setTimeout(()=>{if(notice.value===text)notice.value=''},3200)}
function fmtCount(value:number|null|undefined){
  if(value==null)return '—'
  if(value>=10000)return `${(value/10000).toFixed(value>=100000?0:1)} 万`
  return String(value)
}
function fmtSize(value:number|null|undefined){
  if(!value)return ''
  if(value>=1048576)return `${(value/1048576).toFixed(1)} MB`
  if(value>=1024)return `${(value/1024).toFixed(0)} KB`
  return `${value} B`
}
function cleanText(value:string){
  return value.replace(/\[\/?[^\]]+\]/g,'').replace(/\r/g,'').replace(/\n{3,}/g,'\n\n').trim()
}
function isActive(status:string){return ['queued','authenticating','downloading','installing'].includes(status)}
function activeTask(itemId:string){return tasks.value.find(t=>t.itemId===itemId&&isActive(t.status))}
function taskPercent(itemId:string){return Math.round(activeTask(itemId)?.progress||0)}
function clampPercent(value:number){return Math.max(0,Math.min(100,value))}

async function loadTool(){
  try{const t=await invoke<ToolStatus>('workshop_tool_status');tool.value=t}
  catch(e){searchError.value=String(e)}
}
async function loadCredentials(){
  try{
    const status=await invoke<CredentialsStatus>('workshop_credentials_status')
    cred.value=status
    if(!credForm.username&&status.username)credForm.username=status.username
    if(!credentialsInitialized){
      credentialsInitialized=true
      loginOpen.value=!status.configured||!status.hasToken
    }
  }catch(e){actionError.value=String(e)}
}
async function loadDownloads(){
  try{
    const view=await invoke<DownloadsView>('workshop_downloads')
    tasks.value=view.tasks
    tool.value=view.tool
    maxConcurrent.value=view.maxConcurrent
    if(!downloadsInitialized){
      downloadsInitialized=true
      for(const task of view.tasks){if(task.status==='done')seenDone.add(task.id)}
      return
    }
    for(const task of view.tasks){
      if(task.status==='done'){
        if(!seenDone.has(task.id)){
          seenDone.add(task.id)
          const item=results.value.find(i=>i.id===task.itemId)
          if(item)item.downloaded=true
          emit('downloaded')
        }
      }else if(task.status==='failed'||task.status==='canceled'){
        seenDone.delete(task.id)
      }
    }
  }catch(e){actionError.value=String(e)}
}

async function runSearch(reset=true){
  if(searching.value)return
  if(reset)page.value=1
  searching.value=true;searchError.value=''
  try{
    const res=await invoke<SearchResult>('workshop_search',{query:query.value.trim(),kind:kind.value,sort:sort.value,days:days.value||null,page:page.value})
    if(reset){results.value=res.items}
    else{const known=new Set(results.value.map(i=>i.id));results.value=[...results.value,...res.items.filter(i=>!known.has(i.id))]}
    total.value=res.total;hasMore.value=res.hasMore;degraded.value=res.degraded;searched.value=true
  }catch(e){searchError.value=String(e)}
  finally{searching.value=false}
}
async function loadMore(){if(!hasMore.value||searching.value)return;page.value+=1;await runSearch(false)}
function submitSearch(){void runSearch(true)}

async function toggleDetail(item:WorkshopItem){
  const open=!detailOpen.value[item.id]
  detailOpen.value[item.id]=open
  if(!open||detailData.value[item.id])return
  detailLoading.value[item.id]=true
  try{
    const detail=await invoke<WorkshopItem|null>('workshop_item',{id:item.id})
    if(detail)detailData.value[item.id]=detail
  }catch(e){actionError.value=String(e)}
  finally{detailLoading.value[item.id]=false}
}
function descriptionOf(item:WorkshopItem){
  const detail=detailData.value[item.id]
  return cleanText(detail?.description||item.description||'')
}

async function installTool(){
  actionError.value=''
  try{
    tool.value=await invoke<ToolStatus>('workshop_tool_install')
    if(!tool.value.installed&&!tool.value.installing&&tool.value.error)actionError.value=tool.value.error
  }catch(e){actionError.value=String(e)}
}
async function saveCredentials(){
  actionError.value=''
  if(!credForm.username.trim()){actionError.value='请输入 Steam 账号名';return}
  try{
    cred.value=await invoke<CredentialsStatus>('workshop_save_credentials',{username:credForm.username.trim(),password:credForm.password||null})
    credForm.password=''
    notify('已保存 Steam 登录信息')
  }catch(e){actionError.value=String(e)}
}
async function clearCredentials(){
  actionError.value=''
  try{
    if(qr.value.status==='pending')await cancelQr()
    cred.value=await invoke<CredentialsStatus>('workshop_clear_credentials')
    credForm.username='';credForm.password=''
    qr.value={status:'idle',qrLines:[],statusText:'未开始',username:'',error:'',sessionId:''}
    notify('已清除 Steam 登录信息')
  }catch(e){actionError.value=String(e)}
}
async function startQr(){
  actionError.value=''
  loginOpen.value=true
  try{
    qr.value=await invoke<QrSnapshot>('workshop_login_qr_start')
    pollQr()
  }catch(e){actionError.value=String(e)}
}
async function pollQr(){
  if(qrPolling)return
  qrPolling=true
  try{
    while(qr.value.status==='pending'){
      await new Promise(resolve=>window.setTimeout(resolve,900))
      const snapshot=await invoke<QrSnapshot>('workshop_login_qr_status')
      qr.value=snapshot
      if(snapshot.status==='success'){
        await loadCredentials()
        if(snapshot.username){credForm.username=snapshot.username;notify(`已通过 Steam 扫码登录：${snapshot.username}`)}
        else notify('Steam 扫码登录成功')
      }else if(snapshot.status==='error'||snapshot.status==='canceled'){
        if(snapshot.error)actionError.value=snapshot.error
      }
    }
  }catch(e){actionError.value=String(e)}
  finally{qrPolling=false}
}
async function cancelQr(){
  try{qr.value=await invoke<QrSnapshot>('workshop_login_qr_cancel')}
  catch(e){actionError.value=String(e)}
}

async function downloadItem(item:WorkshopItem){
  actionError.value=''
  try{
    await invoke<string>('workshop_download',{itemId:item.id,title:item.title})
    notify(`已加入下载队列：${item.title}`)
    await loadDownloads()
  }catch(e){actionError.value=String(e)}
}
async function cancelTask(task:WorkshopTask){
  try{await invoke('workshop_download_cancel',{id:task.id});await loadDownloads()}
  catch(e){actionError.value=String(e)}
}
async function retryTask(task:WorkshopTask){
  try{await invoke('workshop_download_retry',{id:task.id});await loadDownloads()}
  catch(e){actionError.value=String(e)}
}
async function submitGuard(task:WorkshopTask){
  const code=(guardCodes[task.id]||'').trim()
  if(!code){actionError.value='请输入 Steam Guard 验证码';return}
  try{
    await invoke('workshop_download_guard',{id:task.id,code})
    guardCodes[task.id]=''
    await loadDownloads()
  }catch(e){actionError.value=String(e)}
}
async function removeTask(task:WorkshopTask,deleteFiles:boolean){
  try{
    await invoke('workshop_download_remove',{id:task.id,deleteFiles})
    await loadDownloads()
    if(deleteFiles){
      const item=results.value.find(i=>i.id===task.itemId)
      if(item)item.downloaded=false
      emit('downloaded')
      notify('已删除下载的壁纸文件')
    }
  }catch(e){actionError.value=String(e)}
}
async function clearFinished(){
  try{await invoke('workshop_downloads_clear');await loadDownloads()}
  catch(e){actionError.value=String(e)}
}

async function poll(){
  if(tool.value.installing){
    try{
      const next=await invoke<ToolStatus>('workshop_tool_status')
      tool.value=next
      if(!next.installing&&next.error)actionError.value=next.error
      if(!next.installing&&next.installed)notify('DepotDownloader 下载工具已就绪')
    }catch(e){actionError.value=String(e)}
  }
  const hasActive=activeTasks.value.length>0
  if(hasActive||tasks.value.length){
    await loadDownloads()
  }
}

onMounted(()=>{
  void loadTool()
  void loadCredentials()
  void loadDownloads()
  void runSearch(true)
  pollTimer=window.setInterval(()=>{void poll()},1000)
})
onBeforeUnmount(()=>{window.clearInterval(pollTimer)})
</script>

<template>
  <section class="ws-panel">
    <header class="ws-hero">
      <div class="ws-hero-copy">
        <span class="ws-eyebrow"><Store/>Wallpaper Engine 创意工坊</span>
        <h3>Steam 创意工坊</h3>
        <p>在线搜索 Wallpaper Engine 创意工坊作品，登录 Steam 后通过 DepotDownloader 下载到本地壁纸库。</p>
      </div>
      <div class="ws-status-grid">
        <div class="ws-status-card" :class="{ok:tool.installed,err:!!tool.error}">
          <span class="ws-status-icon">
            <LoaderCircle v-if="tool.installing" class="ws-spin"/>
            <CircleCheck v-else-if="tool.installed"/>
            <CircleAlert v-else/>
          </span>
          <div class="ws-status-copy">
            <b>下载工具</b>
            <small>{{tool.installing?`正在安装 DepotDownloader ${Math.round(tool.progress*100)}%`:tool.installed?`DepotDownloader 已就绪${tool.version?` · ${tool.version}`:''}`:'尚未安装 DepotDownloader'}}</small>
          </div>
          <button v-if="!tool.installed" type="button" class="ws-btn primary small" :disabled="tool.installing||!tool.platformSupported" @click="installTool">
            <LoaderCircle v-if="tool.installing" class="ws-spin"/><Wrench v-else/>{{tool.installing?'安装中…':'安装'}}
          </button>
          <button v-else type="button" class="ws-icon-btn" title="重新检测下载工具" aria-label="重新检测下载工具" @click="loadTool"><RefreshCw/></button>
          <div v-if="tool.installing" class="ws-tool-progress"><i :style="{width:`${clampPercent(tool.progress*100)}%`}"/></div>
        </div>
        <button type="button" class="ws-status-card ws-account-trigger" :class="{ok:cred.hasToken,open:loginOpen}" :aria-expanded="loginOpen" @click="loginOpen=!loginOpen">
          <span class="ws-status-icon">
            <CircleCheck v-if="cred.hasToken"/>
            <CircleUserRound v-else/>
          </span>
          <div class="ws-status-copy">
            <b>Steam 账号</b>
            <small v-if="cred.hasToken">已保存登录令牌{{cred.username?` · ${cred.username}`:''}}</small>
            <small v-else-if="cred.configured">已配置{{cred.username?` · ${cred.username}`:''}}</small>
            <small v-else>未登录，点击展开登录</small>
          </div>
          <ChevronDown class="ws-chev" :class="{open:loginOpen}"/>
        </button>
      </div>
    </header>

    <div v-if="tool.error" class="ws-banner error" role="alert"><CircleAlert/>{{tool.error}}</div>
    <div v-if="actionError" class="ws-banner error" role="alert"><CircleAlert/>{{actionError}}<button type="button" class="ws-x" aria-label="关闭提示" @click="actionError=''"><X/></button></div>
    <div v-if="notice" class="ws-banner ok" role="status"><CircleCheck/>{{notice}}</div>

    <div v-if="loginOpen" class="ws-login">
      <div class="ws-login-head">
        <div class="ws-login-title">
          <b>Steam 登录</b>
          <span v-if="cred.hasToken" class="ws-pill ok"><CircleCheck/>已保存登录令牌</span>
          <span v-else-if="cred.configured" class="ws-pill"><LogIn/>{{cred.username?'已配置账号':'已配置'}}</span>
          <span v-else class="ws-pill muted">未登录</span>
        </div>
        <p>下载创意工坊需要拥有 Wallpaper Engine 的 Steam 账号。可保存账号密码（经 Windows DPAPI 加密），或使用 Steam 手机应用扫码登录。</p>
      </div>
      <div class="ws-cred-form">
        <label class="ws-field">
          <span>Steam 账号名</span>
          <input v-model="credForm.username" type="text" autocomplete="username" placeholder="输入 Steam 账号名">
        </label>
        <label class="ws-field">
          <span>密码</span>
          <input v-model="credForm.password" type="password" autocomplete="current-password" :placeholder="cred.passwordSaved?'已保存密码（留空则不变）':'Steam 密码（可选）'">
        </label>
        <div class="ws-cred-actions">
          <button type="button" class="ws-btn primary" @click="saveCredentials"><LogIn/>保存登录</button>
          <button type="button" class="ws-btn" @click="startQr" :disabled="!tool.installed||qr.status==='pending'"><QrCode/>{{qr.status==='pending'?'获取二维码中…':'扫码登录'}}</button>
          <button v-if="cred.configured" type="button" class="ws-btn ghost danger" title="清除已保存的账号、密码与登录令牌" @click="clearCredentials"><LogOut/>清除登录</button>
        </div>
      </div>
      <div v-if="qr.status==='pending'||qr.status==='error'" class="ws-qr-box">
        <div class="ws-qr-head">
          <b>{{qr.statusText||'Steam 扫码登录'}}</b>
          <span v-if="qr.status==='pending'">请使用 Steam 手机应用扫码确认（约 75 秒内有效）</span>
          <button v-if="qr.status==='pending'" type="button" class="ws-btn small ghost" @click="cancelQr"><X/>取消</button>
        </div>
        <pre v-if="qr.status==='pending'&&qr.qrLines.length" class="ws-qr" aria-label="Steam 登录二维码">{{qr.qrLines.join('\n')}}</pre>
        <p v-else-if="qr.status==='pending'" class="ws-qr-wait"><LoaderCircle class="ws-spin"/>正在生成二维码…</p>
        <p v-else-if="qr.error" class="ws-banner error"><CircleAlert/>{{qr.error}}</p>
      </div>
    </div>

    <div v-if="activeTasks.length" class="ws-active-strip">
      <div class="ws-active-strip-head">
        <LoaderCircle class="ws-spin"/>
        <b>正在处理 {{activeTasks.length}} 个下载任务</b>
        <span>最多同时 {{maxConcurrent}} 个</span>
      </div>
      <div class="ws-active-list">
        <div v-for="task in activeTasks" :key="task.id" class="ws-active-item">
          <span :title="task.title">{{task.title}}</span>
          <div class="ws-progress"><i :style="{width:`${clampPercent(task.progress)}%`}"/></div>
          <small>{{statusLabels[task.status]||task.status}} {{Math.round(task.progress)}}%</small>
        </div>
      </div>
    </div>

    <div class="ws-search">
      <form class="ws-search-form" @submit.prevent="submitSearch">
        <label class="ws-search-input">
          <Search/>
          <input v-model="query" type="search" placeholder="搜索创意工坊壁纸名称、作者或关键词…" aria-label="搜索创意工坊">
        </label>
        <button type="submit" class="ws-btn primary ws-search-submit" :disabled="!canSearch">
          <LoaderCircle v-if="searching" class="ws-spin"/><Search v-else/>{{searching?'搜索中…':'搜索'}}
        </button>
      </form>
      <div class="ws-filters">
        <label class="ws-select">
          <select v-model="kind" aria-label="作品类型" @change="submitSearch">
            <option v-for="[value,label] in kindOptions" :key="value" :value="value">{{label}}</option>
          </select>
          <ChevronDown/>
        </label>
        <label class="ws-select">
          <select v-model="sort" aria-label="排序方式" @change="submitSearch">
            <option v-for="[value,label] in sortOptions" :key="value" :value="value">{{label}}</option>
          </select>
          <ChevronDown/>
        </label>
        <label class="ws-select">
          <select v-model.number="days" aria-label="发布时间" @change="submitSearch">
            <option :value="0">不限时间</option>
            <option :value="7">最近 7 天</option>
            <option :value="30">最近 30 天</option>
            <option :value="90">最近 90 天</option>
          </select>
          <ChevronDown/>
        </label>
      </div>
      <div v-if="searched&&(total||degraded)" class="ws-result-meta">
        <span v-if="total">共约 {{fmtCount(total)}} 个结果 · 已加载 {{results.length}} 个</span>
        <span v-if="degraded" class="ws-degraded"><CircleAlert/>详情接口暂时不可用，仅显示基础信息</span>
      </div>
      <div v-if="searchError" class="ws-banner error" role="alert"><CircleAlert/>{{searchError}}</div>

      <div v-if="searching&&!results.length" class="ws-skeletons" aria-hidden="true">
        <div v-for="n in 8" :key="n" class="ws-skeleton"><i/><div><b/><span/></div></div>
      </div>
      <div v-else-if="searched&&!searching&&!results.length&&!searchError" class="ws-empty-state">
        <span class="ws-empty-icon"><Search/></span>
        <b>没有找到匹配的作品</b>
        <p>换个关键词，或放宽类型和发布时间筛选再试试。</p>
      </div>
      <div v-else-if="results.length" class="ws-grid">
        <article v-for="item in results" :key="item.id" class="ws-card" :class="{expanded:detailOpen[item.id]}">
          <div class="ws-cover">
            <img v-if="item.previewUrl" :src="item.previewUrl" :alt="item.title" loading="lazy" decoding="async">
            <Store v-else/>
            <span class="ws-kind">{{kindLabels[item.kind]||item.kind}}</span>
            <span v-if="item.downloaded" class="ws-owned"><CircleCheck/>已下载</span>
          </div>
          <div class="ws-card-body">
            <b class="ws-card-title" :title="item.title">{{item.title}}</b>
            <div class="ws-card-meta">
              <span>{{fmtCount(item.subscriptions)}} 订阅</span>
              <span v-if="item.fileSize">{{fmtSize(item.fileSize)}}</span>
            </div>
            <div v-if="item.tags?.length" class="ws-tags">
              <span v-for="tag in item.tags.slice(0,4)" :key="tag">{{tag}}</span>
            </div>
            <div class="ws-card-actions">
              <button v-if="activeTask(item.id)" type="button" class="ws-btn small primary" disabled>
                <LoaderCircle class="ws-spin"/>{{taskPercent(item.id)}}%
              </button>
              <button v-else type="button" class="ws-btn small primary" :disabled="tool.installing" @click="downloadItem(item)">
                <Download/>{{item.downloaded?'重新下载':'下载'}}
              </button>
              <button type="button" class="ws-btn small ghost" :aria-expanded="!!detailOpen[item.id]" @click="toggleDetail(item)">
                {{detailOpen[item.id]?'收起':'详情'}}
              </button>
            </div>
            <div v-if="detailOpen[item.id]" class="ws-detail">
              <p v-if="detailLoading[item.id]"><LoaderCircle class="ws-spin"/>正在读取详情…</p>
              <p v-else>{{descriptionOf(item)||'该作品没有填写简介。'}}</p>
              <small v-if="item.creator">作者 ID：{{item.creator}} · 作品 ID：{{item.id}}</small>
            </div>
          </div>
        </article>
      </div>
      <div v-if="hasMore" class="ws-more">
        <button type="button" class="ws-btn" :disabled="searching" @click="loadMore">
          <LoaderCircle v-if="searching" class="ws-spin"/><ChevronDown v-else/>加载更多
        </button>
      </div>
    </div>

    <section class="ws-downloads">
      <header class="ws-downloads-head">
        <div class="ws-downloads-title">
          <span class="ws-section-icon"><Download/></span>
          <div>
            <h3>下载管理 <span v-if="tasks.length" class="ws-badge">{{tasks.length}}</span><span v-if="activeTasks.length" class="ws-badge active">{{activeTasks.length}} 进行中</span></h3>
            <p>下载完成后会自动安装并出现在上方 Wallpaper Engine 壁纸列表中。</p>
          </div>
        </div>
        <button v-if="hasFinished" type="button" class="ws-btn small ghost" @click="clearFinished">清除已完成记录</button>
      </header>
      <p v-if="!tasks.length" class="ws-empty">还没有下载任务。搜索创意工坊并点击「下载」开始。</p>
      <div v-else class="ws-task-list">
        <div v-for="task in tasks" :key="task.id" class="ws-task" :class="task.status">
          <div class="ws-task-top">
            <b :title="task.title">{{task.title}}</b>
            <span v-if="isActive(task.status)" class="ws-task-percent">{{Math.round(task.progress)}}%</span>
            <span class="ws-task-status">{{statusLabels[task.status]||task.status}}</span>
          </div>
          <div v-if="isActive(task.status)||task.status==='done'" class="ws-progress"><i :style="{width:`${clampPercent(task.progress)}%`}"/></div>
          <p class="ws-task-msg">{{task.error||task.message}}</p>
          <form v-if="task.guard" class="ws-guard" @submit.prevent="submitGuard(task)">
            <span>{{task.guard}}</span>
            <input v-model="guardCodes[task.id]" type="text" inputmode="numeric" autocomplete="one-time-code" placeholder="输入 Steam Guard 验证码" aria-label="Steam Guard 验证码">
            <button type="submit" class="ws-btn small primary">提交</button>
          </form>
          <div class="ws-task-actions">
            <button v-if="isActive(task.status)" type="button" class="ws-btn small ghost" @click="cancelTask(task)"><X/>取消</button>
            <button v-if="task.status==='failed'||task.status==='canceled'" type="button" class="ws-btn small" @click="retryTask(task)"><RotateCcw/>重试</button>
            <button v-if="task.status==='done'" type="button" class="ws-btn small ghost danger" @click="removeTask(task,true)"><Trash2/>删除壁纸文件</button>
            <button v-if="!isActive(task.status)" type="button" class="ws-btn small ghost" @click="removeTask(task,false)">移除记录</button>
          </div>
        </div>
      </div>
    </section>
  </section>
</template>

<style scoped>
.ws-panel{--ws-line:var(--org-line,#ffffff1f);--ws-muted:var(--org-muted,#9aa0b4);--ws-accent:var(--org-accent,#8b9cff);--ws-tint:color-mix(in srgb,var(--ws-accent) 13%,transparent);--ws-card:var(--surface,#ffffff08);--ws-field:color-mix(in srgb,currentColor 4%,transparent);display:grid;gap:14px;min-width:0;padding:0;border:0;border-radius:0;background:none;box-shadow:none;backdrop-filter:none;color:inherit}
.ws-panel :deep(svg){width:15px;height:15px;flex:none}
.ws-panel p{margin:0;opacity:1}
.ws-panel small{display:block;margin-top:0;font-size:inherit;font-weight:400;line-height:inherit;white-space:normal;overflow:visible;text-overflow:clip;opacity:1}
.ws-panel h3{display:block;margin:0;font-size:inherit;font-weight:600}
.ws-panel input{margin:0;width:auto}
.ws-panel form{margin:0}
.ws-panel pre{overflow-wrap:normal}
.ws-hero{display:grid;gap:14px;height:auto;min-height:0;align-items:stretch;padding:16px;border:1px solid var(--ws-line);border-radius:16px;background:linear-gradient(135deg,color-mix(in srgb,var(--ws-accent) 10%,transparent),transparent 58%),var(--ws-card);min-width:0}
.ws-hero-copy{display:grid;gap:5px;min-width:0}
.ws-eyebrow{display:inline-flex;align-items:center;gap:6px;color:var(--ws-accent);font-size:11px;font-weight:600;letter-spacing:.02em}
.ws-hero h3{margin:0;font-size:16px;font-weight:600}
.ws-hero-copy p{max-width:680px;color:var(--ws-muted);font-size:12px;line-height:1.6}
.ws-status-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px}
.ws-status-card{position:relative;display:flex;align-items:center;gap:10px;min-width:0;padding:10px 11px;border:1px solid var(--ws-line);border-radius:12px;background:color-mix(in srgb,currentColor 3%,transparent);color:inherit;text-align:left}
.ws-panel .ws-account-trigger{width:100%;height:auto;min-height:0;padding:10px 11px;border-radius:12px;background:color-mix(in srgb,currentColor 3%,transparent);color:inherit;font-size:12px;white-space:normal;text-align:left;cursor:pointer;transition:border-color .15s,background .15s}
.ws-panel .ws-account-trigger:hover,.ws-panel .ws-account-trigger.open{border-color:color-mix(in srgb,var(--ws-accent) 38%,transparent);background:color-mix(in srgb,var(--ws-accent) 5%,transparent)}
.ws-status-icon{display:grid;place-items:center;flex:none;width:32px;height:32px;border-radius:9px;background:color-mix(in srgb,currentColor 7%,transparent);color:var(--ws-muted)}
.ws-status-card.ok .ws-status-icon{background:color-mix(in srgb,#4ade80 16%,transparent);color:#4ade80}
.ws-status-card.err .ws-status-icon{background:color-mix(in srgb,#f87171 16%,transparent);color:#f87171}
.ws-status-copy{display:grid;gap:1px;min-width:0;flex:1}
.ws-status-copy b{font-size:12.5px;font-weight:600}
.ws-status-copy small{overflow:hidden;color:var(--ws-muted);font-size:11px;line-height:1.45;text-overflow:ellipsis;white-space:nowrap}
.ws-chev{color:var(--ws-muted);transition:transform .18s}
.ws-chev.open{transform:rotate(180deg)}
.ws-tool-progress{position:absolute;left:11px;right:11px;bottom:5px;height:3px;border-radius:999px;background:color-mix(in srgb,currentColor 10%,transparent);overflow:hidden}
.ws-tool-progress i{display:block;height:100%;border-radius:inherit;background:var(--ws-accent);transition:width .25s ease}
.ws-panel .ws-btn{display:inline-flex;align-items:center;justify-content:center;gap:6px;height:34px;min-height:0;padding:0 12px;border:1px solid var(--ws-line);border-radius:9px;background:var(--ws-field);color:inherit;font-size:12px;font-weight:600;line-height:1;white-space:nowrap;cursor:pointer;transition:border-color .15s,background .15s,color .15s}
.ws-panel .ws-btn:hover:not(:disabled){border-color:color-mix(in srgb,var(--ws-accent) 50%,transparent);color:var(--ws-accent)}
.ws-panel .ws-btn:disabled{opacity:.55;cursor:default}
.ws-panel .ws-btn.primary{border-color:color-mix(in srgb,var(--ws-accent) 55%,transparent);background:color-mix(in srgb,var(--ws-accent) 18%,transparent);color:var(--ws-accent)}
.ws-panel .ws-btn.ghost{background:transparent}
.ws-panel .ws-btn.danger:hover:not(:disabled){border-color:#f87171;color:#f87171}
.ws-panel .ws-btn.small{height:29px;padding:0 9px;border-radius:8px;font-size:11.5px}
.ws-panel .ws-btn :deep(svg){width:14px;height:14px}
.ws-panel .ws-btn.small :deep(svg){width:13px;height:13px}
.ws-panel .ws-icon-btn{display:grid;place-items:center;flex:none;width:32px;height:32px;min-height:0;padding:0;border:1px solid var(--ws-line);border-radius:9px;background:transparent;color:var(--ws-muted);cursor:pointer;transition:border-color .15s,color .15s}
.ws-panel .ws-icon-btn:hover{color:var(--ws-accent);border-color:color-mix(in srgb,var(--ws-accent) 42%,transparent)}
.ws-panel .ws-x{display:grid;place-items:center;flex:none;margin-left:auto;width:24px;height:24px;min-height:0;padding:0;border:0;border-radius:6px;background:transparent;color:inherit;cursor:pointer}
.ws-panel .ws-x:hover{background:color-mix(in srgb,currentColor 12%,transparent)}
.ws-banner{display:flex;align-items:center;gap:8px;padding:9px 11px;border-radius:10px;font-size:12px;line-height:1.45}
.ws-banner.error{background:#f8717117;border:1px solid #f8717144;color:#fca5a5}
.ws-banner.ok{background:#4ade8017;border:1px solid #4ade8044;color:#86efac}
.ws-login{display:grid;gap:12px;padding:14px;border:1px solid var(--ws-line);border-radius:14px;background:var(--ws-card);min-width:0}
.ws-login-head{display:grid;gap:4px}
.ws-login-title{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
.ws-login-title b{font-size:13px;font-weight:600}
.ws-login-head p{color:var(--ws-muted);font-size:11.5px;line-height:1.55}
.ws-pill{display:inline-flex;align-items:center;gap:4px;padding:2px 8px;border:1px solid var(--ws-line);border-radius:999px;font-size:10.5px;color:var(--ws-muted)}
.ws-pill.ok{border-color:#4ade8055;color:#4ade80}
.ws-pill.muted{opacity:.75}
.ws-pill :deep(svg){width:11px;height:11px}
.ws-cred-form{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:9px;align-items:end}
.ws-field{display:grid;gap:4px;min-width:0}
.ws-field span{color:var(--ws-muted);font-size:11px;font-weight:500}
.ws-field input{width:100%;height:36px;min-width:0;padding:0 10px;border:1px solid var(--ws-line);border-radius:9px;background:var(--ws-field);color:inherit;font-size:12px;outline:none;transition:border-color .15s}
.ws-field input:focus{border-color:var(--ws-accent)}
.ws-cred-actions{grid-column:1/-1;display:flex;align-items:center;gap:7px;flex-wrap:wrap}
.ws-qr-box{display:grid;gap:9px;justify-items:start;padding:12px;border:1px solid var(--ws-line);border-radius:12px;background:color-mix(in srgb,currentColor 3%,transparent);min-width:0}
.ws-qr-head{display:flex;align-items:center;gap:8px;flex-wrap:wrap;width:100%;font-size:12px}
.ws-qr-head b{font-size:12.5px;font-weight:600}
.ws-qr-head span{color:var(--ws-muted);font-size:11.5px}
.ws-qr-head .ws-btn{margin-left:auto}
.ws-qr{margin:0;padding:10px;max-width:100%;overflow:auto;overflow-wrap:normal;border-radius:8px;background:#fff;color:#000;font-family:Consolas,'Cascadia Mono','Courier New',monospace;font-size:8px;line-height:1;letter-spacing:0;white-space:pre;justify-self:start}
.ws-qr-wait{display:flex;align-items:center;gap:6px;font-size:12px;color:var(--ws-muted)}
.ws-active-strip{display:grid;gap:9px;padding:11px 12px;border:1px solid color-mix(in srgb,var(--ws-accent) 34%,transparent);border-radius:13px;background:color-mix(in srgb,var(--ws-accent) 7%,transparent);min-width:0}
.ws-active-strip-head{display:flex;align-items:center;gap:7px;flex-wrap:wrap;color:var(--ws-accent);font-size:12px}
.ws-active-strip-head b{font-weight:600}
.ws-active-strip-head span{color:var(--ws-muted);font-size:11px}
.ws-active-list{display:grid;gap:7px}
.ws-active-item{display:grid;grid-template-columns:minmax(0,1fr) minmax(80px,160px) auto;align-items:center;gap:9px;font-size:11.5px;color:inherit;min-width:0}
.ws-active-item>span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.ws-active-item small{color:var(--ws-muted);font-size:11px;white-space:nowrap;font-variant-numeric:tabular-nums}
.ws-search{display:grid;gap:10px;min-width:0}
.ws-search-form{display:grid;grid-template-columns:minmax(0,1fr) auto;align-items:stretch;gap:8px;margin:0}
.ws-search-input{display:flex;align-items:center;gap:8px;min-width:0;height:40px;padding:0 12px;border:1px solid var(--ws-line);border-radius:11px;background:var(--ws-field);transition:border-color .15s,box-shadow .15s}
.ws-search-input:focus-within{border-color:var(--ws-accent);box-shadow:0 0 0 3px color-mix(in srgb,var(--ws-accent) 12%,transparent)}
.ws-search-input svg{color:var(--ws-muted)}
.ws-search-input input{flex:1;width:100%;height:100%;min-width:0;padding:0;border:0;background:transparent;color:inherit;font-size:12.5px;outline:none}
.ws-panel .ws-search-submit{height:40px;padding:0 16px;border-radius:11px;font-size:12.5px}
.ws-filters{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
.ws-select{position:relative;display:inline-flex;align-items:center;min-width:0}
.ws-select select{appearance:none;height:34px;min-width:116px;padding:0 30px 0 11px;border:1px solid var(--ws-line);border-radius:9px;background:var(--ws-field);color:inherit;font-size:11.5px;outline:none;cursor:pointer;transition:border-color .15s}
.ws-select select:hover{border-color:color-mix(in srgb,var(--ws-accent) 38%,transparent)}
.ws-select select:focus-visible{border-color:var(--ws-accent)}
.ws-select :deep(svg){position:absolute;right:9px;top:50%;transform:translateY(-50%);width:13px;height:13px;color:var(--ws-muted);pointer-events:none}
.ws-result-meta{display:flex;align-items:center;gap:10px;flex-wrap:wrap;min-height:18px;font-size:11.5px;color:var(--ws-muted)}
.ws-degraded{display:inline-flex;align-items:center;gap:4px;color:#fbbf24}
.ws-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(198px,1fr));gap:12px}
.ws-card{display:flex;flex-direction:column;min-width:0;border:1px solid var(--ws-line);border-radius:14px;background:var(--ws-card);overflow:hidden;transition:border-color .15s,transform .15s,box-shadow .15s}
.ws-card:hover{border-color:color-mix(in srgb,var(--ws-accent) 32%,var(--ws-line));transform:translateY(-1px);box-shadow:0 14px 30px -24px #000}
.ws-cover{position:relative;display:grid;place-items:center;aspect-ratio:16/10;background:linear-gradient(135deg,#171a2b,#0c0d17);overflow:hidden}
.ws-cover img{display:block;width:100%;height:100%;object-fit:cover;transition:transform .3s ease}
.ws-card:hover .ws-cover img{transform:scale(1.04)}
.ws-cover>svg{color:#ffffff30}
.ws-kind,.ws-owned{position:absolute;top:8px;display:inline-flex;align-items:center;gap:3px;padding:2px 7px;border-radius:999px;background:#0c0d17cc;font-size:10px;line-height:1.6;backdrop-filter:blur(4px)}
.ws-kind{left:8px;color:#fff}
.ws-owned{right:8px;color:#86efac}
.ws-owned :deep(svg){width:11px;height:11px}
.ws-card-body{display:grid;align-content:start;gap:6px;flex:1;min-width:0;padding:10px}
.ws-card-title{min-height:2.8em;font-size:12.5px;font-weight:600;line-height:1.4;overflow:hidden;text-overflow:ellipsis;display:-webkit-box;-webkit-line-clamp:2;-webkit-box-orient:vertical}
.ws-card-meta{display:flex;gap:8px;flex-wrap:wrap;font-size:11px;color:var(--ws-muted)}
.ws-tags{display:flex;gap:4px;flex-wrap:wrap;min-height:18px}
.ws-tags span{padding:1px 6px;border-radius:6px;background:color-mix(in srgb,currentColor 6%,transparent);font-size:10px;color:var(--ws-muted)}
.ws-card-actions{display:flex;gap:6px;margin-top:2px}
.ws-card-actions .ws-btn.primary{flex:1;min-width:0}
.ws-detail{display:grid;gap:5px;padding:8px 9px;border:1px solid var(--ws-line);border-radius:9px;background:color-mix(in srgb,currentColor 3%,transparent);font-size:11.5px;line-height:1.55;color:var(--ws-muted)}
.ws-detail p{max-height:150px;overflow:auto;white-space:pre-wrap;word-break:break-word}
.ws-detail p .ws-spin{display:inline-block;vertical-align:-2px;margin-right:4px}
.ws-detail small{font-size:10.5px;opacity:.8;word-break:break-all}
.ws-more{display:flex;justify-content:center;padding-top:2px}
.ws-skeletons{display:grid;grid-template-columns:repeat(auto-fill,minmax(198px,1fr));gap:12px}
.ws-skeleton{border:1px solid var(--ws-line);border-radius:14px;background:var(--ws-card);overflow:hidden}
.ws-skeleton i,.ws-skeleton b,.ws-skeleton span{display:block;background:color-mix(in srgb,currentColor 8%,transparent);animation:ws-pulse 1.4s ease-in-out infinite}
.ws-skeleton i{aspect-ratio:16/10}
.ws-skeleton>div{display:grid;gap:8px;padding:11px}
.ws-skeleton b{width:82%;height:14px;border-radius:6px}
.ws-skeleton span{width:55%;height:10px;border-radius:5px}
.ws-empty-state{display:grid;justify-items:center;gap:7px;padding:40px 18px;border:1px dashed var(--ws-line);border-radius:16px;background:var(--ws-card);text-align:center;color:var(--ws-muted)}
.ws-empty-icon{display:grid;place-items:center;width:44px;height:44px;margin-bottom:2px;border-radius:13px;background:var(--ws-tint);color:var(--ws-accent)}
.ws-empty-state b{color:inherit;font-size:14px}
.ws-empty-state p{max-width:360px;font-size:12px;line-height:1.55}
.ws-downloads{display:grid;gap:10px;min-width:0;padding:16px 0 0;border:0;border-top:1px solid var(--ws-line);border-radius:0;background:none;box-shadow:none;backdrop-filter:none}
.ws-downloads-head{display:flex;align-items:flex-start;justify-content:space-between;gap:12px;height:auto;padding:0;border-bottom:0;background:none;flex-wrap:wrap}
.ws-downloads-title{display:flex;align-items:center;gap:10px;min-width:0}
.ws-section-icon{display:grid;place-items:center;flex:none;width:34px;height:34px;border-radius:10px;background:var(--ws-tint);color:var(--ws-accent)}
.ws-downloads-title>div{display:grid;gap:2px;min-width:0}
.ws-downloads-title h3{display:flex;align-items:center;gap:7px;flex-wrap:wrap;margin:0;font-size:13.5px;font-weight:600}
.ws-downloads-title p{color:var(--ws-muted);font-size:11.5px;line-height:1.5}
.ws-badge{display:inline-grid;place-items:center;min-width:20px;height:18px;padding:0 6px;border-radius:999px;background:color-mix(in srgb,currentColor 8%,transparent);color:var(--ws-muted);font-size:10.5px;font-weight:600}
.ws-badge.active{background:var(--ws-tint);color:var(--ws-accent)}
.ws-empty{margin:0;padding:16px;border:1px dashed var(--ws-line);border-radius:12px;text-align:center;font-size:12px;color:var(--ws-muted)}
.ws-task-list{display:grid;grid-template-columns:repeat(auto-fill,minmax(300px,1fr));gap:10px}
.ws-task{display:grid;gap:8px;padding:11px 12px;border:1px solid var(--ws-line);border-radius:12px;background:var(--ws-card);min-width:0}
.ws-task.done{border-color:#4ade8044}
.ws-task.failed{border-color:#f8717144}
.ws-task-top{display:flex;align-items:center;gap:8px;min-width:0}
.ws-task-top b{flex:1;min-width:0;font-size:12.5px;font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.ws-task-status{flex:none;padding:1px 7px;border-radius:999px;background:color-mix(in srgb,currentColor 7%,transparent);font-size:10.5px;color:var(--ws-muted)}
.ws-task.done .ws-task-status{background:#4ade801a;color:#4ade80}
.ws-task.failed .ws-task-status{background:#f871711a;color:#f87171}
.ws-task-percent{flex:none;font-size:11px;color:var(--ws-accent);font-variant-numeric:tabular-nums}
.ws-progress{height:5px;border-radius:999px;background:color-mix(in srgb,currentColor 10%,transparent);overflow:hidden}
.ws-progress i{display:block;height:100%;border-radius:inherit;background:var(--ws-accent);transition:width .25s ease}
.ws-task.done .ws-progress i{background:#4ade80}
.ws-task-msg{font-size:11.5px;line-height:1.5;color:var(--ws-muted);word-break:break-word}
.ws-task.failed .ws-task-msg{color:#fca5a5}
.ws-guard{display:flex;align-items:center;gap:7px;flex-wrap:wrap;margin:0;padding:8px;border:1px solid #fbbf2433;border-radius:9px;background:#fbbf2412;font-size:11.5px;color:#fbbf24}
.ws-guard input{flex:1 1 150px;min-width:0;height:32px;padding:0 9px;border:1px solid var(--ws-line);border-radius:8px;background:var(--ws-field);color:inherit;font-size:12px;outline:none}
.ws-guard input:focus{border-color:var(--ws-accent)}
.ws-task-actions{display:flex;gap:6px;flex-wrap:wrap}
.ws-spin{animation:ws-spin 1s linear infinite}
@keyframes ws-spin{to{transform:rotate(360deg)}}
@keyframes ws-pulse{0%,100%{opacity:.55}50%{opacity:1}}
@media(max-width:760px){
  .ws-status-grid{grid-template-columns:1fr}
  .ws-grid,.ws-skeletons{grid-template-columns:repeat(auto-fill,minmax(170px,1fr))}
  .ws-task-list{grid-template-columns:1fr}
}
@media(max-width:560px){
  .ws-cred-form{grid-template-columns:1fr}
  .ws-search-form{grid-template-columns:1fr}
  .ws-panel .ws-search-submit{width:100%}
  .ws-grid,.ws-skeletons{grid-template-columns:repeat(auto-fill,minmax(148px,1fr))}
  .ws-active-item{grid-template-columns:minmax(0,1fr) auto}
  .ws-active-item .ws-progress{grid-column:1/-1}
  .ws-select{flex:1 1 130px}
  .ws-select select{width:100%}
}
</style>
