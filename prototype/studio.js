const workshop=$('#workshop'),screenEl=$('#screen'),stage=$('#stage')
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
const trayDockDefaults={trayDockEdge:0,trayDockStyle:0,trayDockColor:'#b9a8ff',trayDockSize:36,trayDockOpacity:92,trayDockBlur:24,trayDockRadius:20,trayDockBorder:20,trayDockShadow:36,trayDockGap:4,trayDockOffset:100,trayDockInset:12}
const wallpaperDefaults={wallpapers:[],wallpaperMode:0,wallpaperInterval:12,wallpaperOrder:0,wallpaperFolder:'',photoName:''}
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
let tab=0,mine=false,selected=0,snap=true,undo=[],redo=[],before,drag,renaming=-1,wallpaperTimer=0,wallpaperTimerKey='',wallpaperIndex=0
const equal=(a,b)=>JSON.stringify(a)===JSON.stringify(b)
const clamp=(v,min,max)=>Math.min(max,Math.max(min,v))
function theme(){
  const t=draft||s.theme,body=document.body
 const vertical=t.dockDirection===2||(!t.dockDirection&&t.dock>=2)
 Object.assign(body.dataset,{layout:t.layout,style:t.style,dock:t.dock,dockLogo:t.dockLogo??0,font:t.font,icons:t.icons,iconBg:t.iconBg??0,vertical:String(vertical)})
 body.classList.toggle('components-clear',(t.opacity??0)<=0)
 document.querySelector('#desk footer')?.classList.toggle('clear',(t.dockOpacity??0)<=0)
 const vars={accent:t.color,opacity:t.opacity+'%',blur:t.blur+'px',radius:t.radius+'px',edge:t.border+'%',shade:t.shadow+'%',size:t.size+'px','icon-size':(t.size??37)+'px','icon-radius':(t.iconRadius??24)+'%','icon-inner-scale':(t.iconInnerSize??72)/100,'icon-inner-radius':(t.iconInnerRadius??50)+'%','icon-art-radius':(t.iconArtRadius??0)+'%','icon-bg-color':t.iconBgColor||'#ffffff',stroke:(t.stroke??1)+'px','dock-size':(t.dockSize??t.size)+'px','dock-opacity':(t.dockOpacity??t.opacity)+'%','dock-blur':(t.dockBlur??t.blur??20)+'px','dock-border':(t.dockBorder??t.border??30)+'%','dock-shadow':(t.dockShadow??t.shadow??20)+'%','dock-gap':(t.dockGap??6)+'px','dock-inset':(t.dockInset??16)+'px','dock-offset-pct':(t.dockOffset??50)+'%'}
 for(const [k,v] of Object.entries(vars))body.style.setProperty('--'+k,v)
 body.style.setProperty('--dock-fraction',(t.dockOffset??50)/100)
  const wall=$('#wall'),old=wall.firstElementChild
  const wallpapers=Array.isArray(t.wallpapers)&&t.wallpapers.length?t.wallpapers:(t.photo?[{src:t.photo,name:'本地图片'}]:[])
  const current=wallpapers.length?wallpapers[wallpaperIndex%wallpapers.length]:null
  if(current){
   let img=old
   if(old.tagName!=='IMG'||old.getAttribute('src')!==current.src){img=new Image();img.alt='';img.src=current.src;old.replaceWith(img)}
   img.style.objectFit=photoModes[t.photoFit??1][1]
  }
  else if(old!==getWall(t.wall))old.replaceWith(getWall(t.wall))
  const timerKey=JSON.stringify([wallpapers.map(v=>v.src),t.wallpaperMode,t.wallpaperInterval,t.wallpaperOrder])
  if(timerKey!==wallpaperTimerKey){clearInterval(wallpaperTimer);wallpaperTimerKey=timerKey;wallpaperIndex=0;if(wallpapers.length>1&&t.wallpaperMode===1)wallpaperTimer=window.setInterval(()=>{wallpaperIndex=t.wallpaperOrder===1?Math.floor(Math.random()*wallpapers.length):(wallpaperIndex+1)%wallpapers.length;theme()},Math.max(3,t.wallpaperInterval||12)*1000)}
 wall.style.filter=`${filters[t.tint]==='none'?'':filters[t.tint]} brightness(${100-t.dim}%)`
 wall.dataset.motion=t.motion
  setMotion(t.motion)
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
const frameKey=(t,el)=>`${t.layout}:${el.dataset.card||el.id||el.dataset.index}`
function position(t,i){return t.positions[i]||[20+((i-5)%4)*20,40+Math.floor((i-5)/4)*24,100]}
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
   el.style.cssText=`left:${left}%;top:${top}%;width:${width}px;height:${height}px;--frame-x:-${left}%;--frame-y:-${top}%;transform:translate(var(--frame-x),var(--frame-y))`
  }else el.style.cssText=free?`left:${x}%;top:${y}%;transform:translate(-${x}%,-${y}%) scale(${k/100});transform-origin:${x}% ${y}%`:''
 }
}
function refresh(){
 theme()
 $('#back').disabled=!undo.length;$('#forward').disabled=!redo.length
}
function remember(old){if(!equal(old,draft)){undo.push(old);if(undo.length>50)undo.shift();redo=[]}}
function change(patch){
  const old=draft,next={...draft,...patch}
  if(['trayDockEdge','trayDockOffset','trayDockInset'].some(k=>k in patch)){delete next.trayDockX;delete next.trayDockY;delete next.trayDockTopMode}
  draft=next;remember(old);draw()
}
function travel(from,to){if(!from.length)return;to.push(draft);draft=from.pop();draw()}
function studio(startTab=0){
  dlg.close();draft=structuredClone(s.theme);undo=[];redo=[];mine=false;tab=startTab;before=drag=null;selected=blocks().find(([el])=>el.textContent)?.[1]??0
 document.querySelectorAll('#desk button').forEach(b=>b.disabled=true)
 document.body.classList.add('editing');workshop.hidden=false
  workshop.innerHTML=`<div id="bar"><div class="brand">${icon('palette')}<b>主题工坊</b><span class="live">修改即时生效</span></div><div class="tools"><button id="back" data-do="undo" title="撤销 Ctrl Z">${icon('undo-2')}</button><button id="forward" data-do="redo" title="重做 Ctrl Y">${icon('redo-2')}</button></div><div class="bar-actions"><button data-do="name" title="另存为主题">${icon('bookmark')}<span>另存为</span></button><button data-do="exit" class="ghost">取消</button><button data-do="apply" class="primary">${icon('check')}应用主题</button></div></div>
 <div id="studioBody"><aside id="library"><div id="libraryHead"><span>主题库</span><div><button data-do="import" title="导入主题包">${icon('upload')}</button><button data-do="export" title="导出当前主题包">${icon('download')}</button></div></div><div id="gallery"></div></aside><section id="inspector"><div id="tabs"></div><div id="params"></div><div id="studioFoot"><button data-do="reset">${icon('rotate-ccw')}恢复默认</button><span>调整会立即生效，应用后才保存</span></div></section></div>
  <input hidden type="file" id="uploadPhoto" accept="image/jpeg,image/png,image/webp,image/gif"><input hidden type="file" id="uploadFolder" webkitdirectory directory multiple accept="image/jpeg,image/png,image/webp,image/gif"><input hidden type="file" id="uploadSet" accept=".json"></input>`
  $('#uploadPhoto').onchange=loadFile;$('#uploadFolder').onchange=loadFile;$('#uploadSet').onchange=loadFile
 draw();$('#tabs button[aria-pressed=true]')?.focus()
}
function leave(apply){
  if(apply){s.theme=draft;save()}
  else if(draft){
   const restored=structuredClone(s.theme)
   if(typeof broadcastThemeNow==='function')broadcastThemeNow(restored)
   else window.dispatchEvent(new CustomEvent('xstar-theme-preview',{detail:restored}))
  }
  draft=null;workshop.hidden=true;workshop.innerHTML='';document.body.classList.remove('editing');stage.style.cssText=screenEl.style.cssText='';render();theme();$('#desk [data-action="launcher"]')?.focus()
}
const control=(cmd,label,active=false,title='')=>`<button data-do="${cmd}" aria-pressed="${active}" ${title?`aria-label="${title}" title="${title}"`:''}>${label}</button>`
const groupTitle=(title,value='')=>`<h4>${title}<span>${value}</span></h4>`
const groupOptions=(key,arr,cls='')=>`<div class="picks ${cls}">${arr.map((v,i)=>control(key+':'+i,v,draft[key]===i)).join('')}</div>`
function thumbnail(t){
 const local=Array.isArray(t.wallpapers)&&t.wallpapers.length?t.wallpapers[0].src:t.photo
 const fit=local?photoModes[t.photoFit??1][1]:'cover'
 return `<img style="filter:${filters[t.tint]};object-fit:${fit}" alt="" src="${local||proof(t.wall)}">`
}
function range(key,label){let [text,min,max,unit]=fields[key],v=key==='scale'?draft.positions[selected][2]:draft[key];label=label||text;return `<label class="slider">${label}<input aria-label="${label}" data-val="${key}" type="range" min="${min}" max="${max}" value="${v}"><span>${v}${unit}</span></label>`}
function panel(){
 const t=draft
 const shapedIcon=t.icons===2||t.icons===3||t.icons===4,layeredIcon=t.icons===5,tileIcon=shapedIcon||layeredIcon,iconBg=t.iconBg??0
 const iconChoices=[['原色',0],['单色',1],['圆角方形',4],['双层',5]],iconActive=v=>t.icons===v||(v===4&&(t.icons===2||t.icons===3))
 if(tab===0)return groupTitle('整体色调',themes[colors.indexOf(t.color)]||'自定义')+`<div class="tones">${colors.map((v,i)=>control('color:'+i,`<i style="background:${v}"></i>`,v===t.color,themes[i])).join('')}</div><label class="custom"><input type="color" aria-label="自定义主题色" data-val="color" value="${t.color}"><span>${t.color.toUpperCase()}</span>${icon('pipette')}</label>`+
 groupTitle('设计风格')+groupOptions('style',styles.map((v,i)=>`<i class="sample sample${i}">${icon(['layers','terminal','cloud','zap','droplets','minus','settings','scan'][i])}</i>${v}`),'samples')+groupTitle('桌面字体')+groupOptions('font',['系统','等宽','衬线'])+groupTitle('应用图标')+`<div class="picks">${iconChoices.map(([label,value])=>control('icons:'+value,label,iconActive(value))).join('')}</div>`+range('size',layeredIcon?'外层大小':'图标大小')+range('iconArtRadius')+(layeredIcon?range('iconRadius','外层圆角')+range('iconInnerSize')+range('iconInnerRadius'):shapedIcon?range('iconRadius'):'')+(tileIcon?groupTitle('图标背景')+groupOptions('iconBg',['跟随主题','透明','液态玻璃','深色玻璃','自定义'])+(iconBg===4?`<label class="custom" style="--swatch:${t.iconBgColor||'#ffffff'}"><input type="color" aria-label="图标背景颜色" data-val="iconBgColor" value="${t.iconBgColor||'#ffffff'}"><span>${(t.iconBgColor||'#ffffff').toUpperCase()}</span>${icon('pipette')}</label>`:''):'')
    if(tab===3){
   const verticalDock=draft.dockDirection===2||(!draft.dockDirection&&draft.dock>=2)
   const logoPosition=verticalDock?['顶部','中间','底部']:['左边','中间','右边']
   return groupTitle('位置与排列')+`<div class="picks">${control('dockDirection:1','横向',!verticalDock)}${control('dockDirection:2','纵向',verticalDock)}</div>`+
   groupTitle('LOGO 位置')+groupOptions('dockLogo',logoPosition)+
   groupTitle('Dock 外观')+range('dockSize')+range('dockGap')+range('dockRadius')+range('dockOpacity')+range('dockBlur')+range('dockBorder')+range('dockShadow')+
   `<div class="picks">${control('dockReset','恢复 Dock 默认值')}</div><p>拖动桌面 Dock 可自由调整位置。这里独立设置桌面 Dock 的排列方向、图标、圆角、背景、描边与阴影，不影响桌面组件；不透明度只控制背景，为 0 时仍可按「Dock 描边」独立显示边框。图标样式在「外观 → 应用图标」中调整。开启独立任务栏时，桌面 Dock 暂时隐藏。</p>`
  }
  if(tab===4)return groupTitle('托盘 Dock 外观')+groupOptions('trayDockStyle',['深色玻璃','液态玻璃','极简墨色','霓虹光晕','浅色玻璃'])+`<label class="custom" style="--swatch:${t.trayDockColor||'#b9a8ff'}"><input type="color" aria-label="托盘主题色" data-val="trayDockColor" value="${t.trayDockColor||'#b9a8ff'}"><span>${(t.trayDockColor||'#b9a8ff').toUpperCase()}</span>${icon('pipette')}</label>`+range('trayDockSize')+range('trayDockGap')+range('trayDockRadius')+range('trayDockOpacity')+range('trayDockBlur')+range('trayDockBorder')+range('trayDockShadow')+
   `<div class="picks">${control('trayDockReset','恢复托盘 Dock 默认值')}</div><p>托盘 Dock 只显示你固定的图标，其余图标在展开面板中查看；拖动 Dock 上的固定图标可调整顺序。不透明度只控制背景，为 0 时仍可按「托盘描边」独立显示边框。拖动托盘 Dock 可自由移动，位置会自动保留。</p>`
  if(tab===1){
   const local=t.wallpapers||[]
   const single=!local.length&&t.photo?{src:t.photo,name:t.photoName||'本地图片',single:true}:null
   const entries=local.length?local.map((v,i)=>({...v,index:i})):single?[{...single,index:0}]:[]
   const currentIndex=local.length?wallpaperIndex%local.length:0
   const fitOptions=(t.photo||local.length)?groupTitle('图片显示方式')+groupOptions('photoFit',photoModes.map(m=>m[0]))+`<p>${photoModes[t.photoFit??1][2]}</p>`:''
   const queue=entries.length?`<div class="wall-queue">${entries.map(v=>`<div class="wall-item${v.index===currentIndex?' active':''}"><img src="${v.src}" alt=""><span title="${esc(v.name||'图片')}">${esc(v.name||'图片')}</span>${v.single?'':`<button data-do="wallPick:${v.index}" aria-label="预览 ${esc(v.name||'图片')}" title="设为当前显示">${icon('eye')}</button>`}<button data-do="${v.single?'wallRemoveSingle':'wallRemove:'+v.index}" aria-label="移除图片" title="移除">${icon('x')}</button></div>`).join('')}</div>`:''
   const source=local.length?`${local.length} 张图片`:t.photo?(t.photoName||'单张本地图片'):wallNames[t.wall]
   const carousel=local.length?groupOptions('wallpaperOrder',['按顺序','随机播放'])+range('wallpaperInterval'):'<p>选择文件夹后，可设置图片轮播顺序和切换时间。</p>'
   return groupTitle('壁纸来源',source)+
    `<div class="picks wall-actions">${control('photo',icon('image-plus')+'添加图片')}${control('folder',icon('folder-open')+'添加文件夹')}${control('wallClear',icon('trash-2')+'清除本地壁纸')}</div>`+
    queue+fitOptions+groupTitle('文件夹轮播')+
    `<div class="picks">${control('wallpaperMode:0','单张显示',t.wallpaperMode!==1)}${control('wallpaperMode:1','自动轮播',t.wallpaperMode===1)}</div>`+
    carousel+groupTitle('动态效果','壁纸上的轻量氛围动画')+groupOptions('motion',['静止','星尘','光晕'])+`<p>${['关闭动态效果，只保留静态壁纸。','微光星尘在壁纸上缓慢漂浮、明灭，像夜色中的浮尘。','柔和的多层光晕缓慢游走、呼吸，随主题色生成极光般的氛围。'][t.motion]||''}</p>`+range('dim')+groupTitle('壁纸着色')+groupOptions('tint',['原图','冰蓝','松石','琥珀','灰度'],'wrap')
  }
  return groupTitle('组件外观',styles[t.style])+['opacity','blur','radius','stroke','border','shadow'].map(key=>range(key)).join('')+`<div class="picks">${control('defaults',icon('rotate-ccw')+'恢复当前风格参数')}</div><p>这里只调整桌面组件（时钟、卡片等）；桌面 Dock 与托盘 Dock 的外观请在各自的「桌面 Dock」「托盘 Dock」页签中独立设置。不透明度只控制组件背景，边框由「描边强度」独立控制。</p>`
}
function gallery(){let arr=mine?s.saved:sets
 return `<div class="collection">${control('sets','精选主题',!mine)}${control('mine','我的主题 '+s.saved.length,mine)}</div><div class="theme-grid">${arr.map((t,i)=>`<div class="theme-card">${control('choose:'+i,`<span class="theme-thumb">${thumbnail(t)}</span><span class="theme-name">${esc(t.name)}</span>`,equal(draft,t))}${mine?`<div class="theme-actions">${control('rename:'+i,icon('pencil'),false,'重命名')}${control('delete:'+i,icon('trash-2'),false,'删除')}</div>`:''}</div>`).join('')||`<button class="theme-empty" data-do="name">${icon('plus')}另存当前主题</button>`}</div>`
}
function draw(){
 let active=document.activeElement.dataset.do
 $('#gallery').innerHTML=gallery()
 $('#tabs').innerHTML=['外观','壁纸','细调','桌面 Dock','托盘 Dock'].map((v,i)=>control('tab:'+i,icon(['palette','image','sliders-horizontal','panel-bottom','layers'][i])+v,tab===i)).join('')
 theme()
 $('#params').innerHTML=panel();lucide.createIcons({root:workshop});refresh()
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
  case 'tab':tab=i;$('#params').scrollTop=0;break
 case 'mine':case 'sets':mine=key==='mine';$('#gallery').scrollTop=0;break
 case 'choose':return change((mine?s.saved:sets)[i])
 case 'style':return change({style:i,...material(i)})
 case 'color':return change({color:colors[i]})
  case 'wall':return change({wall:i,photo:'',photoName:'',wallpapers:[],wallpaperMode:0,wallpaperFolder:'',tint:0})
  case 'photo':return $('#uploadPhoto').click()
  case 'folder':return $('#uploadFolder').click()
  case 'wallClear':return change({photo:'',photoName:'',wallpapers:[],wallpaperMode:0,wallpaperFolder:''})
  case 'wallRemoveSingle':return change({photo:'',photoName:'',wallpaperMode:0})
  case 'wallRemove':{const list=[...(draft.wallpapers||[])];list.splice(i,1);wallpaperIndex=0;return change({wallpapers:list,wallpaperMode:list.length?draft.wallpaperMode:0,wallpaperFolder:list.length?draft.wallpaperFolder:'',photo:list.length?draft.photo:'',photoName:list.length?draft.photoName:''})}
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
 const k=e.target.dataset.val;if(!k)return
  before??=draft;const textual=k==='color'||k==='iconBgColor'||k==='trayDockColor',value=textual?e.target.value:+e.target.value
 const next={...draft,[k]:value}
 if(['trayDockEdge','trayDockOffset','trayDockInset'].includes(k)){delete next.trayDockX;delete next.trayDockY;delete next.trayDockTopMode}
 draft=next
 e.target.nextElementSibling.textContent=textual?value.toUpperCase():value+fields[k][3];if(k==='iconBgColor'||k==='trayDockColor')e.target.closest('.custom')?.style.setProperty('--swatch',value);refresh()
}
workshop.onchange=e=>{if(before&&(e.target.dataset.val||e.target.dataset.frame)){remember(before);before=null;draw()}}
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
 drag={el,x:e.clientX,y:e.clientY,old:draft||s.theme,box:measure(el),resize,pointer:e.pointerId}
 if(draft)draw()
 else {document.body.classList.add('adjusting');el.classList.add('dragging');el.dataset.dragging='true'}
}
stage.onpointermove=e=>{
 if(!drag||drag.pointer!==e.pointerId)return
 const {el,old,box,resize}=drag,b={...box},dx=(e.clientX-drag.x)/b.area.scale,dy=(e.clientY-drag.y)/b.area.scale
 if(!drag.next&&Math.hypot(dx,dy)<3)return
 const align=v=>draft&&snap?Math.round(v/12)*12:v
 if(resize){b.w=Math.min(b.area.width-b.x,align(b.w+dx));b.h=Math.min(b.area.height-b.y,align(b.h+dy))}
 else {b.x=align(b.x+dx);b.y=align(b.y+dy)}
 drag.next=setFrame(old,el,b);if(draft)draft=drag.next;place(drag.next)
}
function finishDrag(e,cancel=false){
 if(!drag||drag.pointer!==e.pointerId)return
 const {el,old,next}=drag;drag=null;document.body.classList.remove('adjusting');el.classList.remove('dragging');delete el.dataset.dragging
 if(draft){if(cancel)draft=old;else remember(old);draw()}
 else if(!cancel&&next)desktopChange(next);else theme()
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
  const image=/^data:image\/(?:jpeg|png|webp|gif);base64,[a-z0-9+/]+=*$/i
  if(data.version!==1||!t||typeof t.name!=='string'||!t.name.trim()||t.name.length>28||typeof t.color!=='string'||!/^#[\da-f]{6}$/i.test(t.color)||typeof t.photo!=='string'||(t.photo&&!image.test(t.photo))||typeof t.photoName!=='string'||t.photoName.length>255)throw Error()
  if(!Array.isArray(t.wallpapers)||t.wallpapers.length>80||!Number.isInteger(t.wallpaperInterval)||t.wallpaperInterval<3||t.wallpaperInterval>3600||typeof t.wallpaperFolder!=='string'||t.wallpaperFolder.length>260||t.wallpapers.some(v=>!v||typeof v.name!=='string'||v.name.length>255||!image.test(v.src)))throw Error()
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
  if(!/^[0-4]:[a-zA-Z0-9-]{1,60}$/.test(key)||!Array.isArray(values)||![4,5].includes(values.length)||!values.every((v,i)=>Number.isFinite(v)&&v>=0&&v<=(i<2?100:32768)))throw Error()
 }
 if(!Array.isArray(t.positions)||t.positions.length!==5||!t.positions.every(row=>Array.isArray(row)&&row.length===3&&row.every((v,j)=>Number.isFinite(v)&&(j===2?v>=70&&v<=125:v>=0&&v<=100))))throw Error()
  const kept={...Object.fromEntries(Object.keys(sets[0]).map(k=>[k,t[k]])),wallpapers:t.wallpapers,wallpaperMode:t.wallpaperMode,wallpaperInterval:t.wallpaperInterval,wallpaperOrder:t.wallpaperOrder,wallpaperFolder:t.wallpaperFolder}
  // The Dock's dragged position is not part of the style schema, but it must
  // survive a preview or an applied theme. Otherwise the next dock resize
  // falls back to the edge anchor and the dock jumps.
  for(const k of ['dockX','dockY'])if(Number.isFinite(t[k]))kept[k]=t[k]
  for(const k of ['trayDockX','trayDockY','trayDockTopMode'])if(Number.isFinite(t[k]))kept[k]=t[k]
  return kept
}
const IMAGE_TYPES=['image/jpeg','image/png','image/webp','image/gif']
const MIME_BY_EXT={jpg:'image/jpeg',jpeg:'image/jpeg',png:'image/png',webp:'image/webp',gif:'image/gif'}
function imageType(file){
 const type=(file.type||'').toLowerCase()
 if(IMAGE_TYPES.includes(type))return type
 const ext=(file.name.split('.').pop()||'').toLowerCase()
 return MIME_BY_EXT[ext]||''
}
function readWallpaper(file){
 return new Promise((resolve,reject)=>{
  const typed=file.type?file:new File([file],file.name,{type:imageType(file)})
  const r=new FileReader();r.onload=()=>resolve(String(r.result));r.onerror=()=>reject(Error());r.readAsDataURL(typed)
 })
}
// Large camera photos can easily be tens of megabytes each. Re-encode only
// oversized bitmaps so folders stay responsive and fit in the theme store.
async function encodeWallpaper(file,{maxDimension,quality,minBytes}){
 const type=imageType(file)
 if(!type)throw Error()
 if(file.size<=minBytes||type==='image/gif')return readWallpaper(file)
 try{
  const bitmap=await createImageBitmap(file)
  const scale=Math.min(1,maxDimension/Math.max(bitmap.width,bitmap.height))
  if(scale>=1){bitmap.close?.();return readWallpaper(file)}
  const canvas=document.createElement('canvas')
  canvas.width=Math.max(1,Math.round(bitmap.width*scale))
  canvas.height=Math.max(1,Math.round(bitmap.height*scale))
  canvas.getContext('2d').drawImage(bitmap,0,0,canvas.width,canvas.height)
  bitmap.close?.()
  let encoded=canvas.toDataURL('image/webp',quality)
  if(!encoded.startsWith('data:image/webp'))encoded=canvas.toDataURL('image/jpeg',quality)
  return encoded
 }catch{return readWallpaper(file)}
}
async function loadFile(e){
 const input=e.target
 // Read the FileList before clearing the input: resetting `value` empties it,
 // which used to make folder imports arrive as an empty image list.
 const files=[...input.files];input.value=''
 const f=files[0];if(!f)return
 const original=draft
 try{
   if(f.size>24*1024*1024)throw Error()
  let photo,pack
  if(input.id==='uploadSet'){
   pack=validatePack(JSON.parse(await f.text()));photo=pack.photo
   if(photo){let img=new Image();img.src=photo;await img.decode()}
   }else if(input.id==='uploadFolder'){
    const picked=files.filter(v=>imageType(v)).slice(0,80)
    if(!picked.length||picked.some(v=>v.size>24*1024*1024)||picked.reduce((n,v)=>n+v.size,0)>96*1024*1024)throw Error()
    const list=(await Promise.all(picked.map(v=>encodeWallpaper(v,{maxDimension:2560,quality:.82,minBytes:900*1024}).then(src=>({name:v.name,src})).catch(()=>null)))).filter(Boolean)
    if(!list.length||original!==draft)throw Error()
    wallpaperIndex=0
    change({photo:'',photoName:'',wallpapers:list,wallpaperMode:1,wallpaperFolder:picked[0].webkitRelativePath?.split('/')[0]||'已选择文件夹',wallpaperOrder:0,wallpaperInterval:12})
    toast(`已添加 ${list.length} 张壁纸`);return
   }else{
    photo=await encodeWallpaper(f,{maxDimension:3840,quality:.88,minBytes:2*1024*1024})
    if(original!==draft)return
    if(!photo||photo.length>34*1024*1024)throw Error()
    wallpaperIndex=0
    change({photo,photoName:f.name.slice(0,255),wallpapers:[],wallpaperMode:0,wallpaperFolder:'',tint:0})
    toast('已添加本地壁纸');return
  }
  if(original!==draft)return
   if(!photo||photo.length>34*1024*1024)throw Error()
    change(pack||{photo,photoName:'',wallpapers:[],wallpaperMode:0,wallpaperFolder:'',tint:0});if(pack)toast('已载入主题，可另存为我的主题')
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
