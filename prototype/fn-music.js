const tracks=[
  {title:'银河漫游指南',artist:'告五人',album:'带我去找夜生活',quality:'Hi-Res',duration:'04:18',cover:'',favorite:true},
  {title:'凄美地',artist:'郭顶',album:'飞行器的执行周期',quality:'FLAC',duration:'04:27',cover:'cover-2'},
  {title:'若把你',artist:'Tino.S3',album:'若把你',quality:'Hi-Res',duration:'03:42',cover:'cover-3'},
  {title:'唯一',artist:'告五人',album:'我肯定在几百年前就说过爱你',quality:'FLAC',duration:'04:25',cover:'cover-4'},
  {title:'我好想你',artist:'苏打绿',album:'秋：故事',quality:'Hi-Res',duration:'04:20',cover:'cover-5'},
  {title:'暮色回响',artist:'张韶涵',album:'星海漫游',quality:'FLAC',duration:'03:56',cover:''},
  {title:'生活倒影',artist:'陈绮贞',album:'太阳',quality:'标准',duration:'04:06',cover:'cover-2'},
  {title:'想去海边',artist:'夏日入侵企画',album:'想去海边',quality:'Hi-Res',duration:'04:12',cover:'cover-3'}
];
const $=s=>document.querySelector(s), $$=s=>[...document.querySelectorAll(s)];
let currentTrack=0, playing=false, filter='all';
function icon(name){return `<svg><use href="#${name}"></use></svg>`}
function showToast(text){const el=$('#toast');el.textContent=text;el.classList.add('show');clearTimeout(showToast.timer);showToast.timer=setTimeout(()=>el.classList.remove('show'),2200)}
function renderTracks(){
  const query=$('#trackSearch').value.trim().toLowerCase();
  const visible=tracks.filter((track,i)=>{
    const matches=!query||`${track.title} ${track.artist} ${track.album}`.toLowerCase().includes(query);
    const matchesFilter=filter==='all'||(filter==='recent'&&i<4)||(filter==='hires'&&track.quality==='Hi-Res');
    return matches&&matchesFilter;
  });
  $('#trackList').innerHTML=visible.map((track,i)=>`<button class="track-row ${tracks.indexOf(track)===currentTrack?'is-playing':''}" data-index="${tracks.indexOf(track)}" type="button">
    <span class="track-number">${String(i+1).padStart(2,'0')}</span><span class="track-copy"><span class="track-cover ${track.cover}">${track.cover?'◒':'✦'}</span><b>${track.title}</b><small>${track.artist}</small></span><span class="album-copy">${track.album}</span><span class="quality ${track.quality==='标准'?'standard':''}">${track.quality}</span><span class="duration">${track.duration}</span><span class="row-more">${icon('more')}</span></button>`).join('')||'<div class="empty-state">没有找到匹配的歌曲</div>';
  $('#resultCount').textContent=`显示 ${visible.length} 首歌曲`;
  $$('.track-row').forEach(row=>row.addEventListener('click',()=>selectTrack(Number(row.dataset.index))));
}
function selectTrack(index){currentTrack=index;const t=tracks[index];$('#nowTitle').textContent=t.title;$('#nowArtist').innerHTML=`${t.artist} <span>·</span> ${t.album}`;$('#footerTitle').textContent=t.title;$('#footerArtist').textContent=t.artist;playing=true;setPlayIcon();renderTracks();showToast(`正在播放 · ${t.title}`)}
function setPlayIcon(){const name=playing?'pause':'play';$('#playButton').innerHTML=icon(name);$('#globalPlay').innerHTML=icon(name);$('#playButton').setAttribute('aria-label',playing?'暂停':'播放');$('#globalPlay').setAttribute('aria-label',playing?'暂停':'播放')}
function togglePlay(){playing=!playing;setPlayIcon();showToast(playing?`正在播放 · ${tracks[currentTrack].title}`:'已暂停播放')}
$('#trackSearch').addEventListener('input',renderTracks);
$$('.segment').forEach(button=>button.addEventListener('click',()=>{$$('.segment').forEach(b=>b.classList.remove('active'));button.classList.add('active');filter=button.dataset.filter;renderTracks()}));
$$('[data-view]').forEach(button=>button.addEventListener('click',()=>{$$('[data-view]').forEach(b=>b.classList.remove('active'));button.classList.add('active');const view=button.dataset.view;if(view==='search'){$('#trackSearch').focus();showToast('输入关键词搜索飞牛音乐曲库')}else if(view==='favorites'){filter='all';$('#trackSearch').value='';showToast('已打开我喜欢的歌曲')}else{$('#trackSearch').value='';showToast('已打开音乐库')}renderTracks()}));
$('#playButton').addEventListener('click',togglePlay);$('#globalPlay').addEventListener('click',togglePlay);$('#shuffleButton').addEventListener('click',()=>{selectTrack(Math.floor(Math.random()*tracks.length));showToast('已随机选择一首歌曲')});
$('#syncButton').addEventListener('click',()=>{const button=$('#syncButton');button.disabled=true;button.querySelector('span').textContent='同步中…';setTimeout(()=>{button.disabled=false;button.querySelector('span').textContent='同步音乐库';showToast('音乐库同步完成 · 新增 0 首歌曲')},1300)});
$('#refreshButton').addEventListener('click',()=>{showToast('正在检查飞牛音乐更新…');setTimeout(()=>showToast('音乐库已是最新'),850)});
$('#loadMore').addEventListener('click',()=>showToast('原型中已加载全部模拟歌曲'));
$('#lyricsMore').addEventListener('click',()=>showToast('歌词全屏页面将在下一版加入'));
$('#newPlaylist').addEventListener('click',()=>showToast('新建歌单功能将在 API 接入后开放'));
const dialog=$('#settingsDialog');$('#serverButton').addEventListener('click',()=>dialog.showModal());$('#openSettings').addEventListener('click',()=>dialog.showModal());$('#closeSettings').addEventListener('click',()=>dialog.close());
$('#settingsForm').addEventListener('submit',event=>{event.preventDefault();const address=$('#addressInput').value;$('#serverHost').textContent=new URL(address).host;dialog.close();showToast('飞牛音乐连接设置已保存')});
$('#testConnection').addEventListener('click',()=>showToast('连接成功 · 延迟 42 ms'));
$('#togglePassword').addEventListener('click',event=>{const input=event.currentTarget.previousElementSibling;input.type=input.type==='password'?'text':'password'});
setPlayIcon();renderTracks();
