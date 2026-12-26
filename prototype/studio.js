const workshop=$('#workshop'),screenEl=$('#screen'),stage=$('#stage')
const cardsLayer=new URLSearchParams(location.search).get('layer')==='cards'
themes.push('霓虹粉','日珊瑚');colors.push('#ff82d3','#ff9186');layouts.push('磁贴','自由画布');styles.push('赛博霓虹','液态玻璃','极简墨色','机械仪表','未来 HUD')
const materialProfiles=[
 [48,30,22,22,20],[96,0,3,85,8],[96,14,30,14,16],[80,13,5,80,48],
 [27,23,32,52,32],[90,0,10,0,0],[97,0,13,38,45],[69,8,0,52,14]
]
const fields={
 opacity:['不透明度',0,100,'%'],blur:['背景模糊',0,48,'px'],radius:['圆角',0,42,'px'],border:['描边强度',0,100,'%'],shadow:['阴影浓度',0,80,'%'],
 dim:['壁纸压暗',0,80,'%'],size:['图标大小',22,56,'px'],scale:['组件缩放',70,125,'%'],stroke:['边框粗细',0,8,'px'],
 dockSize:['Dock 图标大小',22,72,'px'],dockOpacity:['Dock 不透明度',0,100,'%'],dockBlur:['Dock 模糊',0,48,'px'],dockBorder:['Dock 描边',0,100,'%'],dockShadow:['Dock 阴影',0,80,'%'],dockGap:['图标间距',0,24,'px'],dockRadius:['Dock 圆角',0,42,'px'],dockInset:['边缘距离',0,100,'px'],dockOffset:['沿边位置',0,100,'%'],
 trayDockSize:['托盘图标大小',10,72,'px'],trayDockOpacity:['托盘不透明度',0,100,'%'],trayDockBlur:['托盘模糊',0,48,'px'],trayDockRadius:['托盘圆角',0,36,'px'],trayDockBorder:['托盘描边',0,100,'%'],trayDockShadow:['托盘阴影',0,80,'%'],trayDockGap:['托盘图标间距',0,16,'px'],trayDockOffset:['托盘沿边位置',0,100,'%'],trayDockInset:['托盘边缘距离',0,80,'px'],
 wallpaperInterval:['切换时间',3,3600,'秒'],iconRadius:['图标圆角',0,50,'%'],iconInnerSize:['内层大小',50,100,'%'],iconInnerRadius:['内层圆角',0,50,'%'],iconArtRadius:['图片圆角',0,50,'%']
}
const dockDefaults={dock:0,dockDirection:0,dockLogo:0,dockSize:37,dockOpacity:48,dockBlur:20,dockBorder:30,dockShadow:20,dockGap:6,dockRadius:20,dockInset:16,dockOffset:50}
const trayDockDefaults={trayDockEdge:0,trayDockStyle:0,trayDockColor:'#b9a8ff',trayDockSize:36,trayDockOpacity:92,trayDockBlur:24,trayDockRadius:20,trayDockBorder:20,trayDockShadow:36,trayDockGap:4,trayDockOffset:100,trayDockInset:12,trayDockOrder:['panel','tray','music','clock','bell']}
const wallpaperDefaults={wallpapers:[],wallpaperMode:0,wallpaperInterval:12,wallpaperOrder:0,wallpaperFolder:'',wallpaperFolderId:'',wallpaperSource:'builtin',wallpaperSourceId:'',photoName:'',wallpaperScope:0,monitorWallpapers:{}}
const wallpaperFieldDefaults={wall:0,photo:'',photoName:'',wallpapers:[],wallpaperMode:0,wallpaperInterval:12,wallpaperOrder:0,wallpaperFolder:'',wallpaperFolderId:'',wallpaperSource:'builtin',wallpaperSourceId:'',photoFit:0,tint:0,dim:0,motion:0}
const wallpaperBundleKeys=Object.keys(wallpaperFieldDefaults)
let wallpaperLibrary={singles:[],folders:[]},wallpaperLibraryRequest=0
let engineLibrary={available:false,installDir:'',wallpapers:[],loading:false,error:''},engineLibraryRequest=0
let monitorList=[],monitorListRequest=0,wallpaperMonitor=''
function wallpaperFields(t){
 if(!t||typeof t!=='object')return {...wallpaperFieldDefaults,wallpapers:[]}
 const out={}
 for(const key of wallpaperBundleKeys){const value=t[key];out[key]=value===undefined?wallpaperFieldDefaults[key]:value}
 if(!Array.isArray(out.wallpapers))out.wallpapers=[]
 return out
}
function cloneWallpaperFields(t){
 const out=wallpaperFields(t)
 out.wallpapers=(out.wallpapers||[]).map(item=>({...item}))
 return out
}
function wallpaperOverride(t,key){
 if(!t||Number(t.wallpaperScope)!==1||!key||!t.monitorWallpapers||typeof t.monitorWallpapers!=='object')return null
 return t.monitorWallpapers[key]||null
}
function wallpaperBundleFor(t,key){return wallpaperOverride(t,key)||t}
function selectedWallpaperMonitor(){
 if(wallpaperMonitor)return wallpaperMonitor
 const preferred=monitorList.find(m=>m.primary)||monitorList[0]
 return preferred?.key||window.__xstarPrimaryMonitor||window.__xstarMonitorScope||''
}
function activeWallpaperBundle(t=draft){
 if(!t)return t
 if(Number(t.wallpaperScope)===1){
  const override=wallpaperOverride(t,selectedWallpaperMonitor())
  if(override)return override
 }
 return t
}
function themeWallpaperMonitorKey(t){
 if(draft&&Number(draft.wallpaperScope)===1)return selectedWallpaperMonitor()
 return window.__xstarMonitorScope||window.__xstarPrimaryMonitor||''
}
function refreshMonitorList(){
 const invoke=window.__TAURI_INTERNALS__?.invoke
 if(!invoke)return Promise.resolve(monitorList)
 const request=++monitorListRequest
 return Promise.resolve(invoke('display_list')).then(view=>{
  if(request!==monitorListRequest)return monitorList
  monitorList=(Array.isArray(view?.monitors)?view.monitors:[]).map(m=>({key:String(m?.key||''),name:String(m?.name||''),primary:!!m?.primary,width:Number(m?.width)||0,height:Number(m?.height)||0,scale:Number(m?.scale)||1})).filter(m=>m.key)
  const preferred=monitorList.find(m=>m.primary)||monitorList[0]
  if(preferred)window.__xstarPrimaryMonitor=preferred.key
  if(!monitorList.some(m=>m.key===wallpaperMonitor))wallpaperMonitor=preferred?.key||''
  if(typeof draft!=='undefined'&&draft){
   if(typeof tab!=='undefined'&&tab===1)draw();else theme()
  }else theme()
  return monitorList
 }).catch(()=>monitorList)
}
function refreshWallpaperLibrary(){
  const invoke=window.__TAURI_INTERNALS__?.invoke
  if(!invoke)return Promise.resolve(wallpaperLibrary)
  void refreshEngineLibrary()
  const request=++wallpaperLibraryRequest
  return Promise.resolve(invoke('wallpaper_library')).then(view=>{
    if(request!==wallpaperLibraryRequest)return wallpaperLibrary
    wallpaperLibrary={singles:Array.isArray(view?.singles)?view.singles:[],folders:Array.isArray(view?.folders)?view.folders:[]}
    if(typeof draft!=='undefined'&&draft)draw()
    return wallpaperLibrary
  }).catch(()=>wallpaperLibrary)
}
function refreshEngineLibrary(){
  const invoke=window.__TAURI_INTERNALS__?.invoke
  if(!invoke){engineLibrary={available:false,installDir:'',wallpapers:[],loading:false,error:''};return Promise.resolve(engineLibrary)}
  const request=++engineLibraryRequest
  engineLibrary={...engineLibrary,loading:true,error:''}
  if(typeof draft!=='undefined'&&draft)draw()
  return Promise.resolve(invoke('wallpaper_engine_scan')).then(view=>{
    if(request!==engineLibraryRequest)return engineLibrary
    engineLibrary={available:!!view?.available,installDir:view?.install_dir||'',wallpapers:Array.isArray(view?.wallpapers)?view.wallpapers:[],loading:false,error:view?.error||''}
    if(typeof draft!=='undefined'&&draft)draw()
    return engineLibrary
  }).catch(e=>{
    if(request===engineLibraryRequest){
      engineLibrary={...engineLibrary,loading:false,error:String(e)}
      if(typeof draft!=='undefined'&&draft)draw()
    }
    return engineLibrary
  })
}
let lastWeProgress=''
window.addEventListener('message',event=>{
  if(event.origin!=='http://wallpaper.localhost')return
  const data=event.data
  if(!data||typeof data!=='object')return
  if(data.type==='xstar-we-progress'){
    const loaded=Number(data.loaded)||0,total=Number(data.total)||0
    const mb=value=>(value/1048576).toFixed(1)
    const detail=total>0?`${Math.min(100,Math.round(loaded/total*100))}%（${mb(loaded)} / ${mb(total)} MB）`:`${mb(loaded)} MB`
    const text=`正在加载 Wallpaper Engine 场景… ${detail}`
    if(text!==lastWeProgress){lastWeProgress=text;toast(text)}
    return
  }
  if(data.type==='xstar-we-ready'){
    if(lastWeProgress&&document.body.classList.contains('editing'))toast('Wallpaper Engine 壁纸已加载')
    lastWeProgress=''
    return
  }
  if(data.type==='xstar-we-error'){
    lastWeProgress=''
    const detail=String(data.message||'').replace(/\s+/g,' ').slice(0,140)
    toast(detail?`Wallpaper Engine 壁纸加载失败：${detail}`:'Wallpaper Engine 壁纸加载失败，已切换到默认壁纸')
  }
})
function librarySingle(id){return (wallpaperLibrary.singles||[]).find(item=>item.id===id)}
function libraryFolder(id){return (wallpaperLibrary.folders||[]).find(folder=>folder.id===id)}
function engineBy(id){return (engineLibrary.wallpapers||[]).find(item=>item.id===id)}
function libraryEngine(id){
  const item=engineBy(id)
  if(!item)return null
  const slides=Array.isArray(item.slides)&&item.slides.length?item.slides:(item.kind==='image'?[item.src]:[])
  return {...item,slides}
}
function wallpaperSourceOf(t){
  if(['builtin','single','folder','engine','file','local'].includes(t.wallpaperSource))return t.wallpaperSource
  return t.photo?'local':Array.isArray(t.wallpapers)&&t.wallpapers.length?(t.wallpaperFolderId?'folder':'file'):'builtin'
}
function wallpaperSourceLabel(t){
  const source=wallpaperSourceOf(t)
  if(source==='single'){const item=librarySingle(t.wallpaperSourceId);return item?.name||'壁纸管理壁纸'}
  if(source==='folder'){const folder=libraryFolder(t.wallpaperSourceId);return folder?`${folder.name} · ${folder.items.length} 张`:(t.wallpaperFolder||'壁纸文件夹')}
  if(source==='engine'){const item=engineBy(t.wallpaperSourceId);return item?.title||t.wallpaperFolder||(Array.isArray(t.wallpapers)&&t.wallpapers[0]?.name)||'Wallpaper Engine 壁纸'}
  if(source==='local'||t.photo)return t.photoName||'单张本地图片'
  if(Array.isArray(t.wallpapers)&&t.wallpapers.length)return t.wallpaperFolder?`${t.wallpaperFolder} · ${t.wallpapers.length} 张`:`${t.wallpapers.length} 张图片`
  return wallNames[t.wall]||'内置壁纸'
}
function material(i){return Object.fromEntries(Object.keys(fields).slice(0,5).map((k,j)=>[k,materialProfiles[i][j]]))}
const initial=()=>[[50,14,100],[1,10,100],[1,91,100],[99,10,100],[99,91,100]]
function recipe(name,wall,color,style,layout=0,dock=0,font=0,icons=0){
 return {name,wall,color:colors[color],style,layout,dock,font,icons,...material(style),size:37,dim:0,motion:0,photo:'',photoFit:0,tint:0,positions:initial(),stroke:1,frames:{},...dockDefaults,...trayDockDefaults,...wallpaperDefaults,dockOpacity:material(style).opacity,dockBlur:material(style).blur,dockBorder:material(style).border,dockShadow:material(style).shadow,iconRadius:24,iconInnerSize:72,iconInnerRadius:50,iconArtRadius:0,iconBg:0,iconBgColor:'#ffffff'}
}
const sets=[recipe('星夜暮光',0,0,0),recipe('北境极光',1,2,4,1),recipe('霓虹脉冲',2,5,3,2,1,1),recipe('日落沙丘',3,3,2,0,2,2),recipe('深空轨道',4,1,7,1,0,1,1),recipe('青蓝潮汐',5,2,5,3,0,0,2)]
function migrate(t){if(!Array.isArray(t))return t;let [a,b,c]=t;return {...recipe(a+b+c?themes[a]+layouts[b]:sets[0].name,0,a,c,b),tint:a}}
s.theme=migrate(s.theme);s.saved=s.saved.map(migrate)
const widgets=['时钟','默认分组','应用分组','系统资源','AI 工作空间']
const photoModes=[
 ['填充','cover','等比铺满屏幕，超出边缘的部分会被裁掉。'],
 ['适应','contain','保留完整画面，空白区域使用深色背景。'],
 ['拉伸','fill','按屏幕宽高铺满，图片比例可能改变。'],
 ['居中','none','按导入后的尺寸居中显示，超出屏幕的部分会被裁掉。']
]
let tab=0,mine=false,selected=0,snap=true,undo=[],redo=[],before,drag,renaming=-1,wallpaperTimer=0,wallpaperTimerKey='',wallpaperIndex=0,wallSourceView=''
let wallLayer=null,wallLayerKey='',wallPending=null,wallPendingKey='',wallTransitionToken=0,wallCleanupTimer=0,wallAutoSwitch=false
const wallEffects=['fade','slide-left','slide-right','slide-up','slide-down','zoom-in','zoom-out','blur','iris','wipe-right','wipe-up','diagonal','split','flip','spin','flash','drift']
let wallLastEffect=''
function pickWallEffect(){
 const pool=wallEffects.filter(name=>name!==wallLastEffect)
 return wallLastEffect=pool[Math.floor(Math.random()*pool.length)]
}
const equal=(a,b)=>JSON.stringify(a)===JSON.stringify(b)
const clamp=(v,min,max)=>Math.min(max,Math.max(min,v))
function wallpaperKind(current){return current?(current.kind||'image'):'builtin'}
function engineRendererUrl(current,photoFit){
 const rendererFit=['cover','contain','stretch','contain'][photoFit??0]||'cover'
 if(current.kind==='web')return `http://wallpaper.localhost/wallpaper-engine/renderer.html?type=web&fit=${rendererFit}&muted=true&src=${encodeURIComponent(current.src)}`
 const base=String(current.src||'').replace(/\/[^/]*$/,'')
 const entry=current.entry?`&src=${encodeURIComponent(current.entry)}`:''
 return `http://wallpaper.localhost/wallpaper-engine/renderer.html?type=scene&fit=${rendererFit}&sceneFps=30&muted=true&mediaBase=${encodeURIComponent(base)}${entry}`
}
function applyWallpaper(wall,t,current){
 const kind=wallpaperKind(current)
 const key=current?`${kind}:${current.src||current.weId||''}`:`builtin:${t.wall}`
 const fit=current?photoModes[t.photoFit??1][1]:'cover'
 const existing=wallLayer&&wallLayer.isConnected?wallLayer:([...wall.children].filter(el=>el.id!=='motion'&&['IMG','CANVAS','VIDEO','IFRAME'].includes(el.tagName)).pop()||null)
 if(!wallLayer&&existing){
  if(existing.tagName==='CANVAS'&&!current&&existing===getWall(t.wall)){wallLayer=existing;wallLayerKey=key;existing.classList.add('wall-layer','is-current')}
  else if(kind==='image'&&existing.tagName==='IMG'&&current&&existing.getAttribute('src')===current.src){wallLayer=existing;wallLayerKey=key;existing.classList.add('wall-layer','is-current')}
  else if(existing.dataset.wallKey===key){wallLayer=existing;wallLayerKey=key;existing.classList.add('wall-layer','is-current')}
 }
 if(wallPending&&wallPendingKey===key){if(kind==='image'||kind==='video')wallPending.style.objectFit=fit;return}
 if(wallLayer&&wallLayerKey===key){if(kind==='image'||kind==='video')wallLayer.style.objectFit=fit;return}
 if(wallPending){wallPending.remove();wallPending=null;wallPendingKey=''}
 clearTimeout(wallCleanupTimer)
 if(existing&&!wallLayer)existing.classList.add('wall-layer')
 const next=current?(kind==='image'?new Image():kind==='video'?document.createElement('video'):document.createElement('iframe')):getWall(t.wall)
 const auto=wallAutoSwitch
 const token=++wallTransitionToken
 next.classList.add('wall-layer','is-pending')
 if(current){
  next.dataset.wallKey=key
  next.style.objectFit=fit
  if(kind==='image'){next.alt='';next.decoding='async';next.src=current.src}
  else if(kind==='video'&&next.tagName==='VIDEO'){
   next.muted=true;next.loop=true;next.playsInline=true;next.autoplay=true;next.preload='auto';next.setAttribute('aria-hidden','true');next.src=current.src
  }else if(next.tagName==='IFRAME'){
   next.setAttribute('aria-hidden','true');next.setAttribute('tabindex','-1');next.setAttribute('allow','autoplay');next.style.border='0';next.style.pointerEvents='none';next.src=engineRendererUrl(current,t.photoFit??0)
  }
 }
 const motion=wall.querySelector('#motion')
 wall.insertBefore(next,motion||null)
 wallPending=next;wallPendingKey=key
 const ready=()=>{
  if(token!==wallTransitionToken||wallPending!==next)return
  const previous=wallLayer&&wallLayer.isConnected?wallLayer:(existing&&existing.isConnected?existing:null)
  const reduce=window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
  wall.classList.toggle('wall-auto',auto)
  wall.dataset.transition=previous&&previous!==next?pickWallEffect():'fade'
  if(previous&&previous!==next){previous.classList.remove('is-current','is-entering');previous.classList.add('is-leaving');previous.style.zIndex='1'}
  next.classList.remove('is-pending');next.style.zIndex='2'
  void next.offsetWidth
  next.classList.add('is-current')
  if(!reduce)next.classList.add('is-entering')
  wallLayer=next;wallLayerKey=key;wallPending=null;wallPendingKey=''
  if(next.tagName==='VIDEO'){next.play?.().catch(()=>{})}
  const finish=()=>{
   if(wallLayer!==next)return
   wallCleanupTimer=0
   ;[...wall.children].forEach(el=>{if(el!==next&&el.id!=='motion')el.remove()})
   next.classList.remove('is-entering','is-leaving','is-pending');next.style.zIndex=''
   wall.classList.remove('wall-auto');delete wall.dataset.transition
  }
  if(reduce){finish();return}
  wallCleanupTimer=window.setTimeout(finish,auto?2800:1700)
 }
 if(current){
  const img=next
  let started=false
  const start=()=>{
   if(started)return;started=true
   const go=()=>requestAnimationFrame(ready)
   if(kind==='image'&&img.decode)img.decode().then(go).catch(go);else go()
  }
  if(kind==='image'){
   if(img.complete&&img.naturalWidth>0)start()
   else{
    img.addEventListener('load',start,{once:true})
    img.addEventListener('error',()=>{if(wallPending!==img)return;wallPending=null;wallPendingKey='';img.remove();wall.classList.remove('wall-auto')},{once:true})
   }
  }else if(kind==='video'){
   const timeout=window.setTimeout(start,1800)
   img.addEventListener('loadeddata',()=>{window.clearTimeout(timeout);start()},{once:true})
   img.addEventListener('error',()=>{window.clearTimeout(timeout);if(wallPending!==img)return;wallPending=null;wallPendingKey='';img.remove();wall.classList.remove('wall-auto')},{once:true})
   img.play?.().catch(()=>{})
  }else{
   let settled=false
   const finishOnce=()=>{if(settled)return;settled=true;start()}
   img.addEventListener('load',finishOnce,{once:true})
   img.addEventListener('error',finishOnce,{once:true})
   window.setTimeout(finishOnce,1800)
  }
 }else requestAnimationFrame(ready)
}
function theme(){
  const t=draft||s.theme,body=document.body
 const vertical=t.dockDirection===2||(!t.dockDirection&&t.dock>=2)
 Object.assign(body.dataset,{layout:t.layout,style:t.style,dock:t.dock,dockLogo:t.dockLogo??0,font:t.font,icons:t.icons,iconBg:t.iconBg??0,vertical:String(vertical)})
 body.classList.toggle('components-clear',(t.opacity??0)<=0)
 document.querySelector('#desk footer')?.classList.toggle('clear',(t.dockOpacity??0)<=0)
 const vars={accent:t.color,opacity:t.opacity+'%',blur:t.blur+'px',radius:t.radius+'px',edge:t.border+'%',shade:t.shadow+'%',size:t.size+'px','icon-size':(t.size??37)+'px','icon-radius':(t.iconRadius??24)+'%','icon-inner-scale':(t.iconInnerSize??72)/100,'icon-inner-radius':(t.iconInnerRadius??50)+'%','icon-art-radius':(t.iconArtRadius??0)+'%','icon-bg-color':t.iconBgColor||'#ffffff',stroke:(t.stroke??1)+'px','dock-size':(t.dockSize??t.size)+'px','dock-opacity':(t.dockOpacity??t.opacity)+'%','dock-blur':(t.dockBlur??t.blur??20)+'px','dock-border':(t.dockBorder??t.border??30)+'%','dock-shadow':(t.dockShadow??t.shadow??20)+'%','dock-gap':(t.dockGap??6)+'px','dock-inset':(t.dockInset??16)+'px','dock-offset-pct':(t.dockOffset??50)+'%'}
 for(const [k,v] of Object.entries(vars))body.style.setProperty('--'+k,v)
 body.style.setProperty('--dock-fraction',(t.dockOffset??50)/100)
  if(cardsLayer){
   // The cards layer is transparent and never decodes wallpaper or motion.
   clearInterval(wallpaperTimer);wallpaperTimer=0;wallpaperTimerKey=''
   setMotion(0)
  }else{
  const wall=$('#wall')
  const wp=wallpaperBundleFor(t,themeWallpaperMonitorKey(t))
  const wallpapers=Array.isArray(wp.wallpapers)&&wp.wallpapers.length?wp.wallpapers:(wp.photo?[{src:wp.photo,name:'本地图片'}]:[])
  const current=wallpapers.length?wallpapers[wallpaperIndex%wallpapers.length]:null
  try{applyWallpaper(wall,wp,current)}
  catch(error){
   console.warn('XStar: wallpaper could not be applied',error)
   wallPending=null;wallPendingKey=''
  }
  const timerKey=JSON.stringify([wallpapers.map(v=>v.src),wp.wallpaperMode,wp.wallpaperInterval,wp.wallpaperOrder])
  if(timerKey!==wallpaperTimerKey){clearInterval(wallpaperTimer);wallpaperTimerKey=timerKey;wallpaperIndex=0;if(wallpapers.length>1&&wp.wallpaperMode===1)wallpaperTimer=window.setInterval(()=>{wallpaperIndex=wp.wallpaperOrder===1?Math.floor(Math.random()*wallpapers.length):(wallpaperIndex+1)%wallpapers.length;wallAutoSwitch=true;try{theme()}finally{wallAutoSwitch=false}},Math.max(3,wp.wallpaperInterval||12)*1000)}
 wall.style.filter=`${filters[wp.tint]==='none'?'':filters[wp.tint]} brightness(${100-wp.dim}%)`
 wall.dataset.motion=wp.motion
  setMotion(wp.motion)
  }
  if($('#clock'))place(t)
  if(document.body.classList.contains('editing'))window.dispatchEvent(new CustomEvent('xstar-theme-preview',{detail:t}))
}
function blocks(){
 let extra=4
 return [$('#clock'),...document.querySelectorAll('#desk main section')].map((el,j)=>{
  let index
  if(el.id)index=0
  else if(el.closest('.right'))index=el.querySelector('.metric')?3:el.dataset.card==='ai'?4:++extra
  else index=j<=2?j:j+2
  return [el,index]
 })
}
const blockName=(el,i)=>el.dataset.title||widgets[i]||'应用分组'
const frameKey=(t,el)=>`${t.layout}${window.__xstarMonitorScope?`@${window.__xstarMonitorScope}`:''}:${el.dataset.card||el.id||el.dataset.index}`
function position(t,i){return t.positions[i]||[20+((i-5)%4)*20,40+Math.floor((i-5)/4)*24,100]}
const cardZoomBases={group:[300,250],monitor:[320,280],ai:[360,260],pomodoro:[440,300],fnmusic:[380,260]}
function cardZoomFor(kind,w,h){
 const base=cardZoomBases[kind]||[320,260]
 const raw=Math.sqrt((Math.max(1,w)/base[0])*(Math.max(1,h)/base[1]))
 const limit=Math.min(Math.max(1,w)/210,Math.max(1,h)/132)
 return Math.round(Math.min(2.5,Math.max(.75,Math.min(raw,limit)))*100)/100
}
window.xstarCardZoom=cardZoomFor
function place(t){
  const free=t.layout===4
 screenEl.classList.remove('moving');screenEl.classList.toggle('snap',snap)
 for(const [el,i] of blocks()){
  el.dataset.index=i;el.classList.toggle('selected',i===selected);el.toggleAttribute('data-selected',i===selected)
  const frame=t.frames?.[frameKey(t,el)]
  let [x,y,k]=position(t,i)
  el.classList.toggle('placed',!!frame);el.toggleAttribute('data-placed',!!frame)
  if(frame){
   const [left,top,width,height,slotHeight]=frame
   const slot=el.nextElementSibling
   if(slot?.classList.contains('card-space'))slot.style.setProperty('--slot-height',(slotHeight||height)+'px')
   const kind=el.dataset.card?.startsWith('group-')?'group':(el.dataset.card||'')
   el.style.cssText=`left:${left}%;top:${top}%;width:${width}px;height:${height}px;--card-zoom:${cardZoomFor(kind,width,height)};--frame-x:-${left}%;--frame-y:-${top}%;transform:translate(var(--frame-x),var(--frame-y))`
  }else el.style.cssText=free?`left:${x}%;top:${y}%;transform:translate(-${x}%,-${y}%) scale(${k/100});transform-origin:${x}% ${y}%`:''
 }
}
function refresh(){
 theme()
 $('#back').disabled=!undo.length;$('#forward').disabled=!redo.length
}
function remember(old){if(!equal(old,draft)){undo.push(old);if(undo.length>50)undo.shift();redo=[]}}
function change(patch){
  const old=draft
  const keys=Object.keys(patch)
  if(draft&&Number(draft.wallpaperScope)===1&&keys.length&&keys.every(k=>wallpaperBundleKeys.includes(k))){
   const key=selectedWallpaperMonitor()
   if(key){
    const base=draft.monitorWallpapers?.[key]||cloneWallpaperFields(draft)
    const next={...draft,monitorWallpapers:{...(draft.monitorWallpapers||{}),[key]:{...base,...patch}}}
    draft=next;remember(old);draw();return
   }
  }
  const next={...draft,...patch}
  if(['trayDockEdge','trayDockOffset','trayDockInset'].some(k=>k in patch)){delete next.trayDockX;delete next.trayDockY;delete next.trayDockTopMode}
  draft=next;remember(old);draw()
}
function travel(from,to){if(!from.length)return;to.push(draft);draft=from.pop();draw()}
function studio(startTab=0){
  dlg.close();window.xstarCardAlign?.end();draft=structuredClone(s.theme);undo=[];redo=[];mine=false;tab=startTab;before=drag=null;selected=blocks().find(([el])=>el.textContent)?.[1]??0
 if(!wallpaperMonitor)wallpaperMonitor=selectedWallpaperMonitor()
 void refreshMonitorList()
 foldState.clear();foldDefaults.clear();wallSourceView=''
 document.querySelectorAll('#desk button').forEach(b=>b.disabled=true)
 document.body.classList.add('editing');workshop.hidden=false
  workshop.innerHTML=`<div id="bar"><div class="brand">${icon('palette')}<b>主题工坊</b><span class="live">修改即时生效</span></div><div class="tools"><button id="back" data-do="undo" title="撤销 Ctrl Z">${icon('undo-2')}</button><button id="forward" data-do="redo" title="重做 Ctrl Y">${icon('redo-2')}</button></div><div class="bar-actions"><button data-do="name" title="另存为主题">${icon('bookmark')}<span>另存为</span></button><button data-do="exit" class="ghost">取消</button><button data-do="apply" class="primary">${icon('check')}应用主题</button></div></div>
 <div id="studioBody"><aside id="library"><div id="libraryHead"><div class="library-title"><span>主题库</span><small>点击切换，实时预览</small></div><div><button data-do="import" title="导入主题包" aria-label="导入主题包">${icon('upload')}</button><button data-do="export" title="导出当前主题包" aria-label="导出当前主题包">${icon('download')}</button></div></div><div id="gallery"></div></aside><section id="inspector"><div id="tabs"></div><div id="params"></div><div id="studioFoot"><button data-do="reset">${icon('rotate-ccw')}恢复默认</button><span>调整会立即生效，应用后才保存</span></div></section></div>
  <input hidden type="file" id="uploadSet" accept=".json"></input>`
  $('#uploadSet').onchange=loadFile
 draw();$('#tabs button[aria-pressed=true]')?.focus();void refreshWallpaperLibrary()
}
function leave(apply){
  if(apply){s.theme=draft;save()}
  else if(draft){
   const restored=structuredClone(s.theme)
   if(typeof broadcastThemeNow==='function')broadcastThemeNow(restored)
   else window.dispatchEvent(new CustomEvent('xstar-theme-preview',{detail:restored}))
  }
  window.xstarCardAlign?.end();draft=null;workshop.hidden=true;workshop.innerHTML='';document.body.classList.remove('editing');stage.style.cssText=screenEl.style.cssText='';render();theme();$('#desk [data-action="launcher"]')?.focus()
}
const control=(cmd,label,active=false,title='')=>`<button data-do="${cmd}" aria-pressed="${active}" ${title?`aria-label="${title}" title="${title}"`:''}>${label}</button>`
const groupTitle=(title,value='')=>`<h4>${title}<span>${value}</span></h4>`
const groupOptions=(key,arr,cls='')=>`<div class="picks ${cls}">${arr.map((v,i)=>control(key+':'+i,v,draft[key]===i)).join('')}</div>`
const foldDefaults=new Map(),foldState=new Map()
const fieldLabel=text=>`<div class="field-label">${text}</div>`
const panelIntro=(title,desc,meta='')=>`<header class="panel-intro"><div><h3>${title}</h3><p>${desc}</p></div>${meta?`<span>${meta}</span>`:''}</header>`
const card=(title,desc,body,iconName='sliders-horizontal')=>`<section class="setting-card"><header class="setting-head"><span class="setting-icon">${icon(iconName)}</span><div><b>${title}</b>${desc?`<p>${desc}</p>`:''}</div></header><div class="setting-body">${body}</div></section>`
function fold(key,title,desc,body,iconName='sliders-horizontal',{open=true,value=''}={}){
 foldDefaults.set(key,open)
 const isOpen=foldState.has(key)?foldState.get(key):open
 return `<section class="setting-card collapsible${isOpen?' open':''}"><button type="button" class="fold-head" data-do="fold:${key}" aria-expanded="${isOpen}"><span class="setting-icon">${icon(iconName)}</span><span class="fold-title"><b>${title}</b>${desc?`<small>${desc}</small>`:''}</span><span class="fold-meta">${value?`<span class="fold-value" title="${esc(value)}">${esc(value)}</span>`:''}${icon('chevron-down')}</span></button>${isOpen?`<div class="setting-body">${body}</div>`:''}</section>`
}
function fieldValue(key){
 if(typeof draft!=='undefined'&&draft&&Number(draft.wallpaperScope)===1&&wallpaperBundleKeys.includes(key))return activeWallpaperBundle(draft)[key]
 return draft?.[key]
}
function selectField(key,arr,label='',current){
 const value=current??fieldValue(key)
 return `<label class="select-field">${label?`<span>${esc(label)}</span>`:''}<select data-select="${key}" aria-label="${esc(label||key)}">${arr.map((item,i)=>{const [text,val]=Array.isArray(item)?item:[item,i];return `<option value="${val}"${val===value?' selected':''}>${esc(text)}</option>`}).join('')}</select>${icon('chevron-down')}</label>`
}
const thumbSrc=(src,width=360)=>/^https?:/i.test(src)?`${src}${src.includes('?')?'&':'?'}thumb=1&w=${width}`:src
function thumbnail(t){
 const wp=Number(t.wallpaperScope)===1?(Object.values(t.monitorWallpapers||{})[0]||t):t
 const first=Array.isArray(wp.wallpapers)&&wp.wallpapers.length?wp.wallpapers[0]:null
 const local=first?(first.preview||((first.kind??'image')==='image'?first.src:''))||proof(wp.wall):wp.photo
 const fit=wp.photo||first?photoModes[wp.photoFit??1][1]:'cover'
 return `<img loading="lazy" decoding="async" style="filter:${filters[wp.tint]};object-fit:${fit}" alt="" src="${local?thumbSrc(local):proof(wp.wall)}">`
}
function range(key,label){let [text,min,max,unit]=fields[key],v=key==='scale'?draft.positions[selected][2]:fieldValue(key);label=label||text;return `<label class="slider">${label}<input aria-label="${label}" data-val="${key}" type="range" min="${min}" max="${max}" value="${v}"><span>${v}${unit}</span></label>`}
function panel(){
 const t=draft
 const shapedIcon=t.icons===2||t.icons===3||t.icons===4,layeredIcon=t.icons===5,tileIcon=shapedIcon||layeredIcon,iconBg=t.iconBg??0
 const iconChoices=[['原色',0],['单色',1],['圆角方形',4],['双层',5]],iconActive=v=>t.icons===v||(v===4&&(t.icons===2||t.icons===3))
 if(tab===0){
  const colorName=themes[colors.indexOf(t.color)]||'自定义'
  const activeIcon=iconChoices.find(([,value])=>iconActive(value))||iconChoices[0]
  const toneBody=`<div class="tones">${colors.map((v,i)=>control('color:'+i,`<i style="background:${v}"></i>`,v===t.color,themes[i])).join('')}</div><label class="custom"><input type="color" aria-label="自定义主题色" data-val="color" value="${t.color}"><span>${t.color.toUpperCase()}</span>${icon('pipette')}</label>`
  const styleBody=groupOptions('style',styles.map((v,i)=>`<i class="sample sample${i}">${icon(['layers','terminal','cloud','zap','droplets','minus','settings','scan'][i])}</i>${v}`),'samples')
  const fontBody=selectField('font',['系统','等宽','衬线'])
  const iconSizeControls=`<div class="slider-grid">${range('size',layeredIcon?'外层大小':'图标大小')}${range('iconArtRadius')}${layeredIcon?range('iconRadius','外层圆角')+range('iconInnerSize')+range('iconInnerRadius'):shapedIcon?range('iconRadius'):''}</div>`
  const iconBody=`${selectField('icons',iconChoices,'图标形状',activeIcon[1])}${iconSizeControls}${tileIcon?`${selectField('iconBg',['跟随主题','透明','液态玻璃','深色玻璃','自定义'],'图标背景')}${iconBg===4?`<label class="custom" style="--swatch:${t.iconBgColor||'#ffffff'}"><input type="color" aria-label="图标背景颜色" data-val="iconBgColor" value="${t.iconBgColor||'#ffffff'}"><span>${(t.iconBgColor||'#ffffff').toUpperCase()}</span>${icon('pipette')}</label>`:''}`:''}`
  return panelIntro('主题风格','选择主题色与设计风格；字体和图标可在下方按需展开调整。')+
   card('主题色调',`当前：${colorName}，影响强调色、高亮和边框。`,toneBody,'palette')+
   card('设计风格','决定面板、卡片与 Dock 的材质和质感。',styleBody,'layers')+
   fold('appearance-font','桌面字体','仅影响桌面时钟和标题文字。',fontBody,'sliders-horizontal',{open:false,value:['系统','等宽','衬线'][t.font]||'系统'})+
   fold('appearance-icons','应用图标','调整形状、尺寸、圆角与背景。',iconBody,'layers',{open:false,value:`${activeIcon[0]} · ${t.size}px`})
 }
 if(tab===1){
  const wp=activeWallpaperBundle(t)
  const perMonitor=Number(t.wallpaperScope)===1
  const selectedKey=selectedWallpaperMonitor()
  const local=Array.isArray(wp.wallpapers)?wp.wallpapers:[]
  const source=wallpaperSourceOf(wp)
  const singles=wallpaperLibrary.singles||[]
  const folders=wallpaperLibrary.folders||[]
  const engines=engineLibrary.wallpapers||[]
  const engineKinds={scene:'场景',video:'视频',web:'网页',image:'图片'}
  const single=!local.length&&wp.photo?{src:wp.photo,name:wp.photoName||'本地图片',single:true}:null
  const entries=local.length?local.map((v,i)=>({...v,index:i})):single?[{...single,index:0}]:[]
  const currentIndex=local.length?wallpaperIndex%local.length:0
  const fromLibrary=source==='single'||source==='folder'||source==='engine'
  const currentFirst=local[0]
  const sourceCover=wp.photo||(currentFirst?(currentFirst.preview||((currentFirst.kind??'image')==='image'?currentFirst.src:'')):'')||proof(wp.wall)
  const engineItem=source==='engine'?engineBy(wp.wallpaperSourceId):null
  const sourceKind=source==='builtin'?`内置壁纸 · ${wallNames[wp.wall]||''}`:source==='folder'?`文件夹 · ${local.length} 张`:source==='single'?'单张壁纸':source==='engine'?`${engineKinds[engineItem?.kind]||'壁纸'} · Wallpaper Engine`:'本地图片'
  const sourceView=wallSourceView||(source==='engine'?'engine':source==='folder'?'folder':source==='single'?'single':'builtin')
  const builtinGrid=`<div class="wall-grid builtin">${wallNames.map((name,i)=>`<button type="button" class="wall-tile${source==='builtin'&&wp.wall===i?' active':''}" data-do="wall:${i}" aria-pressed="${source==='builtin'&&wp.wall===i}" title="${esc(name)}"><img src="${proof(i)}" alt=""><span>${esc(name)}</span></button>`).join('')}</div>`
  const folderGrid=folders.length?`<div class="wall-folder-grid">${folders.map(folder=>{
   const cover=folder.items[0]?.src
   const active=source==='folder'&&wp.wallpaperSourceId===folder.id
   return `<button type="button" class="wall-folder-card${active?' active':''}" data-do="wallFolder:${esc(folder.id)}" aria-pressed="${active}" title="${esc(folder.path||folder.name)}"><span class="wall-folder-cover">${cover?`<img src="${esc(thumbSrc(cover))}" alt="" loading="lazy" decoding="async" draggable="false">`:icon('folder')}<span class="wall-count">${folder.items.length}</span></span><span class="wall-folder-name">${esc(folder.name)}</span><small>${folder.missing?'文件夹不可用':`${folder.items.length} 张图片 · 自动轮播`}</small></button>`
  }).join('')}</div>`:'<div class="wall-empty-note">还没有添加文件夹，可在「壁纸管理」中添加。</div>'
  const singleGrid=singles.length?`<div class="wall-grid">${singles.map(item=>{
   const active=source==='single'&&wp.wallpaperSourceId===item.id
   return `<button type="button" class="wall-tile${active?' active':''}" data-do="wallSingle:${esc(item.id)}" aria-pressed="${active}" title="${esc(item.path||item.name)}"><img src="${esc(thumbSrc(item.src))}" alt="" loading="lazy" decoding="async" fetchpriority="low" draggable="false"><span>${esc(item.name)}</span></button>`
  }).join('')}</div>`:'<div class="wall-empty-note">还没有单独壁纸，可在「壁纸管理」中添加。</div>'
  const engineGrid=engines.length?`<div class="wall-grid">${engines.map(item=>{
   const active=source==='engine'&&wp.wallpaperSourceId===item.id
   const cover=item.preview||((item.kind==='image')?item.src:'')
   return `<button type="button" class="wall-tile engine${active?' active':''}" data-do="wallEngine:${esc(item.id)}" aria-pressed="${active}" title="${esc(item.path||item.title)}"><span class="wall-kind">${engineKinds[item.kind]||esc(item.kind)}</span>${cover?`<img src="${esc(thumbSrc(cover))}" alt="" loading="lazy" decoding="async" draggable="false">`:icon('image')}<span>${esc(item.title)}</span></button>`
  }).join('')}</div>`:`<div class="wall-empty-note">${engineLibrary.loading?'正在扫描 Wallpaper Engine 壁纸…':engineLibrary.error?`扫描失败：${esc(engineLibrary.error)}`:'未检测到 Wallpaper Engine 壁纸。请确认已安装 Wallpaper Engine，并在 Steam 创意工坊订阅或下载了壁纸。'}</div>`
  const queue=entries.length?`<div class="wall-queue">${entries.map(v=>{const cover=v.preview||((v.kind??'image')==='image'?v.src:'');return `<div class="wall-item${v.index===currentIndex?' active':''}"><img src="${esc(cover?thumbSrc(cover):proof(wp.wall))}" alt="" loading="lazy" decoding="async" draggable="false"><span title="${esc(v.name||'图片')}">${esc(v.name||'图片')}</span>${entries.length>1?`<button type="button" data-do="wallPick:${v.index}" aria-label="预览 ${esc(v.name||'图片')}" title="设为当前显示">${icon('eye')}</button>`:''}${fromLibrary?'':`<button type="button" data-do="${v.single?'wallRemoveSingle':'wallRemove:'+v.index}" aria-label="移除图片" title="移除">${icon('x')}</button>`}</div>`}).join('')}</div>`:''
  const sourceTabs=`<div class="source-tabs" role="tablist" aria-label="壁纸来源分类">${[['builtin','内置','image',wallNames.length],['folder','文件夹','folder',folders.length],['single','我的','image-plus',singles.length],['engine','WE','layers',engines.length]].map(([id,label,ic,count])=>`<button type="button" class="${sourceView===id?'active':''}" data-do="wallSource:${id}" role="tab" aria-selected="${sourceView===id}">${icon(ic)}${label}<span class="tab-count">${count}</span></button>`).join('')}</div>`
  const sourcePanel=sourceView==='builtin'?builtinGrid:sourceView==='folder'?folderGrid:sourceView==='engine'?engineGrid:singleGrid
  const sourceBody=`<div class="source-current"><span class="source-thumb"><img src="${esc(thumbSrc(sourceCover))}" alt="" loading="lazy" decoding="async" style="filter:${filters[wp.tint]}"></span><div><b>${esc(wallpaperSourceLabel(wp))}</b><small>${sourceKind}</small></div><button type="button" class="wall-link-btn" data-do="openWallpapers">${icon('image-plus')}壁纸管理</button><button type="button" class="wall-refresh-btn" data-do="refreshWalls" title="刷新壁纸库" aria-label="刷新壁纸库">${icon('refresh-cw')}</button></div>${sourceTabs}<div class="source-panel">${sourcePanel}</div>`
  const displayBlocks=[]
  if(wp.photo||local.length){
   const cols=[selectField('photoFit',photoModes.map(m=>m[0]),'图片显示方式')]
   if(local.length>1)cols.push(selectField('wallpaperMode',['单张显示','自动轮播'],'轮播方式'))
   displayBlocks.push(`<div class="field-grid">${cols.join('')}</div>`)
   if(local.length>1&&wp.wallpaperMode===1){
    displayBlocks.push(`<div class="field-grid">${selectField('wallpaperOrder',['按顺序','随机播放'],'播放顺序')}</div>`)
    displayBlocks.push(`<div class="slider-grid single">${range('wallpaperInterval')}</div>`)
   }
   displayBlocks.push(`<p class="field-help">${photoModes[wp.photoFit??1][2]}</p>`)
  }
  const motionLabels=['静止','星尘','光晕'],tintLabels=['原图','冰蓝','松石','琥珀','灰度']
  const motionBody=`<div class="field-grid">${selectField('motion',motionLabels,'动态效果')}${selectField('tint',tintLabels,'壁纸着色')}</div><p class="field-help">${['关闭动态效果，只保留静态壁纸。','微光星尘缓慢漂浮、明灭。','柔和光晕缓慢游走，随主题色变化。'][wp.motion]||''}</p><div class="slider-grid single">${range('dim')}</div>`
  const effectSummary=`${motionLabels[wp.motion]||'静止'} · ${tintLabels[wp.tint]||'原图'}${wp.dim?` · 压暗 ${wp.dim}%`:''}`
  const monitorButtons=monitorList.length?`<div class="picks wrap wall-monitor-picks" role="group" aria-label="选择要设置的屏幕">${monitorList.map((m,i)=>{const label=`${m.name||m.key}${m.primary?' · 主屏':''}`;return control('wallMonitor:'+i,esc(label),m.key===selectedKey,`${m.width}×${m.height} · ${Math.round(m.scale*100)}%`)}).join('')}</div>`:'<div class="wall-empty-note">未读取到显示器列表，暂时使用共享壁纸设置。</div>'
  const scopeBody=`<div class="picks" role="group" aria-label="壁纸应用范围">${control('wallScope:0','所有屏幕共享',!perMonitor)}${control('wallScope:1','每个屏幕独立',perMonitor)}</div>${perMonitor?monitorButtons+`<p class="field-help">${selectedKey?'下方设置仅作用于所选屏幕；应用主题后将为每块屏幕保存各自的壁纸。':'正在等待显示器信息…'}</p>`:'<p class="field-help">所有屏幕使用同一张壁纸与轮播设置；切换到独立后可分别为每块屏幕选择壁纸。</p>'}`
  return panelIntro('壁纸与氛围','为所有屏幕或每块屏幕选择壁纸来源，按需调整显示方式、轮播和动态效果。')+
   card('壁纸应用屏幕',perMonitor?'每块屏幕可使用独立壁纸，下方设置仅修改所选屏幕。':'所有屏幕共享当前壁纸设置。',scopeBody,'monitor')+
   card('壁纸来源','',sourceBody,'image')+
   (entries.length?fold('wall-current','当前壁纸',`共 ${entries.length} 张${fromLibrary?' · 来自壁纸管理':' · 本地图片'}`,queue,'eye',{open:entries.length<=4,value:`${entries.length} 张`}):'')+
   (displayBlocks.length?card('显示与轮播','',displayBlocks.join(''),'image'):'')+
   fold('wall-effect','动态与着色','叠加轻量氛围动画、压暗与色调。',motionBody,'droplets',{open:false,value:effectSummary})
 }
 if(tab===2)return panelIntro('桌面组件','调整时钟、卡片等组件的材质与边框，不影响 Dock 与壁纸。')+
  card('组件外观','',`${fieldLabel('材质与透明度')}<div class="slider-grid">${['opacity','blur','radius'].map(key=>range(key)).join('')}</div>${fieldLabel('边框与阴影')}<div class="slider-grid">${['stroke','border','shadow'].map(key=>range(key)).join('')}</div><div class="setting-actions"><button type="button" data-do="defaults">${icon('rotate-ccw')}恢复当前风格参数</button></div>`,'sliders-horizontal')
 if(tab===3){
  const verticalDock=draft.dockDirection===2||(!draft.dockDirection&&draft.dock>=2)
  const logoPosition=verticalDock?['顶部','中间','底部']:['左边','中间','右边']
  const positionBody=`<div class="field-grid">${selectField('dockDirection',[['横向',1],['纵向',2]],'排列方向',verticalDock?2:1)}${selectField('dockLogo',logoPosition,'LOGO 位置')}</div>`
  const sizeBody=`<div class="slider-grid">${range('dockSize')}${range('dockGap')}${range('dockRadius')}</div>`
  const effectBody=`<div class="slider-grid">${range('dockOpacity')}${range('dockBlur')}${range('dockBorder')}${range('dockShadow')}</div><p class="field-help">不透明度只控制背景，为 0 时仍可单独显示「Dock 描边」。</p>`
  return panelIntro('桌面 Dock','设置快捷栏的方向、Logo 位置、尺寸与玻璃效果；拖动 Dock 可调整位置。')+
   card('位置与排列','',positionBody,'panel-bottom')+
   fold('dock-size','尺寸与间距','调整图标大小、间距与背景圆角。',sizeBody,'layers',{open:true,value:`图标 ${t.dockSize}px · 圆角 ${t.dockRadius}px`})+
   fold('dock-effect','背景与效果','设置不透明度、模糊、描边与阴影。',effectBody,'layers',{open:false,value:`${t.dockOpacity}% · 模糊 ${t.dockBlur}px`})+
   `<div class="panel-footer-note"><button type="button" data-do="dockReset">${icon('rotate-ccw')}恢复 Dock 默认值</button><span>图标样式在「主题 → 应用图标」调整；开启独立任务栏时桌面 Dock 会隐藏。</span></div>`
 }
 if(tab===4){
  const styleBody=`${selectField('trayDockStyle',['深色玻璃','液态玻璃','极简墨色','霓虹光晕','浅色玻璃'],'材质风格')}${fieldLabel('主题强调色')}<label class="custom" style="--swatch:${t.trayDockColor||'#b9a8ff'}"><input type="color" aria-label="托盘主题色" data-val="trayDockColor" value="${t.trayDockColor||'#b9a8ff'}"><span>${(t.trayDockColor||'#b9a8ff').toUpperCase()}</span>${icon('pipette')}</label>`
  const sizeBody=`<div class="slider-grid">${range('trayDockSize')}${range('trayDockGap')}${range('trayDockRadius')}</div>`
  const effectBody=`<div class="slider-grid">${range('trayDockOpacity')}${range('trayDockBlur')}${range('trayDockBorder')}${range('trayDockShadow')}</div><p class="field-help">不透明度只控制背景，为 0 时仍可单独显示「托盘描边」。</p>`
  return panelIntro('托盘 Dock','设置固定托盘图标悬浮栏的材质、尺寸与效果；拖动可移动并自动保留位置。')+
   card('托盘风格','',styleBody,'layers')+
   fold('tray-size','尺寸与间距','调整图标大小、间距与背景圆角。',sizeBody,'sliders-horizontal',{open:true,value:`图标 ${t.trayDockSize}px · 圆角 ${t.trayDockRadius}px`})+
   fold('tray-effect','背景与效果','设置不透明度、模糊、描边与阴影。',effectBody,'layers',{open:false,value:`${t.trayDockOpacity}% · 模糊 ${t.trayDockBlur}px`})+
   `<div class="panel-footer-note"><button type="button" data-do="trayDockReset">${icon('rotate-ccw')}恢复托盘 Dock 默认值</button><span>托盘 Dock 只显示固定的图标；拖动固定图标可调整顺序。</span></div>`
 }
 return ''
}
function gallery(){let arr=mine?s.saved:sets
 return `<div class="collection">${control('sets','精选主题',!mine)}${control('mine','我的主题 '+s.saved.length,mine)}</div><div class="theme-grid">${arr.map((t,i)=>`<div class="theme-card">${control('choose:'+i,`<span class="theme-thumb">${thumbnail(t)}</span><span class="theme-name">${esc(t.name)}</span>`,equal(draft,t))}${mine?`<div class="theme-actions">${control('rename:'+i,icon('pencil'),false,'重命名')}${control('delete:'+i,icon('trash-2'),false,'删除')}</div>`:''}</div>`).join('')||`<button class="theme-empty" data-do="name">${icon('plus')}另存当前主题</button>`}</div>`
}
function draw(){
 let active=document.activeElement.dataset.do
 const params=$('#params'),scrollTop=params?.scrollTop??0
 $('#gallery').innerHTML=gallery()
 $('#tabs').innerHTML=['主题','壁纸','组件','桌面 Dock','托盘 Dock'].map((v,i)=>control('tab:'+i,icon(['palette','image','sliders-horizontal','panel-bottom','layers'][i])+v,tab===i)).join('')
 theme()
 $('#params').innerHTML=panel();lucide.createIcons({root:workshop});refresh()
 if(params)params.scrollTop=scrollTop
 if(active)workshop.querySelector(`[data-do="${active}"]`)?.focus({preventScroll:true})
}
// Coordinates are percentages of the available travel, sizes are desktop CSS
// pixels. Use the same coordinates inside the scaled studio and on the desktop.
function areaSize(){
 const rect=screenEl.getBoundingClientRect(),scale=draft?rect.width/screenEl.offsetWidth:1
 return {width:draft?screenEl.offsetWidth:innerWidth,height:draft?screenEl.offsetHeight:innerHeight,scale,left:draft?rect.left:0,top:draft?rect.top:0}
}
function measure(el){
 const area=areaSize(),box=el.getBoundingClientRect()
 return {area,x:(box.left-area.left)/area.scale,y:(box.top-area.top)/area.scale,w:box.width/area.scale,h:box.height/area.scale,slotHeight:el.offsetHeight}
}
function frame({area,x,y,w,h}){
 const width=clamp(Math.round(w),210,area.width),height=clamp(Math.round(h),132,area.height)
 const pct=(v,room)=>clamp(v*100/Math.max(1,room),0,100)
 return [pct(x,area.width-width),pct(y,area.height-height),width,height]
}
function setFrame(t,el,box){
 const key=frameKey(t,el),slotHeight=t.frames?.[key]?.[4]??box.slotHeight
 return {...t,frames:{...t.frames,[key]:[...frame(box),slotHeight]}}
}
function selectedBlock(){return blocks().find(([,i])=>i===selected)?.[0]}
function frameControls(){
 const el=selectedBlock();if(!el)return ''
 const {area,...box}=measure(el)
 const limits=[['x','水平位置',0,area.width-box.w],['y','垂直位置',0,area.height-box.h],['w','卡片宽度',210,area.width],['h','卡片高度',132,area.height]]
 return limits.slice(0,el.id==='clock'?2:4).map(([key,label,min,max])=>`<label class="slider">${label}<input type="range" aria-label="${label}" data-frame="${key}" min="${min}" max="${Math.max(min,Math.floor(max))}" value="${Math.round(box[key])}"><span>${Math.round(box[key])}px</span></label>`).join('')+`<div class="picks">${control('resetBlock','恢复所选组件')}</div>`
}
function stepFrame(el,e){
 const b=measure(el),size=e.shiftKey&&el.id!=='clock'
 b[size?'w':'x']+=8*(Number(e.key==='ArrowRight')-Number(e.key==='ArrowLeft'))
 b[size?'h':'y']+=8*(Number(e.key==='ArrowDown')-Number(e.key==='ArrowUp'))
 return b
}
function editorKeys(e){
 if(dlg.open)return
  if(e.key==='Escape')return leave(false)
 if(e.ctrlKey&&['z','y'].includes(e.key)){e.preventDefault();return run(e.key==='z'&&!e.shiftKey?'undo':'redo')}
}
function run(cmd){
 let [key,index]=cmd.split(':'),i=+index
 switch(key){
 case 'exit':return leave(false)
 case 'apply':return leave(true)
 case 'undo':return travel(undo,redo)
 case 'redo':return travel(redo,undo)
 case 'reset':return change(sets[0])
 case 'defaults':return change({...material(draft.style),size:37,stroke:1})
 case 'dockReset':return change({dockDirection:1,dockLogo:dockDefaults.dockLogo,dockSize:dockDefaults.dockSize,dockOpacity:dockDefaults.dockOpacity,dockBlur:material(draft.style).blur,dockBorder:material(draft.style).border,dockShadow:material(draft.style).shadow,dockGap:dockDefaults.dockGap,dockRadius:dockDefaults.dockRadius})
 case 'trayDockReset':return change({...trayDockDefaults})
  case 'tab':tab=i;$('#params').scrollTop=0;if(tab===1){void refreshWallpaperLibrary();void refreshMonitorList()}break
  case 'fold':{const current=foldState.has(index)?foldState.get(index):(foldDefaults.get(index)??true);foldState.set(index,!current);break}
 case 'mine':case 'sets':mine=key==='mine';$('#gallery').scrollTop=0;break
 case 'choose':return change((mine?s.saved:sets)[i])
 case 'style':return change({style:i,...material(i)})
 case 'color':return change({color:colors[i]})
  case 'wallScope':{
   if(i===1){
    const base=wallpaperFields(draft)
    const monitors={...(draft.monitorWallpapers&&typeof draft.monitorWallpapers==='object'?draft.monitorWallpapers:{})}
    for(const m of monitorList)if(!monitors[m.key])monitors[m.key]=cloneWallpaperFields(base)
    const selected=selectedWallpaperMonitor()
    if(selected&&!monitors[selected])monitors[selected]=cloneWallpaperFields(base)
    if(selected)wallpaperMonitor=selected
    return change({wallpaperScope:1,monitorWallpapers:monitors})
   }
   return change({wallpaperScope:0})
  }
  case 'wallMonitor':{const monitor=monitorList[i];if(monitor){wallpaperMonitor=monitor.key;wallpaperIndex=0}break}
  case 'wallSource':wallSourceView=index;if(index==='engine')void refreshEngineLibrary();break
  case 'wall':wallSourceView='';return change({wall:i,photo:'',photoName:'',wallpapers:[],wallpaperMode:0,wallpaperFolder:'',wallpaperFolderId:'',wallpaperSource:'builtin',wallpaperSourceId:'',tint:0})
  case 'wallEngine':{
   const item=libraryEngine(index);if(!item)break
   const wb=activeWallpaperBundle(draft)
   let list
   if(item.kind==='image'&&item.slides.length>1){
    list=item.slides.map((src,i)=>({name:`${item.title} ${i+1}`,src,preview:src,kind:'image',weId:item.id}))
   }else{
    list=[{name:item.title,src:item.src,preview:item.preview||(item.kind==='image'?item.src:''),kind:item.kind,weId:item.id,entry:item.entry}]
   }
   wallSourceView='';wallpaperIndex=0
   const interval=item.slide_interval_ms?Math.max(3,Math.min(3600,Math.round(item.slide_interval_ms/1000))):(wb.wallpaperInterval||12)
   return change({photo:'',photoName:'',wallpapers:list,wallpaperMode:list.length>1?1:0,wallpaperFolder:item.title.slice(0,260),wallpaperFolderId:'',wallpaperSource:'engine',wallpaperSourceId:item.id,wallpaperOrder:wb.wallpaperOrder??0,wallpaperInterval:interval,tint:0})
  }
  case 'wallSingle':{
   const item=librarySingle(index);if(!item)break
   wallSourceView='';wallpaperIndex=0
   return change({photo:'',photoName:'',wallpapers:[{name:item.name,src:item.src}],wallpaperMode:0,wallpaperFolder:'',wallpaperFolderId:'',wallpaperSource:'single',wallpaperSourceId:item.id,tint:0})
  }
  case 'wallFolder':{
   const folder=libraryFolder(index);if(!folder)break
   const wb=activeWallpaperBundle(draft)
   const list=folder.items.map(item=>({name:item.name,src:item.src}))
   wallSourceView='';wallpaperIndex=0
   return change({photo:'',photoName:'',wallpapers:list,wallpaperMode:list.length>1?1:0,wallpaperFolder:folder.name,wallpaperFolderId:folder.id,wallpaperSource:'folder',wallpaperSourceId:folder.id,wallpaperOrder:wb.wallpaperOrder??0,wallpaperInterval:Math.max(3,Math.min(3600,wb.wallpaperInterval||12)),tint:0})
  }
  case 'refreshWalls':void refreshWallpaperLibrary();return
  case 'openWallpapers':if(typeof window.xstarOpenWallpaperManager==='function')window.xstarOpenWallpaperManager();else toast('请前往「设置 → 壁纸管理」');return
  case 'wallClear':return change({photo:'',photoName:'',wallpapers:[],wallpaperMode:0,wallpaperFolder:'',wallpaperFolderId:'',wallpaperSource:'builtin',wallpaperSourceId:''})
  case 'wallRemoveSingle':return change({photo:'',photoName:'',wallpaperMode:0,wallpaperSource:'builtin',wallpaperSourceId:''})
  case 'wallRemove':{const wb=activeWallpaperBundle(draft),list=[...(wb.wallpapers||[])];list.splice(i,1);wallpaperIndex=0;return change({wallpapers:list,wallpaperMode:list.length?wb.wallpaperMode:0,wallpaperFolder:list.length?wb.wallpaperFolder:'',wallpaperFolderId:list.length?wb.wallpaperFolderId:'',wallpaperSource:list.length?wb.wallpaperSource:'builtin',wallpaperSourceId:list.length?wb.wallpaperSourceId:'',photo:list.length?wb.photo:'',photoName:list.length?wb.photoName:''})}
  case 'wallPick':wallpaperIndex=i;break
 case 'import':return $('#uploadSet').click()
 case 'export':return exportTheme()
 case 'name':case 'rename':renaming=key==='rename'?i:-1;modal(renaming<0?'另存为主题':'重命名',`<form><input id="setName" aria-label="主题名称" required maxlength="28" value="${esc((s.saved[renaming]||draft).name)}"><button type="button" data-do="store" class="primary">保存</button></form>`);$('#setName').select();$('#setName').onkeydown=e=>{if(e.key==='Enter'&&!e.isComposing){e.preventDefault();saveNamed()}};return
 case 'store':return saveNamed()
 case 'delete':modal('删除「'+esc(s.saved[i].name)+'」？',control('confirm:'+i,'确认删除'));return
 case 'confirm':s.saved.splice(i,1);save();dlg.close();break
 default:return change({[key]:i})
 }
 draw()
}
function saveNamed(){const name=$('#setName').value.trim();if(!name)return
 if(renaming<0){draft={...draft,name};s.saved.unshift(draft)}else s.saved[renaming]={...s.saved[renaming],name}
 save();mine=true;dlg.close();$('#gallery').scrollTop=0;draw()
}
function command(e){const cmd=e.target.closest('[data-do]')?.dataset.do;if(cmd)run(cmd)}
workshop.onclick=command;dlg.addEventListener('click',command)
workshop.oninput=e=>{
 const dimension=e.target.dataset.frame
 if(dimension){
   before??=draft;const el=selectedBlock(),box=measure(el);box[dimension]=+e.target.value
  draft=setFrame(draft,el,box);e.target.nextElementSibling.textContent=e.target.value+'px';refresh();return
 }
 if(e.target.matches?.('select'))return
 const k=e.target.dataset.val;if(!k)return
  before??=draft;const textual=k==='color'||k==='iconBgColor'||k==='trayDockColor',value=textual?e.target.value:+e.target.value
 if(draft&&Number(draft.wallpaperScope)===1&&wallpaperBundleKeys.includes(k)&&selectedWallpaperMonitor()){
  const key=selectedWallpaperMonitor(),base=draft.monitorWallpapers?.[key]||cloneWallpaperFields(draft)
  draft={...draft,monitorWallpapers:{...(draft.monitorWallpapers||{}),[key]:{...base,[k]:value}}}
 }else{
  const next={...draft,[k]:value}
  if(['trayDockEdge','trayDockOffset','trayDockInset'].includes(k)){delete next.trayDockX;delete next.trayDockY;delete next.trayDockTopMode}
  draft=next
 }
 const out=e.target.nextElementSibling;if(out)out.textContent=textual?value.toUpperCase():value+fields[k][3];if(k==='iconBgColor'||k==='trayDockColor')e.target.closest('.custom')?.style.setProperty('--swatch',value);refresh()
}
workshop.onchange=e=>{
 const selectKey=e.target.dataset.select
 if(selectKey){run(selectKey+':'+e.target.value);return}
 if(before&&(e.target.dataset.val||e.target.dataset.frame)){remember(before);before=null;draw()}
}
let persistLayout
function desktopChange(next){
 const old=s.theme;s.theme=next;theme()
 if(persistLayout)persistLayout(next).catch(err=>{if(s.theme===next){s.theme=old;theme()}toast(String(err))})
 else save()
}
stage.onpointerdown=e=>{
 if(e.button!==0||!e.isPrimary||drag)return
 const el=e.target.closest('[data-index]');if(!el)return
 const resize=!!e.target.closest('.card-grip')
 if(draft){if(!screenEl.classList.contains('moving'))return}
 else if(!el.dataset.card||(!resize&&(!e.target.closest('h3')||e.target.closest('button'))))return
 e.preventDefault();stage.setPointerCapture(e.pointerId);selected=+el.dataset.index
 const box=measure(el)
 drag={el,x:e.clientX,y:e.clientY,old:draft||s.theme,box,resize,pointer:e.pointerId,grabX:e.clientX-box.x,grabY:e.clientY-box.y}
 if(draft)draw()
 else {window.xstarCardAlign?.begin(el);document.body.classList.add('adjusting');el.classList.add('dragging');el.dataset.dragging='true'}
}
stage.onpointermove=e=>{
 if(!drag||drag.pointer!==e.pointerId)return
 const {el,old,box,resize}=drag,b={...box},dx=(e.clientX-drag.x)/b.area.scale,dy=(e.clientY-drag.y)/b.area.scale
 if(!drag.next&&Math.hypot(dx,dy)<3)return
 if(draft){
  const align=v=>snap?Math.round(v/12)*12:v
  if(resize){b.w=Math.min(b.area.width-b.x,align(b.w+dx));b.h=Math.min(b.area.height-b.y,align(b.h+dy))}
  else {b.x=align(b.x+dx);b.y=align(b.y+dy)}
 }else{
  // Desktop cards share smart guides with every other visible card (including Todo widgets).
  const raw=resize?{x:b.x,y:b.y,w:b.w+dx,h:b.h+dy}:{x:b.x+dx,y:b.y+dy,w:b.w,h:b.h}
  const snapped=resize
   ?window.xstarCardAlign?.resize(el,raw,{w:210,h:132},{margin:0})
   :window.xstarCardAlign?.move(el,raw,{margin:0})
  if(snapped)Object.assign(b,snapped.rect)
  else if(resize){b.w=Math.max(210,Math.min(b.area.width-b.x,b.w+dx));b.h=Math.max(132,Math.min(b.area.height-b.y,b.h+dy))}
  else {b.x+=dx;b.y+=dy}
 }
 drag.next=setFrame(old,el,b);if(draft)draft=drag.next;place(drag.next)
}
function finishDrag(e,cancel=false){
 if(!drag||drag.pointer!==e.pointerId)return
 const {el,old,next,resize,box,grabX,grabY}=drag;drag=null;document.body.classList.remove('adjusting');el.classList.remove('dragging');delete el.dataset.dragging
 if(!draft)window.xstarCardAlign?.end(el)
 if(draft){if(cancel)draft=old;else remember(old);draw()}
 else if(!cancel&&next){
  const transfer=!resize&&cardsLayer&&window.xstarTransferCard
  if(transfer){
   const card=el.dataset.card||el.id||''
   const payload={cardId:card,frameCard:el.dataset.card||el.id||null,grabX,grabY,width:box.w,height:box.h,slotHeight:box.slotHeight,sourceScale:window.devicePixelRatio||1}
   Promise.resolve(window.xstarTransferCard(payload)).then(result=>{if(!result||!result.moved)desktopChange(next)}).catch(()=>desktopChange(next))
  }else desktopChange(next)
 }else theme()
}
stage.onpointercancel=e=>finishDrag(e,true)
stage.onlostpointercapture=e=>finishDrag(e)
stage.addEventListener('keydown',e=>{
 if(!draft&&e.target.matches('.card-grip')&&e.key.startsWith('Arrow')){
  e.preventDefault();const el=e.target.closest('section');desktopChange(setFrame(s.theme,el,stepFrame(el,{key:e.key,shiftKey:true})))
 }
})
function exportTheme(){let link=document.createElement('a');link.href=URL.createObjectURL(new Blob([JSON.stringify({version:1,theme:draft})],{type:'application/json'}));link.download=draft.name+'.xstar.json';link.click();setTimeout(()=>URL.revokeObjectURL(link.href),3000)}
function validatePack(data){
  const t={stroke:1,frames:{},photoFit:data.theme?.photo?1:0,iconRadius:24,iconInnerSize:72,iconInnerRadius:50,iconArtRadius:0,iconBg:0,iconBgColor:'#ffffff',...dockDefaults,...trayDockDefaults,...wallpaperDefaults,...data.theme,dockSize:data.theme?.dockSize??data.theme?.size??dockDefaults.dockSize,dockOpacity:data.theme?.dockOpacity??data.theme?.opacity??dockDefaults.dockOpacity,dockBlur:data.theme?.dockBlur??data.theme?.blur??dockDefaults.dockBlur,dockBorder:data.theme?.dockBorder??data.theme?.border??dockDefaults.dockBorder,dockShadow:data.theme?.dockShadow??data.theme?.shadow??dockDefaults.dockShadow},limits={layout:4,dock:3,dockDirection:2,dockLogo:2,trayDockEdge:3,trayDockStyle:4,wall:5,tint:4,style:7,font:2,icons:5,iconBg:4,motion:2,photoFit:photoModes.length-1,wallpaperMode:1,wallpaperOrder:1}
  // The shape picker no longer offers circle/square; both are the rounded
  // square at 50% and 0%. Migrate older themes so their look stays the same.
  if(t.icons===2){t.icons=4;t.iconRadius=50}
  else if(t.icons===3){t.icons=4;t.iconRadius=0}
  const dataImage=/^data:image\/(?:jpeg|png|webp|gif);base64,[a-z0-9+/]+=*$/i
  const libraryImage=/^http:\/\/wallpaper(?:-web)?\.localhost\/(?:(?:single\/[a-f0-9]{16,64}|folder\/[a-f0-9]{16,64}\/[A-Za-z0-9_-]+|we\/[a-f0-9]{16,64}\/[^\s"<>]+))$/
  const wallpaperImage=value=>dataImage.test(value)||libraryImage.test(value)
  const wallpaperSources=['builtin','single','folder','engine','file','local']
  const validateWallpaperBundle=raw=>{
   if(!raw||typeof raw!=='object'||Array.isArray(raw))throw Error()
   const bundle={...wallpaperFieldDefaults,...raw}
   if(typeof bundle.photo!=='string'||(bundle.photo&&!dataImage.test(bundle.photo))||typeof bundle.photoName!=='string'||bundle.photoName.length>255)throw Error()
   if(!Array.isArray(bundle.wallpapers)||bundle.wallpapers.length>300||!Number.isInteger(bundle.wallpaperInterval)||bundle.wallpaperInterval<3||bundle.wallpaperInterval>3600||typeof bundle.wallpaperFolder!=='string'||bundle.wallpaperFolder.length>260||typeof bundle.wallpaperFolderId!=='string'||bundle.wallpaperFolderId.length>128||typeof bundle.wallpaperSourceId!=='string'||bundle.wallpaperSourceId.length>128||bundle.wallpapers.some(v=>!v||typeof v.name!=='string'||v.name.length>255||!wallpaperImage(v.src)))throw Error()
   if(!Object.prototype.hasOwnProperty.call(raw,'wallpaperSource'))bundle.wallpaperSource=bundle.photo?'local':bundle.wallpapers.length?(bundle.wallpaperFolderId?'folder':'file'):'builtin'
   if(!wallpaperSources.includes(bundle.wallpaperSource))throw Error()
   for(const [key,min,max] of [['wall',0,5],['tint',0,4],['motion',0,2],['dim',0,80],['photoFit',0,photoModes.length-1],['wallpaperMode',0,1],['wallpaperOrder',0,1]])if(!Number.isInteger(bundle[key])||bundle[key]<min||bundle[key]>max)throw Error()
   return Object.fromEntries(wallpaperBundleKeys.map(key=>[key,bundle[key]]))
  }
  if(data.version!==1||!t||typeof t.name!=='string'||!t.name.trim()||t.name.length>28||typeof t.color!=='string'||!/^#[\da-f]{6}$/i.test(t.color)||typeof t.photo!=='string'||(t.photo&&!dataImage.test(t.photo))||typeof t.photoName!=='string'||t.photoName.length>255)throw Error()
  if(!Array.isArray(t.wallpapers)||t.wallpapers.length>300||!Number.isInteger(t.wallpaperInterval)||t.wallpaperInterval<3||t.wallpaperInterval>3600||typeof t.wallpaperFolder!=='string'||t.wallpaperFolder.length>260||typeof t.wallpaperFolderId!=='string'||t.wallpaperFolderId.length>128||typeof t.wallpaperSourceId!=='string'||t.wallpaperSourceId.length>128||t.wallpapers.some(v=>!v||typeof v.name!=='string'||v.name.length>255||!wallpaperImage(v.src)))throw Error()
  const hasWallpaperSource=data.theme&&typeof data.theme==='object'&&Object.prototype.hasOwnProperty.call(data.theme,'wallpaperSource')
  if(hasWallpaperSource&&!wallpaperSources.includes(t.wallpaperSource))throw Error()
  if(!hasWallpaperSource)t.wallpaperSource=t.photo?'local':t.wallpapers.length?(t.wallpaperFolderId?'folder':'file'):'builtin'
  if(!Number.isInteger(t.wallpaperScope)||t.wallpaperScope<0||t.wallpaperScope>1)throw Error()
  if(!t.monitorWallpapers||typeof t.monitorWallpapers!=='object'||Array.isArray(t.monitorWallpapers))throw Error()
  const monitorEntries=Object.entries(t.monitorWallpapers)
  if(monitorEntries.length>16)throw Error()
  const monitorWallpapers={}
  for(const [key,raw] of monitorEntries){
   if(!/^m[0-9a-f]{2,16}(?:-\d{1,4})?$/.test(key))throw Error()
   monitorWallpapers[key]=validateWallpaperBundle(raw)
  }
  t.monitorWallpapers=monitorWallpapers
 const barSections=['panel','tray','music','clock','bell']
if(!Array.isArray(t.trayDockOrder)||t.trayDockOrder.length!==barSections.length||new Set(t.trayDockOrder).size!==barSections.length||!t.trayDockOrder.every(v=>barSections.includes(v)))throw Error()
for(let [k,n] of Object.entries(limits))if(!Number.isInteger(t[k])||t[k]<0||t[k]>n)throw Error()
 for(let [k,[,min,max]] of Object.entries(fields)){
  if(k==='scale')continue
  if(k==='dockOffset'||k==='trayDockOffset'||k==='trayDockInset'){
   if(typeof t[k]!=='number'||!Number.isFinite(t[k])||t[k]<min||t[k]>max)throw Error()
   continue
  }
  if(!Number.isInteger(t[k])||t[k]<min||t[k]>max)throw Error()
 }
 if(typeof t.iconBgColor!=='string'||!/^#[\da-f]{6}$/i.test(t.iconBgColor))throw Error()
 if(typeof t.trayDockColor!=='string'||!/^#[\da-f]{6}$/i.test(t.trayDockColor))throw Error()
 if(!t.frames||Array.isArray(t.frames)||typeof t.frames!=='object')throw Error()
 for(const [key,values] of Object.entries(t.frames)){
  if(!/^[0-4](?:@[a-z0-9-]{1,24})?:[a-zA-Z0-9-]{1,60}$/.test(key)||!Array.isArray(values)||![4,5].includes(values.length)||!values.every((v,i)=>Number.isFinite(v)&&v>=0&&v<=(i<2?100:32768)))throw Error()
 }
 if(!Array.isArray(t.positions)||t.positions.length!==5||!t.positions.every(row=>Array.isArray(row)&&row.length===3&&row.every((v,j)=>Number.isFinite(v)&&(j===2?v>=70&&v<=125:v>=0&&v<=100))))throw Error()
  const kept={...Object.fromEntries(Object.keys(sets[0]).map(k=>[k,t[k]])),wallpapers:t.wallpapers,wallpaperMode:t.wallpaperMode,wallpaperInterval:t.wallpaperInterval,wallpaperOrder:t.wallpaperOrder,wallpaperFolder:t.wallpaperFolder,wallpaperFolderId:t.wallpaperFolderId,wallpaperSource:t.wallpaperSource,wallpaperSourceId:t.wallpaperSourceId,wallpaperScope:t.wallpaperScope,monitorWallpapers:t.monitorWallpapers}
  // The Dock's dragged position is not part of the style schema, but it must
  // survive a preview or an applied theme. Otherwise the next dock resize
  // falls back to the edge anchor and the dock jumps.
  for(const k of ['dockX','dockY'])if(Number.isFinite(t[k]))kept[k]=t[k]
  for(const k of ['trayDockX','trayDockY','trayDockTopMode'])if(Number.isFinite(t[k]))kept[k]=t[k]
  return kept
}
async function loadFile(e){
 const input=e.target
 const files=[...input.files];input.value=''
 const f=files[0];if(!f)return
 const original=draft
 try{
   if(f.size>24*1024*1024)throw Error()
   if(input.id!=='uploadSet')return
   const pack=validatePack(JSON.parse(await f.text()))
   if(pack.photo){const img=new Image();img.src=pack.photo;await img.decode()}
   if(original!==draft)return
   change(pack);toast('已载入主题，可另存为我的主题')
 }catch{toast('请检查文件格式或缩小文件后重试')}
}

// Ambient wallpaper motion. The old CSS backgrounds scrolled a repeating dot
// pattern across the screen, which read as a moving texture. These effects
// render softly on a canvas instead: "星尘" is a field of independently
// twinkling, slowly drifting depth-layered motes, and "光晕" is a set of very
// slow, blurred colour clouds derived from the active accent.
const motionMedia=window.matchMedia?.('(prefers-reduced-motion: reduce)')
const motion={wanted:0,mode:0,raf:0,last:0,clock:0,w:0,h:0,dpr:1,accent:'',accentRgb:[186,171,255],stars:[],glow:[],glowPalette:[],sprites:new Map(),canvas:null,ctx:null,ready:false}
function motionHost(){return document.querySelector('#motion')}
function motionCanvas(){
 const host=motionHost();if(!host)return null
 if(!motion.canvas||motion.canvas.parentElement!==host){
  host.textContent=''
  const canvas=document.createElement('canvas');canvas.setAttribute('aria-hidden','true')
  host.appendChild(canvas);motion.canvas=canvas;motion.ctx=canvas.getContext('2d')
 }
 return motion.canvas
}
function motionAccent(){
 const value=getComputedStyle(document.body).getPropertyValue('--accent').trim()||'#baabff'
 const match=/^#([\da-f]{6})$/i.exec(value)
 if(!match)return [186,171,255]
 const n=parseInt(match[1],16);return [(n>>16)&255,(n>>8)&255,n&255]
}
function rgbToHsl([r,g,b]){
 r/=255;g/=255;b/=255
 const max=Math.max(r,g,b),min=Math.min(r,g,b),l=(max+min)/2,d=max-min
 if(!d)return [0,0,l]
 const s=d/(1-Math.abs(2*l-1))
 const h=max===r?((g-b)/d+(g<b?6:0)):max===g?((b-r)/d+2):((r-g)/d+4)
 return [h*60,s,l]
}
function hslToRgb(h,s,l){
 h=((h%360)+360)%360/360
 const q=l<.5?l*(1+s):l+s-l*s,p=2*l-q
 const f=t=>{t=(t+1)%1;return t<1/6?p+(q-p)*6*t:t<.5?q:t<2/3?p+(q-p)*(2/3-t)*6:p}
 return [Math.round(f(h+1/3)*255),Math.round(f(h)*255),Math.round(f(h-1/3)*255)]
}
function glowPalette(){
 const base=motion.accentRgb||motionAccent()
 const [h,s,l]=rgbToHsl(base)
 const sat=Math.max(.42,Math.min(.9,s))
 const light=Math.max(.54,Math.min(.7,l||.68))
 return [
  {color:base,alpha:.34},
  {color:hslToRgb(h+24,sat,light),alpha:.24},
  {color:hslToRgb(h-30,sat,light),alpha:.22},
  {color:hslToRgb(h+180,sat*.72,light),alpha:.12}
 ]
}
function starSprite(color){
 const key=color.join(',')
 if(motion.sprites.has(key))return motion.sprites.get(key)
 const size=96,canvas=document.createElement('canvas');canvas.width=canvas.height=size
 const g=canvas.getContext('2d'),[r,gg,b]=color
 const grad=g.createRadialGradient(size/2,size/2,0,size/2,size/2,size/2)
 grad.addColorStop(0,'rgba(255,255,255,1)')
 grad.addColorStop(.1,`rgba(${Math.min(255,r+55)},${Math.min(255,gg+55)},${Math.min(255,b+55)},.95)`)
 grad.addColorStop(.28,`rgba(${r},${gg},${b},.42)`)
 grad.addColorStop(.62,`rgba(${r},${gg},${b},.1)`)
 grad.addColorStop(1,`rgba(${r},${gg},${b},0)`)
 g.fillStyle=grad;g.fillRect(0,0,size,size)
 motion.sprites.set(key,canvas);return canvas
}
function starPalette(){
 const [r,g,b]=motion.accentRgb||motionAccent()
 const tint=[Math.round(r*.68+255*.32),Math.round(g*.68+255*.32),Math.round(b*.68+255*.32)]
 return [[232,241,255],tint,[255,226,190]]
}
function initStars(){
 const rand=(()=>{let seed=90210;return()=> (seed=seed*16807%2147483647)/2147483647})()
 const area=Math.max(1,(motion.w||innerWidth)*(motion.h||innerHeight))
 const count=Math.round(Math.max(44,Math.min(120,area/15500)))
 motion.stars=[]
 for(let i=0;i<count;i++){
  const depth=.28+rand()*.72
  motion.stars.push({
   x:rand(),y:rand(),depth,
   size:.68+(rand()**2)*2.5,
   alpha:.32+rand()*.58,
   phase:rand()*Math.PI*2,
   twinkle:.35+rand()*1.25,
   sway:.7+rand()*2.6,
   swayFreq:.06+rand()*.14,
   vx:(3+rand()*7)*depth,
   vy:-(1.5+rand()*4.5)*depth,
   color:rand()<.48?0:rand()<.72?1:2,
   bokeh:rand()<.07
  })
 }
}
function initGlow(){
 motion.glow=[
  {cx:.26,cy:.42,ax:.17,ay:.12,sx:.052,sy:.041,px:.6,py:2.1,rad:.34,breath:.075,pb:.2,weight:0},
  {cx:.74,cy:.38,ax:.15,ay:.16,sx:.044,sy:.063,px:2.7,py:.4,rad:.38,breath:.06,pb:1.7,weight:1},
  {cx:.56,cy:.68,ax:.18,ay:.11,sx:.038,sy:.049,px:4.2,py:1.2,rad:.32,breath:.055,pb:3.1,weight:2},
  {cx:.42,cy:.56,ax:.2,ay:.15,sx:.061,sy:.035,px:1.5,py:4.4,rad:.28,breath:.07,pb:4.6,weight:3}
 ]
}
function resizeMotion(){
 const canvas=motionCanvas();if(!canvas)return
 const w=innerWidth,h=innerHeight
 if(!w||!h)return
 motion.w=w;motion.h=h
 if(motion.mode===2){
  // Render the blurred glow at low resolution; the browser upsamples it and
  // the CSS blur melts any seams, keeping 60fps at large monitor sizes.
  canvas.width=Math.max(96,Math.round(w*.28));canvas.height=Math.max(64,Math.round(h*.28))
  canvas.style.filter='blur(34px)';canvas.style.transform='scale(1.12)';canvas.style.mixBlendMode='screen'
 }else{
  motion.dpr=Math.min(2,window.devicePixelRatio||1)
  canvas.width=Math.max(1,Math.round(w*motion.dpr));canvas.height=Math.max(1,Math.round(h*motion.dpr))
  canvas.style.filter='none';canvas.style.transform='none';canvas.style.mixBlendMode='normal'
 }
}
function drawStars(dt){
 const m=motion,ctx=m.ctx,canvas=m.canvas
 const t=m.clock
 ctx.setTransform(m.dpr,0,0,m.dpr,0,0)
 ctx.clearRect(0,0,m.w,m.h)
 ctx.globalCompositeOperation='lighter'
 const palette=starPalette()
 for(const p of m.stars){
  p.x+=p.vx*dt/m.w
  p.y+=p.vy*dt/m.h
  if(p.x>1.045)p.x-=1.09
  if(p.x<-.045)p.x+=1.09
  if(p.y<-.045)p.y+=1.09
  if(p.y>1.045)p.y-=1.09
  const wave=.5+.5*Math.sin(t*p.twinkle+p.phase)
  const slow=.72+.28*Math.sin(t*p.twinkle*.31+p.phase*1.7)
  const alpha=Math.min(.95,p.alpha*(.32+.68*wave)*slow)
  const x=p.x*m.w+Math.sin(t*p.swayFreq+p.phase)*p.sway
  const y=p.y*m.h+Math.cos(t*p.swayFreq*.83+p.phase*1.3)*p.sway*.5
  const renderSize=(p.bokeh?p.size*11:p.size*6.4)*(.85+.15*wave)
  ctx.globalAlpha=alpha
  ctx.drawImage(starSprite(palette[p.color]),x-renderSize/2,y-renderSize/2,renderSize,renderSize)
 }
 ctx.globalAlpha=1
 ctx.globalCompositeOperation='source-over'
}
function drawGlow(dt){
 const m=motion,ctx=m.ctx
 if(!m.glowPalette.length)m.glowPalette=glowPalette()
 const t=m.clock
 const w=m.canvas.width,h=m.canvas.height
 ctx.setTransform(1,0,0,1,0,0)
 ctx.clearRect(0,0,w,h)
 ctx.globalCompositeOperation='source-over'
 for(const blob of m.glow){
  const palette=m.glowPalette[blob.weight]
  const x=(blob.cx+Math.sin(t*blob.sx+blob.px)*blob.ax+Math.sin(t*blob.sx*2.1+blob.py)*blob.ax*.34)*w
  const y=(blob.cy+Math.cos(t*blob.sy+blob.py)*blob.ay+Math.sin(t*blob.sy*1.7+blob.px)*blob.ay*.3)*h
  const radius=Math.max(w,h)*blob.rad*(.9+.1*Math.sin(t*blob.breath+blob.pb))
  const alpha=palette.alpha*(.72+.28*Math.sin(t*blob.breath*.73+blob.pb*1.6))
  const [r,g,b]=palette.color
  const grad=ctx.createRadialGradient(x,y,0,x,y,radius)
  grad.addColorStop(0,`rgba(${r},${g},${b},${alpha})`)
  grad.addColorStop(.38,`rgba(${r},${g},${b},${alpha*.52})`)
  grad.addColorStop(.72,`rgba(${r},${g},${b},${alpha*.15})`)
  grad.addColorStop(1,`rgba(${r},${g},${b},0)`)
  ctx.fillStyle=grad
  ctx.fillRect(x-radius,y-radius,radius*2,radius*2)
 }
 ctx.globalCompositeOperation='source-over'
}
function motionTick(now){
 const m=motion
 if(!m.mode||motionMedia?.matches||document.body.classList.contains('native-panel')){m.raf=0;return}
 if(innerWidth!==m.w||innerHeight!==m.h)resizeMotion()
 const dt=Math.min(.05,(now-(m.last||now))/1000);m.last=now
 if(!m.w||!m.h){m.raf=requestAnimationFrame(motionTick);return}
 const accent=motionAccent(),accentKey=accent.join(',')
 if(accentKey!==m.accent){
  m.accent=accentKey;m.accentRgb=accent;m.sprites.clear();m.glowPalette=glowPalette()
 }
 m.clock+=dt
 if(m.mode===1)drawStars(dt);else drawGlow(dt)
 m.raf=requestAnimationFrame(motionTick)
}
function applyMotion(){
 const m=motion,host=motionHost()
 const reduce=!!motionMedia?.matches
 const panel=document.body.classList.contains('native-panel')
 const mode=reduce||panel?0:m.wanted
 if(host){host.dataset.active=mode>0?'1':'0';host.dataset.mode=String(mode)}
 if(m.wanted===1&&!m.stars.length)initStars()
 if(m.wanted===2&&!m.glow.length)initGlow()
 if(mode===m.mode&&(mode===0||m.raf))return
 m.mode=mode
 cancelAnimationFrame(m.raf);m.raf=0
 if(!mode){
  if(m.ctx&&m.canvas){m.ctx.setTransform(1,0,0,1,0,0);m.ctx.clearRect(0,0,m.canvas.width,m.canvas.height)}
  return
 }
 motionCanvas();m.w=0;m.h=0;m.last=0;m.sprites.clear()
 if(!m.ready){
  m.ready=true
  window.addEventListener('resize',()=>{if(m.mode)resizeMotion()})
  motionMedia?.addEventListener?.('change',applyMotion)
  document.addEventListener('visibilitychange',()=>{if(!document.hidden&&m.mode&&!m.raf){m.last=0;m.raf=requestAnimationFrame(motionTick)}})
 }
 resizeMotion()
 m.raf=requestAnimationFrame(motionTick)
}
function setMotion(mode){
 motion.wanted=Math.max(0,Math.min(2,Number(mode)||0))
 applyMotion()
}
render();theme();if(location.hash==='#studio')studio()
