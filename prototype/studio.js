const workshop=$('#workshop'),screenEl=$('#screen'),stage=$('#stage')
themes.push('霓虹粉','日珊瑚');colors.push('#ff82d3','#ff9186');layouts.push('磁贴','自由画布');styles.push('赛博霓虹','液态玻璃','极简墨色','机械仪表','未来 HUD')
const materialProfiles=[
 [48,30,22,22,20],[96,0,3,85,8],[96,14,30,14,16],[80,13,5,80,48],
 [27,23,32,52,32],[90,0,10,0,0],[97,0,13,38,45],[69,8,0,52,14]
]
const fields={opacity:['不透明度',15,100,'%'],blur:['背景模糊',0,48,'px'],radius:['圆角',0,42,'px'],border:['描边强度',0,100,'%'],shadow:['阴影浓度',0,80,'%'],dim:['壁纸压暗',0,80,'%'],size:['图标大小',26,46,'px'],scale:['组件缩放',70,125,'%']}
function material(i){return Object.fromEntries(Object.keys(fields).slice(0,5).map((k,j)=>[k,materialProfiles[i][j]]))}
const initial=()=>[[50,14,100],[1,10,100],[1,91,100],[99,10,100],[99,91,100]]
function recipe(name,wall,color,style,layout=0,dock=0,font=0,icons=0){
 return {name,wall,color:colors[color],style,layout,dock,font,icons,...material(style),size:37,dim:0,motion:0,photo:'',tint:0,positions:initial()}
}
const sets=[recipe('星夜暮光',0,0,0),recipe('北境极光',1,2,4,1),recipe('霓虹脉冲',2,5,3,2,1,1),recipe('日落沙丘',3,3,2,0,2,2),recipe('深空轨道',4,1,7,1,0,1,1),recipe('青蓝潮汐',5,2,5,3,0,0,2)]
function migrate(t){if(!Array.isArray(t))return t;let [a,b,c]=t;return {...recipe(a+b+c?themes[a]+layouts[b]:sets[0].name,0,a,c,b),tint:a}}
s.theme=migrate(s.theme);s.saved=s.saved.map(migrate)
const widgets=['时钟','开发工具','日常应用','系统资源','AI 工作空间']
let tab=0,mine=false,compare=false,focusMode=false,selected=0,snap=true,undo=[],redo=[],before,drag,renaming=-1
const equal=(a,b)=>JSON.stringify(a)===JSON.stringify(b)
const clamp=(v,min,max)=>Math.min(max,Math.max(min,v))
function theme(){
 const t=draft&&!compare?draft:s.theme,body=document.body
 Object.assign(body.dataset,{layout:t.layout,style:t.style,dock:t.dock,font:t.font,icons:t.icons})
 const vars={accent:t.color,opacity:t.opacity+'%',blur:t.blur+'px',radius:t.radius+'px',edge:t.border+'%',shade:t.shadow+'%',size:t.size+'px'}
 for(const [k,v] of Object.entries(vars))body.style.setProperty('--'+k,v)
 const wall=$('#wall'),old=wall.firstElementChild
 if(t.photo){if(old.getAttribute('src')!==t.photo){let img=new Image();img.src=t.photo;old.replaceWith(img)}}
 else if(old!==getWall(t.wall))old.replaceWith(getWall(t.wall))
 wall.style.filter=`${filters[t.tint]==='none'?'':filters[t.tint]} brightness(${100-t.dim}%)`
 wall.dataset.motion=t.motion
 if($('#clock'))place(t)
}
function blocks(){return [$('#clock'),...Array.from($('.left').children),...Array.from($('.right').children)].map(el=>[el,el.id?0:el.closest('.right')?(el.querySelector('.metric')?3:4):el===document.querySelector('.left section')?1:2])}
function place(t){
 const free=t.layout===4,editing=free&&draft&&!compare&&tab===1&&!focusMode
 screenEl.classList.toggle('moving',!!editing);screenEl.classList.toggle('snap',snap)
 for(const [el,i] of blocks()){
  el.dataset.index=i;el.classList.toggle('selected',i===selected)
  let [x,y,k]=t.positions[i];el.style.cssText=free?`left:${x}%;top:${y}%;transform:translate(-${x}%,-${y}%) scale(${k/100});transform-origin:${x}% ${y}%`:''
 }
}
function fit(){
 if(!draft)return
 let w=Math.max(innerWidth,1200),h=Math.max(760,innerHeight),space=focusMode?{x:0,y:0,width:innerWidth,height:innerHeight}:$('#space').getBoundingClientRect()
 const ratio=Math.min(space.width/w,space.height/h)
 stage.style.cssText=`width:${w*ratio}px;height:${h*ratio}px;left:${space.x+(space.width-w*ratio)/2}px;top:${space.y+(space.height-h*ratio)/2}px`
 screenEl.style.cssText=`width:${w}px;height:${h}px;transform:scale(${ratio})`
}
function refresh(){
 theme();fit()
 $('#back').disabled=!undo.length;$('#forward').disabled=!redo.length
 $('#compare').setAttribute('aria-pressed',compare);$('#compare span').textContent=compare?'返回编辑':'对比原版'
 $('#caption').textContent=compare?'已应用 · '+s.theme.name:draft.name+(equal(draft,s.theme)?'':' · 预览中')
}
function remember(old){if(!equal(old,draft)){undo.push(old);if(undo.length>50)undo.shift();redo=[]}}
function change(patch){const old=draft;draft={...draft,...patch};remember(old);compare=false;draw()}
function travel(from,to){if(!from.length)return;to.push(draft);draft=from.pop();compare=false;draw()}
function studio(){
 dlg.close();draft=structuredClone(s.theme);undo=[];redo=[];compare=mine=focusMode=false;tab=0;before=drag=null
 document.querySelectorAll('#desk button').forEach(b=>b.disabled=true)
 document.body.classList.add('editing');workshop.hidden=false
 workshop.innerHTML=`<div id="bar"><button data-do="exit" title="返回桌面" aria-label="返回桌面">${icon('arrow-left')}</button>${logo}<b>主题工坊</b><div class="tools"><button id="back" data-do="undo" title="撤销 Ctrl Z">${icon('undo-2')}</button><button id="forward" data-do="redo" title="重做 Ctrl Y">${icon('redo-2')}</button><button id="compare" data-do="compare" title="对比原版">${icon('columns-2')}<span></span></button><button data-do="focus" title="全屏预览">${icon('maximize')}</button></div><button data-do="name">${icon('bookmark')}<span>另存为</span></button><button data-do="apply" class="primary">${icon('check')}应用主题</button></div>
 <div id="canvasArea"><div id="previewHead"><b id="caption"></b><button data-do="reset">${icon('rotate-ccw')}恢复默认</button></div><div id="space"></div><div id="gallery"></div></div>
 <div id="inspector"><div id="tabs"></div><div id="params"></div></div>
 <button id="leaveFocus" data-do="focus">${icon('minimize')}退出预览</button>
 <input hidden type="file" id="uploadPhoto" accept="image/jpeg,image/png,image/webp"><input hidden type="file" id="uploadSet" accept=".json"></input>`
 $('#uploadPhoto').onchange=loadFile;$('#uploadSet').onchange=loadFile
 draw();$('#bar button').focus()
}
function leave(apply){
 if(apply){s.theme=draft;save()}
 draft=null;workshop.hidden=true;workshop.innerHTML='';document.body.classList.remove('editing','full');stage.style.cssText=screenEl.style.cssText='';render();theme();$('#desk [data-action="launcher"]').focus()
}
const control=(cmd,label,active=false,title='')=>`<button data-do="${cmd}" aria-pressed="${active}" ${title?`aria-label="${title}" title="${title}"`:''}>${label}</button>`
const groupTitle=(title,value='')=>`<h4>${title}<span>${value}</span></h4>`
const groupOptions=(key,arr,cls='')=>`<div class="picks ${cls}">${arr.map((v,i)=>control(key+':'+i,v,draft[key]===i)).join('')}</div>`
function thumbnail(t){return `<img style="filter:${filters[t.tint]}" alt="" src="${t.photo||proof(t.wall)}">`}
function range(key){let [label,min,max,unit]=fields[key],v=key==='scale'?draft.positions[selected][2]:draft[key];return `<label class="slider">${label}<input aria-label="${label}" data-val="${key}" type="range" min="${min}" max="${max}" value="${v}"><span>${v}${unit}</span></label>`}
function panel(){
 const t=draft
 if(tab===0)return groupTitle('整体色调',themes[colors.indexOf(t.color)]||'自定义')+`<div class="tones">${colors.map((v,i)=>control('color:'+i,`<i style="background:${v}"></i>`,v===t.color,themes[i])).join('')}</div><label class="custom"><input type="color" aria-label="自定义主题色" data-val="color" value="${t.color}"><span>${t.color.toUpperCase()}</span>${icon('pipette')}</label>`+
 groupTitle('设计风格')+groupOptions('style',styles.map((v,i)=>`<i class="sample sample${i}">${icon(['layers','terminal','cloud','zap','droplets','minus','settings','scan'][i])}</i>${v}`),'samples')+groupTitle('桌面字体')+groupOptions('font',['系统','等宽','衬线'])+groupTitle('应用图标')+groupOptions('icons',['原色','单色','圆形'])
 if(tab===1)return groupTitle('桌面版式')+groupOptions('layout',layouts.map((v,i)=>`<span class="mini mini${i}"><i></i><i></i><i></i><i></i></span>${v}`),'plans')+groupTitle('Dock 位置')+groupOptions('dock',['底部','顶部','左侧','右侧'])+(t.layout===4?groupTitle('自由画布')+`<p>拖动预览中的组件，或选中后使用方向键微调。窄屏自动排列。</p><div class="picks wrap">${blocks().filter(([el])=>el.textContent).map(([,i])=>control('select:'+i,widgets[i],selected===i)).join('')}</div>`+range('scale')+`<div class="picks">${control('snap','网格吸附',snap)}${control('align','水平居中')}${control('restore','重置位置')}</div>`:'')
 if(tab===2)return groupTitle('壁纸图库',t.photo?'自定义':wallNames[t.wall])+`<div class="picks images">${wallNames.map((n,i)=>control('wall:'+i,`<img alt="" src="${proof(i)}">${n}`,!t.photo&&t.wall===i)).join('')}</div><div class="picks">${control('photo',icon('image-plus')+'使用本地图片')}</div>`+groupTitle('动态效果')+groupOptions('motion',['静止','星尘','光晕'])+range('dim')+groupTitle('壁纸着色')+groupOptions('tint',['原图','冰蓝','松石','琥珀','灰度'],'wrap')
 return groupTitle('组件材质',styles[t.style])+['opacity','blur','radius','border','shadow'].map(range).join('')+groupTitle('应用图标')+range('size')+`<div class="picks">${control('defaults',icon('rotate-ccw')+'恢复当前风格参数')}</div>`
}
function gallery(){let arr=mine?s.saved:sets
 return `<div class="collection">${control('sets','精选主题',!mine)}${control('mine','我的主题 '+s.saved.length,mine)}${control('import',icon('upload'),'','导入主题包')}${control('export',icon('download'),'','导出当前主题包')}</div><div class="strip">${arr.map((t,i)=>`<div class="card">${control('choose:'+i,thumbnail(t)+`<span>${esc(t.name)}</span>`,equal(draft,t))}${mine?`<div>${control('rename:'+i,icon('pencil'),false,'重命名')}${control('delete:'+i,icon('trash-2'),false,'删除')}</div>`:''}</div>`).join('')||control('name',icon('plus')+'另存当前主题')}</div>`
}
function draw(){
 let sc=$('.strip')?.scrollLeft||0,active=document.activeElement.dataset.do
 $('#gallery').innerHTML=gallery();$('.strip').scrollLeft=sc
 $('#tabs').innerHTML=['外观','布局','壁纸','细调'].map((v,i)=>control('tab:'+i,v,tab===i)).join('')
 $('#params').innerHTML=panel();lucide.createIcons({root:workshop});refresh()
 if(active)workshop.querySelector(`[data-do="${active}"]`)?.focus({preventScroll:true})
}
function move(index,values){let positions=draft.positions.slice();positions[index]=values;return {positions}}
function editorKeys(e){
 if(dlg.open)return
 if(e.key==='Escape')return focusMode?run('focus'):leave(false)
 if(e.ctrlKey&&['z','y'].includes(e.key)){e.preventDefault();return run(e.key==='z'&&!e.shiftKey?'undo':'redo')}
 if(tab===1&&draft.layout===4&&e.key.startsWith('Arrow')&&e.target.tagName!=='INPUT'){
  e.preventDefault();let [x,y,k]=draft.positions[selected];change(move(selected,[clamp(x+Number(e.key==='ArrowRight')-Number(e.key==='ArrowLeft'),0,100),clamp(y+Number(e.key==='ArrowDown')-Number(e.key==='ArrowUp'),0,100),k]))
 }
}
function run(cmd){
 let [key,index]=cmd.split(':'),i=+index
 switch(key){
 case 'exit':return leave(false)
 case 'apply':return leave(true)
 case 'undo':return travel(undo,redo)
 case 'redo':return travel(redo,undo)
 case 'focus':focusMode=!focusMode;document.body.classList.toggle('full',focusMode);(focusMode?$('#leaveFocus'):$('[data-do="focus"]')).focus();break
 case 'compare':compare=!compare;break
 case 'reset':return change(sets[0])
 case 'defaults':return change({...material(draft.style),size:37})
 case 'tab':tab=i;compare=false;$('#params').scrollTop=0;break
 case 'mine':case 'sets':mine=key==='mine';$('.strip').scrollLeft=0;break
 case 'choose':return change((mine?s.saved:sets)[i])
 case 'select':selected=i;break
 case 'snap':snap=!snap;break
 case 'align':return change(move(selected,[50,...draft.positions[selected].slice(1)]))
 case 'restore':return change({positions:initial()})
 case 'style':return change({style:i,...material(i)})
 case 'color':return change({color:colors[i]})
 case 'wall':return change({wall:i,photo:'',tint:0})
 case 'photo':return $('#uploadPhoto').click()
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
 save();mine=true;dlg.close();$('.strip').scrollLeft=0;draw()
}
function command(e){const cmd=e.target.closest('[data-do]')?.dataset.do;if(cmd)run(cmd)}
workshop.onclick=command;dlg.addEventListener('click',command)
workshop.oninput=e=>{
 const k=e.target.dataset.val;if(!k)return
 before??=draft;compare=false;const value=k==='color'?e.target.value:+e.target.value
 draft={...draft,...(k==='scale'?move(selected,[...draft.positions[selected].slice(0,2),value]):{[k]:value})}
 e.target.nextElementSibling.textContent=k==='color'?value.toUpperCase():value+fields[k][3];refresh()
}
workshop.onchange=e=>{if(before&&e.target.dataset.val){remember(before);before=null;draw()}}
stage.onpointerdown=e=>{
 const el=e.target.closest('[data-index]');if(!el||!screenEl.classList.contains('moving'))return
 e.preventDefault();stage.setPointerCapture(e.pointerId);selected=+el.dataset.index
 drag={el,x:e.clientX,y:e.clientY,old:draft};draw()
}
stage.onpointermove=e=>{
 if(!drag)return
 let {el,old}=drag,[x,y,k]=old.positions[selected],area=$('main').getBoundingClientRect(),box=el.getBoundingClientRect()
 const pos=(p,d,total,size)=>{
  let room=Math.max(1,total-size),offset=p*room/100+d,step=total/50
  if(snap)offset=Math.abs(offset-room/2)<step/2?room/2:Math.round(offset/step)*step
  return clamp(offset*100/room,0,100)
 }
 draft={...draft,...move(selected,[pos(x,e.clientX-drag.x,area.width,box.width),pos(y,e.clientY-drag.y,area.height,box.height),k])};place(draft)
}
stage.onlostpointercapture=()=>{if(drag){remember(drag.old);drag=null;draw()}}
window.addEventListener('resize',fit)
function exportTheme(){let link=document.createElement('a');link.href=URL.createObjectURL(new Blob([JSON.stringify({version:1,theme:draft})],{type:'application/json'}));link.download=draft.name+'.xstar.json';link.click();setTimeout(()=>URL.revokeObjectURL(link.href),3000)}
function validatePack(data){
 const t=data.theme,limits={layout:4,dock:3,wall:5,tint:4,style:7,font:2,icons:2,motion:2}
 if(data.version!==1||!t||typeof t.name!=='string'||!t.name.trim()||t.name.length>28||typeof t.color!=='string'||!/^#[\da-f]{6}$/i.test(t.color)||typeof t.photo!=='string'||(t.photo&&!/^data:image\/jpeg;base64,[a-z0-9+/]+=*$/i.test(t.photo)))throw Error()
 for(let [k,n] of Object.entries(limits))if(!Number.isInteger(t[k])||t[k]<0||t[k]>n)throw Error()
 for(let [k,[,min,max]] of Object.entries(fields))if(k!=='scale'&&(!Number.isInteger(t[k])||t[k]<min||t[k]>max))throw Error()
 if(!Array.isArray(t.positions)||t.positions.length!==5||!t.positions.every(row=>Array.isArray(row)&&row.length===3&&row.every((v,j)=>Number.isFinite(v)&&(j===2?v>=70&&v<=125:v>=0&&v<=100))))throw Error()
 return Object.fromEntries(Object.keys(sets[0]).map(k=>[k,t[k]]))
}
async function loadFile(e){
 const f=e.target.files[0];if(!f)return;e.target.value='';const original=draft
 try{
  if(f.size>12*1024*1024)throw Error()
  let photo,pack
  if(e.target.id==='uploadSet'){
   pack=validatePack(JSON.parse(await f.text()));photo=pack.photo
   if(photo){let img=new Image();img.src=photo;await img.decode()}
  }else{
   if(!['image/jpeg','image/png','image/webp'].includes(f.type))throw Error()
   const img=await createImageBitmap(f),c=document.createElement('canvas'),scale=Math.min(1920/img.width,1200/img.height,1)
   c.width=img.width*scale;c.height=img.height*scale;c.getContext('2d').drawImage(img,0,0,c.width,c.height);img.close();photo=c.toDataURL('image/jpeg',.8)
  }
  if(original!==draft)return
  if(photo.length>1300000)throw Error()
  change(pack||{photo,tint:0});if(pack)toast('已载入预览，可另存为我的主题')
 }catch{toast('请检查文件格式或缩小文件后重试')}
}
render();theme();if(location.hash==='#studio')studio()
