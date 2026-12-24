<script setup lang="ts">
import {computed,onBeforeUnmount,onMounted,reactive,ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {ChevronDown,CircleAlert,CircleCheck,Download,LoaderCircle,LogIn,LogOut,QrCode,RefreshCw,RotateCcw,Search,Trash2,Wrench,X} from 'lucide-vue-next'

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
const seenDone=new Set<string>()
let pollTimer=0,qrPolling=false,downloadsInitialized=false

const activeTasks=computed(()=>tasks.value.filter(t=>['queued','authenticating','downloading','installing'].includes(t.status)))
const canSearch=computed(()=>!searching.value)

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

async function loadTool(){
  try{const t=await invoke<ToolStatus>('workshop_tool_status');tool.value=t}
  catch(e){searchError.value=String(e)}
}
async function loadCredentials(){
  try{
    const status=await invoke<CredentialsStatus>('workshop_credentials_status')
    cred.value=status
    if(!credForm.username&&status.username)credForm.username=status.username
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
    <header class="ws-head">
      <div>
        <h3><Download :size="16"/>Steam 创意工坊</h3>
        <p>在线搜索 Wallpaper Engine 创意工坊作品，登录 Steam 后通过 DepotDownloader 下载到本地壁纸库。</p>
      </div>
      <div class="ws-tool" :class="{ready:tool.installed,error:!!tool.error}">
        <span class="ws-tool-state">
          <LoaderCircle v-if="tool.installing" :size="14" class="ws-spin"/>
          <CircleCheck v-else-if="tool.installed" :size="14"/>
          <CircleAlert v-else :size="14"/>
          {{tool.installing?`正在安装下载工具 ${Math.round(tool.progress*100)}%`:tool.installed?`下载工具已就绪${tool.version?` · ${tool.version}`:''}`:'尚未安装下载工具'}}
        </span>
        <button v-if="!tool.installed" type="button" class="ws-btn primary" :disabled="tool.installing||!tool.platformSupported" @click="installTool">
          <Wrench :size="14"/>{{tool.installing?'安装中…':'安装 DepotDownloader'}}
        </button>
        <button v-else type="button" class="ws-btn ghost" title="重新检测下载工具" aria-label="重新检测下载工具" @click="loadTool"><RefreshCw :size="14"/></button>
      </div>
    </header>

    <div v-if="tool.error" class="ws-banner error" role="alert"><CircleAlert :size="15"/>{{tool.error}}</div>
    <div v-if="actionError" class="ws-banner error" role="alert"><CircleAlert :size="15"/>{{actionError}}<button type="button" class="ws-x" aria-label="关闭提示" @click="actionError=''"><X :size="14"/></button></div>
    <div v-if="notice" class="ws-banner ok" role="status"><CircleCheck :size="15"/>{{notice}}</div>

    <div class="ws-login">
      <div class="ws-login-status">
        <div class="ws-login-title">
          <b>Steam 登录</b>
          <span v-if="cred.hasToken" class="ws-pill ok"><CircleCheck :size="12"/>已保存登录令牌</span>
          <span v-else-if="cred.configured" class="ws-pill"><LogIn :size="12"/>{{cred.username?'已配置账号':'已配置'}}</span>
          <span v-else class="ws-pill muted">未登录</span>
        </div>
        <p>下载创意工坊需要拥有 Wallpaper Engine 的 Steam 账号。可保存账号密码（经 Windows DPAPI 加密），或使用 Steam 手机应用扫码登录。</p>
      </div>
      <div class="ws-cred-form">
        <input v-model="credForm.username" type="text" autocomplete="username" placeholder="Steam 账号名" aria-label="Steam 账号名">
        <input v-model="credForm.password" type="password" autocomplete="current-password" :placeholder="cred.passwordSaved?'已保存密码（留空则不变）':'Steam 密码（可选）'" aria-label="Steam 密码">
        <button type="button" class="ws-btn primary" @click="saveCredentials"><LogIn :size="14"/>保存</button>
        <button type="button" class="ws-btn" @click="startQr" :disabled="!tool.installed||qr.status==='pending'"><QrCode :size="14"/>{{qr.status==='pending'?'获取中…':'扫码登录'}}</button>
        <button v-if="cred.configured" type="button" class="ws-btn ghost" title="清除已保存的账号、密码与登录令牌" @click="clearCredentials"><LogOut :size="14"/>清除登录</button>
      </div>
      <div v-if="qr.status==='pending'||qr.status==='error'" class="ws-qr-box">
        <div class="ws-qr-head">
          <b>{{qr.statusText||'Steam 扫码登录'}}</b>
          <span v-if="qr.status==='pending'">请使用 Steam 手机应用扫码确认（约 75 秒内有效）</span>
          <button v-if="qr.status==='pending'" type="button" class="ws-btn ghost" @click="cancelQr"><X :size="14"/>取消</button>
        </div>
        <pre v-if="qr.status==='pending'&&qr.qrLines.length" class="ws-qr" aria-label="Steam 登录二维码">{{qr.qrLines.join('\n')}}</pre>
        <p v-else-if="qr.status==='pending'" class="ws-qr-wait"><LoaderCircle :size="14" class="ws-spin"/>正在生成二维码…</p>
        <p v-else-if="qr.error" class="ws-banner error"><CircleAlert :size="14"/>{{qr.error}}</p>
      </div>
    </div>

    <div class="ws-search">
      <form class="ws-search-row" @submit.prevent="submitSearch">
        <label class="ws-search-input">
          <Search :size="15"/>
          <input v-model="query" type="search" placeholder="搜索创意工坊壁纸名称、作者或关键词…" aria-label="搜索创意工坊">
        </label>
        <select v-model="kind" aria-label="作品类型" @change="submitSearch">
          <option v-for="[value,label] in kindOptions" :key="value" :value="value">{{label}}</option>
        </select>
        <select v-model="sort" aria-label="排序方式" @change="submitSearch">
          <option v-for="[value,label] in sortOptions" :key="value" :value="value">{{label}}</option>
        </select>
        <select v-model.number="days" aria-label="发布时间" @change="submitSearch">
          <option :value="0">不限时间</option>
          <option :value="7">最近 7 天</option>
          <option :value="30">最近 30 天</option>
          <option :value="90">最近 90 天</option>
        </select>
        <button type="submit" class="ws-btn primary" :disabled="!canSearch">
          <LoaderCircle v-if="searching" :size="14" class="ws-spin"/><Search v-else :size="14"/>{{searching?'搜索中…':'搜索'}}
        </button>
      </form>
      <div v-if="searched" class="ws-result-meta">
        <span v-if="total">共约 {{fmtCount(total)}} 个结果 · 当前显示 {{results.length}} 个</span>
        <span v-else>没有找到匹配的创意工坊壁纸</span>
        <span v-if="degraded" class="ws-degraded"><CircleAlert :size="12"/>详情接口暂时不可用，仅显示基础信息</span>
      </div>
      <div v-if="searchError" class="ws-banner error" role="alert"><CircleAlert :size="15"/>{{searchError}}</div>
      <div v-if="results.length" class="ws-grid">
        <article v-for="item in results" :key="item.id" class="ws-card">
          <div class="ws-cover">
            <img v-if="item.previewUrl" :src="item.previewUrl" :alt="item.title" loading="lazy" decoding="async">
            <span class="ws-kind">{{kindLabels[item.kind]||item.kind}}</span>
            <span v-if="item.downloaded" class="ws-owned"><CircleCheck :size="11"/>已下载</span>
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
              <button v-if="activeTask(item.id)" type="button" class="ws-btn small" disabled>
                <LoaderCircle :size="13" class="ws-spin"/>{{taskPercent(item.id)}}%
              </button>
              <button v-else type="button" class="ws-btn small primary" :disabled="tool.installing" @click="downloadItem(item)">
                <Download :size="13"/>{{item.downloaded?'重新下载':'下载'}}
              </button>
              <button type="button" class="ws-btn small ghost" @click="toggleDetail(item)">
                {{detailOpen[item.id]?'收起':'详情'}}
              </button>
            </div>
            <div v-if="detailOpen[item.id]" class="ws-detail">
              <p v-if="detailLoading[item.id]"><LoaderCircle :size="13" class="ws-spin"/>正在读取详情…</p>
              <p v-else>{{descriptionOf(item)||'该作品没有填写简介。'}}</p>
              <small v-if="item.creator">作者 ID：{{item.creator}} · 作品 ID：{{item.id}}</small>
            </div>
          </div>
        </article>
      </div>
      <div v-if="hasMore" class="ws-more">
        <button type="button" class="ws-btn" :disabled="searching" @click="loadMore">
          <LoaderCircle v-if="searching" :size="14" class="ws-spin"/><ChevronDown v-else :size="14"/>加载更多
        </button>
      </div>
    </div>

    <div class="ws-downloads">
      <header class="ws-subhead">
        <div>
          <b>下载管理</b>
          <span v-if="activeTasks.length">正在处理 {{activeTasks.length}} 个任务（最多同时 {{maxConcurrent}} 个）</span>
          <span v-else>下载完成后会自动安装并出现在上方 Wallpaper Engine 壁纸列表中</span>
        </div>
        <button v-if="tasks.some(t=>!isActive(t.status))" type="button" class="ws-btn small ghost" @click="clearFinished">清除已完成记录</button>
      </header>
      <p v-if="!tasks.length" class="ws-empty">还没有下载任务。搜索创意工坊并点击「下载」开始。</p>
      <div v-else class="ws-task-list">
        <div v-for="task in tasks" :key="task.id" class="ws-task" :class="task.status">
          <div class="ws-task-top">
            <b :title="task.title">{{task.title}}</b>
            <span class="ws-task-status">{{statusLabels[task.status]||task.status}}</span>
          </div>
          <div class="ws-progress"><i :style="{width:`${Math.max(0,Math.min(100,task.progress))}%`}"/></div>
          <p class="ws-task-msg">{{task.error||task.message}}</p>
          <form v-if="task.guard" class="ws-guard" @submit.prevent="submitGuard(task)">
            <span>{{task.guard}}</span>
            <input v-model="guardCodes[task.id]" type="text" inputmode="numeric" autocomplete="one-time-code" placeholder="输入 Steam Guard 验证码" aria-label="Steam Guard 验证码">
            <button type="submit" class="ws-btn small primary">提交</button>
          </form>
          <div class="ws-task-actions">
            <button v-if="isActive(task.status)" type="button" class="ws-btn small ghost" @click="cancelTask(task)"><X :size="13"/>取消</button>
            <button v-if="task.status==='failed'||task.status==='canceled'" type="button" class="ws-btn small" @click="retryTask(task)"><RotateCcw :size="13"/>重试</button>
            <button v-if="task.status==='done'" type="button" class="ws-btn small ghost danger" @click="removeTask(task,true)"><Trash2 :size="13"/>删除壁纸文件</button>
            <button v-if="!isActive(task.status)" type="button" class="ws-btn small ghost" @click="removeTask(task,false)">移除记录</button>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.ws-panel{padding:16px;border:1px solid var(--org-line,#ffffff1f);border-radius:16px;background:var(--surface,#ffffff08);display:grid;gap:14px;min-width:0}
.ws-head{display:flex;align-items:flex-start;justify-content:space-between;gap:14px;flex-wrap:wrap}
.ws-head h3{margin:0 0 5px;display:flex;align-items:center;gap:7px;font-size:15px}
.ws-head p,.ws-login p,.ws-subhead span{margin:0;color:var(--org-muted,#9aa0b4);font-size:12px;line-height:1.55}
.ws-tool{display:flex;align-items:center;gap:8px;flex-wrap:wrap}
.ws-tool-state{display:inline-flex;align-items:center;gap:6px;font-size:12px;color:var(--org-muted,#9aa0b4)}
.ws-tool.ready .ws-tool-state{color:#4ade80}
.ws-tool.error .ws-tool-state{color:#f87171}
.ws-btn{display:inline-flex;align-items:center;justify-content:center;gap:6px;height:34px;padding:0 12px;border:1px solid var(--org-line,#ffffff24);border-radius:9px;background:var(--surface,#ffffff0d);color:inherit;font-size:12px;font-weight:600;cursor:pointer;white-space:nowrap}
.ws-btn:hover:not(:disabled){border-color:var(--org-accent,#8b9cff);color:var(--org-accent,#8b9cff)}
.ws-btn:disabled{opacity:.55;cursor:default}
.ws-btn.primary{border-color:color-mix(in srgb,var(--org-accent,#8b9cff) 55%,transparent);background:color-mix(in srgb,var(--org-accent,#8b9cff) 20%,transparent);color:var(--org-accent,#8b9cff)}
.ws-btn.ghost{background:transparent}
.ws-btn.danger:hover:not(:disabled){border-color:#f87171;color:#f87171}
.ws-btn.small{height:29px;padding:0 9px;font-size:11.5px;border-radius:8px}
.ws-x{margin-left:auto;display:grid;place-items:center;border:0;background:transparent;color:inherit;cursor:pointer;padding:2px}
.ws-banner{display:flex;align-items:center;gap:7px;padding:8px 10px;border-radius:9px;font-size:12px;line-height:1.45}
.ws-banner.error{background:#f8717117;border:1px solid #f8717144;color:#fca5a5}
.ws-banner.ok{background:#4ade8017;border:1px solid #4ade8044;color:#86efac}
.ws-login{padding:12px;border:1px solid var(--org-line,#ffffff1a);border-radius:12px;background:var(--field,#ffffff05);display:grid;gap:10px}
.ws-login-title{display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin-bottom:4px}
.ws-login-title b{font-size:13px}
.ws-pill{display:inline-flex;align-items:center;gap:4px;padding:2px 8px;border:1px solid var(--org-line,#ffffff24);border-radius:999px;font-size:10.5px;color:var(--org-muted,#9aa0b4)}
.ws-pill.ok{border-color:#4ade8055;color:#4ade80}
.ws-pill.muted{opacity:.75}
.ws-cred-form{display:flex;gap:7px;flex-wrap:wrap;align-items:center}
.ws-cred-form input,.ws-search-row select,.ws-search-input input,.ws-guard input{height:34px;padding:0 10px;border:1px solid var(--org-line,#ffffff24);border-radius:9px;background:var(--field,#ffffff0a);color:inherit;font-size:12px;outline:none;min-width:0}
.ws-cred-form input{width:150px}
.ws-cred-form input:focus,.ws-search-input input:focus,.ws-search-row select:focus,.ws-guard input:focus{border-color:var(--org-accent,#8b9cff)}
.ws-qr-box{padding:10px;border:1px solid var(--org-line,#ffffff1f);border-radius:10px;background:#ffffff05;display:grid;gap:8px}
.ws-qr-head{display:flex;align-items:center;gap:8px;flex-wrap:wrap;font-size:12px}
.ws-qr-head span{color:var(--org-muted,#9aa0b4)}
.ws-qr{margin:0;padding:10px;max-width:100%;overflow:auto;border-radius:8px;background:#fff;color:#000;font-family:Consolas,'Cascadia Mono','Courier New',monospace;font-size:8px;line-height:1;letter-spacing:0;white-space:pre;justify-self:start}
.ws-qr-wait{display:flex;align-items:center;gap:6px;margin:0;font-size:12px;color:var(--org-muted,#9aa0b4)}
.ws-search{display:grid;gap:10px;min-width:0}
.ws-search-row{display:flex;gap:7px;flex-wrap:wrap;align-items:center}
.ws-search-input{flex:1 1 190px;display:flex;align-items:center;gap:6px;min-width:150px;height:34px;padding:0 10px;border:1px solid var(--org-line,#ffffff24);border-radius:9px;background:var(--field,#ffffff0a)}
.ws-search-input svg{flex:none;color:var(--org-muted,#9aa0b4)}
.ws-search-input input{flex:1;width:100%;height:100%;padding:0;border:0;background:transparent}
.ws-result-meta{display:flex;align-items:center;gap:10px;flex-wrap:wrap;font-size:11.5px;color:var(--org-muted,#9aa0b4)}
.ws-degraded{display:inline-flex;align-items:center;gap:4px;color:#fbbf24}
.ws-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(178px,1fr));gap:10px}
.ws-card{display:flex;flex-direction:column;min-width:0;border:1px solid var(--org-line,#ffffff1a);border-radius:12px;background:var(--field,#ffffff05);overflow:hidden}
.ws-cover{position:relative;aspect-ratio:16/10;background:#0c0d17;overflow:hidden}
.ws-cover img{width:100%;height:100%;object-fit:cover;display:block}
.ws-kind,.ws-owned{position:absolute;top:7px;padding:1px 7px;border-radius:999px;background:#0c0d17d9;color:#fff;font-size:10px;line-height:1.6}
.ws-kind{left:7px}
.ws-owned{right:7px;color:#86efac}
.ws-card-body{padding:9px;display:grid;gap:6px;min-width:0}
.ws-card-title{font-size:12.5px;line-height:1.35;overflow:hidden;text-overflow:ellipsis;display:-webkit-box;-webkit-line-clamp:2;-webkit-box-orient:vertical}
.ws-card-meta{display:flex;gap:8px;flex-wrap:wrap;font-size:11px;color:var(--org-muted,#9aa0b4)}
.ws-tags{display:flex;gap:4px;flex-wrap:wrap}
.ws-tags span{padding:1px 6px;border-radius:6px;background:#ffffff0d;font-size:10px;color:var(--org-muted,#9aa0b4)}
.ws-card-actions{display:flex;gap:6px;flex-wrap:wrap;margin-top:2px}
.ws-detail{padding-top:7px;border-top:1px solid var(--org-line,#ffffff14);font-size:11.5px;line-height:1.5;color:var(--org-muted,#9aa0b4);display:grid;gap:6px}
.ws-detail p{margin:0;max-height:150px;overflow:auto;white-space:pre-wrap;word-break:break-word}
.ws-detail p .ws-spin{display:inline-block;vertical-align:-2px;margin-right:4px}
.ws-detail small{font-size:10.5px;opacity:.8}
.ws-more{display:flex;justify-content:center}
.ws-downloads{padding-top:14px;border-top:1px solid var(--org-line,#ffffff1a);display:grid;gap:9px}
.ws-subhead{display:flex;justify-content:space-between;align-items:flex-start;gap:10px;flex-wrap:wrap}
.ws-subhead>div{display:grid;gap:3px}
.ws-subhead b{font-size:13px}
.ws-empty{margin:0;padding:14px;border:1px dashed var(--org-line,#ffffff24);border-radius:10px;text-align:center;font-size:12px;color:var(--org-muted,#9aa0b4)}
.ws-task-list{display:grid;gap:8px}
.ws-task{padding:10px;border:1px solid var(--org-line,#ffffff1a);border-radius:10px;background:var(--field,#ffffff05);display:grid;gap:7px}
.ws-task.done{border-color:#4ade8044}
.ws-task.failed{border-color:#f8717144}
.ws-task-top{display:flex;align-items:center;justify-content:space-between;gap:8px}
.ws-task-top b{font-size:12.5px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.ws-task-status{flex:none;font-size:11px;color:var(--org-muted,#9aa0b4)}
.ws-task.done .ws-task-status{color:#4ade80}
.ws-task.failed .ws-task-status{color:#f87171}
.ws-progress{height:5px;border-radius:999px;background:#ffffff12;overflow:hidden}
.ws-progress i{display:block;height:100%;border-radius:inherit;background:var(--org-accent,#8b9cff);transition:width .25s ease}
.ws-task.done .ws-progress i{background:#4ade80}
.ws-task-msg{margin:0;font-size:11.5px;color:var(--org-muted,#9aa0b4);word-break:break-word}
.ws-task.failed .ws-task-msg{color:#fca5a5}
.ws-guard{display:flex;align-items:center;gap:7px;flex-wrap:wrap;font-size:11.5px;color:#fbbf24}
.ws-guard input{flex:1 1 160px}
.ws-task-actions{display:flex;gap:6px;flex-wrap:wrap}
.ws-spin{animation:ws-spin 1s linear infinite}
@keyframes ws-spin{to{transform:rotate(360deg)}}
@media(max-width:560px){.ws-grid{grid-template-columns:repeat(auto-fill,minmax(140px,1fr))}.ws-cred-form input{width:100%;flex:1 1 140px}}
</style>
