const $=q=>document.querySelector(q), icon=n=>`<i data-lucide="${n}"></i>`, btn=(action,text,title='',cls='')=>`<button class="${cls}" data-action="${action}" ${title?`title="${title}" aria-label="${title}"`:''}>${text}</button>`
const themes=['暮光紫','冰川蓝','松石绿','琥珀金','月光灰'], colors=['#baabff','#85d9ff','#85f6c4','#ffc181','#e4e9fa'],filters=['none','hue-rotate(-46deg)','hue-rotate(-99deg)','hue-rotate(134deg) saturate(.8)','grayscale(.95)'],layouts=['双翼','镜像','聚焦'],styles=['流光玻璃','深空终端','云雾白瓷']
const apps=['VS Code','GitHub','Docker','Postman','Git','终端','Chrome','Figma','Notion','Slack','Firefox','Blender'],assets=['vscode','github','docker','postman','git','','chrome','figma','notion','slack','firefox','blender']
const logo=`<svg class="logo" viewBox="0 0 40 40"><path fill="currentColor" d="M2 3Q20 16 35 1Q23 20 39 36Q20 24 3 39Q16 20 2 3"/><path fill="#171635" d="M0 30L40 8 23 22Z"/></svg>`
const plugins=['应用分组','系统资源','AI 工作空间','Dock 任务栏','桌面时钟','OpenCode','Codex','DeepSeek Harness'], tools=plugins.slice(5)
let state={theme:[0,0,0],saved:[],enabled:[1,1,1,1,1,1,1,0],groups:[[0,1,2,3,4,5],[6,7,8,9,10,11]],dock:[6,0,5,7,8,9],recent:[[0,0],[1,1]],projects:['D:\\Project\\Xstar-desktop','D:\\Project\\Nebula-Web']}
try{Object.assign(state,JSON.parse(localStorage.xstar1))}catch{}
const s=state,on=s.enabled,dlg=$('dialog'),esc=v=>v.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('"','&quot;'),groupNames=['开发工具','日常应用','Dock 任务栏']
let page='',draft,group=0,project=0,tool=0,timer,quiet=false
function toast(text){$('output').textContent=text;clearTimeout(timer);timer=setTimeout(()=>$('output').textContent='',2600)}
function save(){try{localStorage.xstar1=JSON.stringify(s)}catch{toast('当前浏览器仅临时保存')}}
const appIcon=i=>`<span class="app a${i}">${i===5?icon('terminal'):`<img src="assets/${assets[i]}.svg" alt="">`}</span>`
function pins(list,dock=false){return list.map(i=>btn('app:'+i,appIcon(i)+(dock?'':apps[i]),apps[i])).join('')}
function head(symbol,title,action,label='管理'){return `<h3>${icon(symbol)}${title}${btn(action,icon(action==='ai'?'plus':'ellipsis'),label)}</h3>`}
function graph(n){let y=20;let path='M0 22 '+Array.from({length:44},(_,i)=>{y=Math.min(30,Math.max(4,20+Math.sin(i*.6+n)*5+Math.sin(i*437+n)*4-(i%13===4?11:0)));return `L${i*3} ${y}`}).join(' ');return `<svg class="chart" viewBox="0 0 129 36" preserveAspectRatio="none"><defs><linearGradient id="g${n}" x2="0" y2="1"><stop stop-color="currentColor" stop-opacity=".36"/><stop offset="1" stop-color="currentColor" stop-opacity="0"/></linearGradient></defs><path d="${path}V36H0Z" fill="url(#g${n})"/><path d="${path}" fill="none" stroke="currentColor" stroke-width="1.6"/></svg>`}
const readings=['CPU','内存','GPU'],values=[24,46,16]
function metrics(){return readings.map((v,i)=>`<div class="metric">${v}<b>${values[i]}%</b>${graph(i)}</div>`).join('')}
const recent=()=>s.recent.filter(([p,t])=>on[t+5]).slice(0,2).map(([p,t])=>btn(`quick:${p}:${t}`,`<span class="tool t${t}">${icon(['square-terminal','hexagon','waves'][t])}</span><span>${tools[t]}<small>${esc(s.projects[p].split(/[\\/]/).pop())}</small></span>${icon('arrow-up-right')}`,'','session')).join('')
function clock(){let d=new Date();if($('time')){$('time').textContent=d.toTimeString().slice(0,5);$('#date').textContent=d.toLocaleDateString('zh-CN',{month:'long',day:'numeric',weekday:'long'}).replace('星期','   星期')}}
function dockBar(){
 if(!on[3])return btn('launcher',logo,'应用启动台','fallback')
 return `<footer aria-label="Dock" title="长按编辑 Dock">
  ${btn('launcher',logo,'应用启动台','launcher')}
  ${s.dock.length?`<em></em><div class="pinned">${pins(s.dock,true)}</div>`:''}
 </footer>`
}
function enableDockEdit(dock){
 if(!dock)return
 let press,held=false
 function cancel(){clearTimeout(press?.timer);press=null}
 dock.onpointerdown=e=>{
  if(draft||e.button!==0||!e.isPrimary)return
  cancel();held=false
  press={x:e.clientX,y:e.clientY,timer:setTimeout(()=>{
   if(!dock.isConnected||draft||dlg.open)return
   held=true;cancel();action('group:2')
  },550)}
 }
 dock.onpointermove=e=>{if(press&&Math.hypot(e.clientX-press.x,e.clientY-press.y)>9)cancel()}
 dock.onpointerleave=dock.onpointerup=dock.onpointercancel=cancel
 dock.ondragstart=e=>e.preventDefault()
 dock.oncontextmenu=e=>e.preventDefault()
 dock.addEventListener('click',e=>{if(held&&e.detail){e.preventDefault();e.stopPropagation();held=false}},true)
}
function render(){theme();$('#desk').innerHTML=`
 <main class="${quiet?'quiet':''}"><div id="clock">${on[4]?'<time></time><div id="date"></div>':''}</div>
 <div class="left">${on[0]?s.groups.map((list,i)=>`<section>${head(i?'layers':'code-xml',groupNames[i],'group:'+i)}<div class="grid">${pins(list)||btn('group:'+i,'添加应用')}</div></section>`).join(''):''}</div>
 <div class="right">${on[1]?`<section>${head('activity','系统资源','metrics','资源详情')}${metrics()}</section>`:''}${on[2]?`<section>${head('sparkles','AI 工作空间','ai','新建会话')}${recent()||'<p>暂无最近会话</p>'}${btn('ai',icon('plus')+'新建会话','','new')}</section>`:''}</div></main>
 ${dockBar()}`;enableDockEdit($('#desk footer'));clock();place(s.theme);lucide.createIcons()}
function options(labels,value,cmd){return `<div class="choices">${labels.map((l,i)=>btn(cmd+':'+i,l,'',i===value?'active':'')).join('')}</div>`}
function modal(title,content){dlg.innerHTML=`<h2>${title}${btn('close',icon('x'),'关闭')}</h2>${content}`;if(!dlg.open)dlg.showModal();lucide.createIcons()}
function manage(){const list=group===2?s.dock:s.groups[group];modal('整理应用',options(groupNames,group,'group')+'<p>点击添加或移除，按添加顺序排列</p><div class="grid picker">'+apps.map((v,i)=>btn('pin:'+i,appIcon(i)+v+(list.includes(i)?icon('check'):''),'',list.includes(i)?'chosen':'')).join('')+'</div>'+btn('close','完成','','new'))}
function pluginsPage(){modal('插件中心','<small>官方插件 · 原型预览</small>'+plugins.map((v,i)=>`<div class="row">${v}${btn('toggle:'+i,on[i]?'已启用':on[i]===0?'启用':'安装','',on[i]?'chosen':'')}${on[i]!=null?btn('remove:'+i,icon('trash-2'),'卸载'):''}</div>`).join(''))}
function ai(){const available=tools.map((_,i)=>i).filter(i=>on[i+5]===1);if(!available.includes(tool))tool=available[0];modal('新建 AI 会话',`<p>工作目录</p>${s.projects.map((p,i)=>btn('project:'+i,icon('folder')+esc(p),'','path '+(project===i?'chosen':''))).join('')}<form><input required placeholder="输入项目路径" maxlength="180">${btn('add',icon('plus'),'添加项目')}</form><p>编程工具</p><div class="choices">${available.map(t=>btn('tool:'+t,tools[t],'',t===tool?'active':'')).join('')||btn('plugins','去启用适配器')}</div><p>交互预览，不会实际执行命令。</p>${available.length?btn('start',icon('terminal')+'启动会话','','new'):''}`)}
function close(){draft=null;page='';dlg.close();render()}
function action(cmd){let [a,x,y]=cmd.split(':'),i=+x
 if(['theme','ai','launcher','settings','plugins','metrics','group','app'].includes(a))page=a
 switch(a){
 case 'close':return draft?dlg.close():close()
 case 'quiet':quiet=!quiet;return close()
 case 'theme':return studio()
 case 'pin':{let list=group===2?s.dock:s.groups[group];if(list.includes(i))list.splice(list.indexOf(i),1);else list.push(i);save();render();return manage()}
 case 'group':group=i;return manage()
 case 'toggle':case 'remove':on[i]=a==='remove'?null:on[i]===1?0:1;if(i>4&&on[i]===1)on[2]=1;if(i===2&&on[i]!==1)for(let j=5;j<8;j++)if(on[j]===1)on[j]=0;save();render();return pluginsPage()
 case 'plugins':return pluginsPage()
 case 'settings':return modal('设置',btn('group:2','整理应用与 Dock'+icon('chevron-right'),'','path')+btn('quiet',(quiet?'显示':'隐藏')+'桌面组件'+icon('chevron-right'),'','path')+'<p>XStar Desktop · 交互原型<br>系统数据与程序启动为模拟演示。</p>')
 case 'metrics':return modal('系统资源',metrics()+'<p>模拟采样 · 每 2 秒刷新</p><div class="row">内存 14.7 / 32 GB</div><div class="row">磁盘 362 / 1024 GB</div>')
 case 'launcher':{
  modal('应用启动台',`<label class="launch-search">${icon('search')}<input type="search" aria-label="搜索应用" placeholder="搜索应用" autofocus></label>
   <div class="grid launch-apps">${pins(apps.map((_,i)=>i))}</div>
   <p class="launch-empty" role="status" hidden>未找到匹配的应用</p>
   <div class="launch-tools">${btn('theme',icon('palette')+'外观')}${btn('plugins',icon('blocks')+'插件中心')}${btn('settings',icon('settings')+'设置')}</div>`)
  const search=$('.launch-search input'),grid=$('.launch-apps')
  search.oninput=()=>{
   const query=search.value.trim().toLowerCase()
   for(const app of grid.children)app.hidden=!app.title.toLowerCase().includes(query)
   $('.launch-empty').hidden=!!grid.querySelector('button:not([hidden])')
  }
  search.focus();return
 }
 case 'app':close();return toast('模拟启动 · '+apps[i])
 case 'quick':project=i;tool=+y;return ai()
 case 'project':project=i;return ai()
 case 'tool':tool=i;return ai()
 case 'ai':return ai()
 case 'start':s.recent=[[project,tool],...s.recent.filter(([p,t])=>p!==project||t!==tool)].slice(0,10);save();render();return modal(tools[tool]+' · 模拟终端',`<pre>${esc(s.projects[project])} &gt; ${tools[tool].toLowerCase()}<br><br>交互会话预览 ▋</pre>`+btn('close','返回桌面','','new'))
 }}
document.onclick=e=>{let b=e.target.closest('button');if(b?.dataset.action)action(b.dataset.action)}
dlg.oncancel=e=>{e.preventDefault();if(draft)dlg.close();else close()};dlg.onsubmit=e=>{e.preventDefault();if(draft)return saveNamed();let p=$('form input').value.trim().replace(/[\\/]+$/,'');if(!p)return;if(!s.projects.includes(p))s.projects.push(p);project=s.projects.indexOf(p);save();ai()}
document.onkeydown=e=>{if(draft)return editorKeys(e)}
setInterval(clock,1000);setInterval(()=>{values[0]=18+Math.floor(Math.random()*15);values[2]=10+Math.floor(Math.random()*10);document.querySelectorAll('.metric b').forEach((b,i)=>b.textContent=values[i%3]+'%')},2000)
