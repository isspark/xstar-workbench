use rusqlite::Connection;
use serde::{Serialize,Deserialize};
use serde_json::Value;
use std::{collections::BTreeMap,io::{Cursor,Write},path::Path,sync::Mutex,time::{Duration,Instant}};
use sha2::{Sha256,Digest};
use crate::pomodoro;
pub type R<T=()> = Result<T,String>;
pub const WIDGETS:[&str;6]=["dock","apps","clock","monitor","ai","todo"];
// Safe mode hides every desktop surface, including optional plugins that are
// not part of the default profile.
pub const SAFE_HIDDEN:[&str;8]=["dock","apps","clock","monitor","ai","todo","pomodoro","fnmusic"];
pub const TOOLS:[&str;2]=["opencode","codex"];
pub const TODO_LIMIT:usize=4*1024*1024;
pub const CATALOG:[(&str,&str,&str);10]=[
 ("dock","Dock 任务栏","显示快捷栏、启动已固定的程序"),
 ("apps","应用分组","显示和启动已添加的应用"),
 ("clock","桌面时钟","读取本机时间"),
 ("monitor","系统资源","读取 CPU、物理内存使用量"),
 ("ai","AI 工作空间","保存所选目录和最近启动记录"),
 ("todo","待办事项","按项目和自定义状态管理待办，支持桌面列表与项目泳道卡片"),
 ("pomodoro","番茄时钟","专注与休息计时，支持桌面卡片和面板计时器"),
 ("fnmusic","飞牛音乐","连接飞牛音乐远程曲库，浏览、搜索和播放音乐"),
 ("opencode","OpenCode","依赖 AI 工作空间，启动已授权的 opencode.exe"),
 ("codex","Codex","依赖 AI 工作空间，启动已授权的 codex.exe")];
pub fn package(id:&str)->R<Vec<u8>>{
 let (_,name,permission)=CATALOG.iter().find(|x|x.0==id).ok_or("未知插件")?;
 let manifest=serde_json::json!({"schemaVersion":1,"id":format!("xstar.{id}"),"name":name,"version":"0.1.0","platforms":["windows-x64"],"permissions":[permission],"requires":if TOOLS.contains(&id){vec!["xstar.ai"]}else{vec![]},"renderer":id});
 let mut zip=zip::ZipWriter::new(Cursor::new(Vec::new()));
 zip.start_file("manifest.json",zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).last_modified_time(zip::DateTime::default())).map_err(|_|"无法打包")?;
 zip.write_all(manifest.to_string().as_bytes()).map_err(|_|"无法写入清单")?;
 Ok(zip.finish().map_err(|_|"打包失败")?.into_inner())
}
pub fn identify(bytes:&[u8])->R<String>{
 let sum=Sha256::digest(bytes);
 for (id,_,_) in CATALOG {if Sha256::digest(package(id)?)==sum{return Ok(id.into())}}
 Err("插件来源未知、内容损坏或不兼容，请使用当前版本的官方包".into())
}
#[derive(Clone,Serialize,Deserialize,PartialEq)]
pub struct AppCard {pub id:String,pub name:String,pub apps:Vec<String>}
fn default_true()->bool{true}
pub fn validate_cards(cards:&[AppCard])->R {
 let mut names=std::collections::HashSet::new();
 let mut ids=std::collections::HashSet::new();
 if cards.len()>12{return Err("最多可创建 12 个分组".into())}
 for c in cards {
  if c.id.is_empty() || c.id.len()>48 || !c.id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-') || !ids.insert(&c.id){return Err("分组标识无效".into())}
  if c.name.trim().is_empty() || c.name.chars().count()>24 || !names.insert(c.name.trim().to_lowercase()){return Err("分组名不能为空、重复或超过 24 个字符".into())}
  let mut apps=std::collections::HashSet::new();
  if c.apps.len()>256 || c.apps.iter().any(|v|{
   let valid=match v.strip_prefix("file:"){
    Some(id)=>id.len()==64 && id.bytes().all(|b|b.is_ascii_hexdigit()),
    None=>!v.is_empty()&&v.len()<=64,
   };
   !valid||!apps.insert(v)
  }){return Err("分组项目无效、重复或超过 256 个".into())}
 }
 Ok(())
}
#[derive(Clone,Serialize,Deserialize,PartialEq)]
#[serde(default)]
pub struct MonitorCardConfig{
 pub cpu:bool,pub memory:bool,pub gpu:bool,pub network:bool,pub disk:bool,
 pub temp_cpu:bool,pub temp_gpu:bool,pub temp_motherboard:bool,pub temp_memory:bool,pub temp_storage:bool,
}
impl Default for MonitorCardConfig{
 fn default()->Self{
  Self{cpu:true,memory:true,gpu:true,network:true,disk:true,temp_cpu:true,temp_gpu:true,temp_motherboard:true,temp_memory:true,temp_storage:true}
 }
}
impl MonitorCardConfig{
 pub fn set(&mut self,key:&str,enabled:bool)->R{
  match key{
   "cpu"=>self.cpu=enabled,"memory"=>self.memory=enabled,"gpu"=>self.gpu=enabled,
   "network"=>self.network=enabled,"disk"=>self.disk=enabled,
   "temp_cpu"=>self.temp_cpu=enabled,"temp_gpu"=>self.temp_gpu=enabled,
   "temp_motherboard"=>self.temp_motherboard=enabled,"temp_memory"=>self.temp_memory=enabled,
   "temp_storage"=>self.temp_storage=enabled,
   _=>return Err("未知的卡片展示项".into()),
  }
  Ok(())
 }
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceScope {
  #[default]
  Primary,
  All,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "snake_case")]
pub enum DockScope {
  #[default]
  Primary,
  PerMonitor,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "snake_case")]
pub enum NotifyScope {
  #[default]
  Primary,
  Source,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "snake_case")]
pub enum CardScope {
  #[default]
  Shared,
  PerMonitor,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Default, Debug)]
#[serde(default)]
pub struct DisplayConfig {
  pub desktop: SurfaceScope,
  pub dock: DockScope,
  pub notifications: NotifyScope,
  pub cards: CardScope,
}
impl DisplayConfig {
  pub fn validate(&self) -> R<()> { Ok(()) }
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct DockAnchor {
  pub edge: u8,
  pub offset: f64,
}
impl Default for DockAnchor {
  fn default() -> Self { Self { edge: 0, offset: 50. } }
}
impl DockAnchor {
  pub fn validate(&self) -> R<()> {
    if self.edge > 3 || !self.offset.is_finite() || !(4.0..=96.0).contains(&self.offset) {
      return Err("Dock 位置无效".into());
    }
    Ok(())
  }
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct NotificationAnchor {
  pub edge: u8,
  pub offset: f64,
  pub inset: f64,
  /// Free position stored as the physical left edge and bottom edge.
  pub free: Option<(i32, i32)>,
}
impl Default for NotificationAnchor {
  fn default() -> Self {
    Self { edge: 0, offset: 100.0, inset: 12.0, free: None }
  }
}
#[derive(Clone,Default,Serialize,Deserialize)]
#[serde(default)]
pub struct Config{
  pub enabled:BTreeMap<String,bool>,pub hidden:Vec<String>,#[serde(default)] pub hidden_cards:Vec<String>,pub locked:bool,pub positions:BTreeMap<String,(String,f64,f64)>,pub interval:u64,
  #[serde(default)] pub displays:DisplayConfig,
  #[serde(default)] pub dock_anchors:BTreeMap<String,DockAnchor>,
  #[serde(default)] pub notification_anchors:BTreeMap<String,NotificationAnchor>,
  #[serde(default,skip_serializing_if="Option::is_none")] pub notification_free_monitor:Option<String>,
  /// Which monitor owns each desktop card when display cards are per-monitor.
  #[serde(default,skip_serializing_if="BTreeMap::is_empty")] pub card_monitors:BTreeMap<String,String>,
  #[serde(default)] pub monitor_card:MonitorCardConfig,
  pub apps:Vec<String>,pub pins:Vec<String>,pub groups:BTreeMap<String,String>,pub projects:Vec<String>,pub tools:BTreeMap<String,String>,pub recent:Vec<(String,String)>,pub theme:Value,
  #[serde(default)] pub dock_always_on_top:bool,
  /// Win+D keeps the XStar desktop and Dock in place instead of revealing the
  /// Windows shell desktop. Defaults on; users can opt into the classic
  /// Windows desktop behaviour from Settings.
  #[serde(default="default_true")] pub win_d_xstar_desktop:bool,
  /// Hide Explorer's native taskbar (including the system tray) while XStar is
  /// acting as the desktop. Restored automatically when XStar hides/exits.
  #[serde(default="default_true")] pub hide_native_taskbar:bool,
  #[serde(default="default_true")] pub tray_dock_enabled:bool,
  #[serde(default)] pub notification_dnd:bool,
  #[serde(default="default_true")] pub toast_capture_enabled:bool,
  #[serde(default="default_true")] pub toast_suppress_native:bool,
  #[serde(default)] pub tray_pinned:Vec<String>,
  #[serde(default)] pub tray_order:Vec<String>,
  #[serde(default)] pub wallpaper_library:crate::wallpapers::WallpaperLibrary,
  #[serde(default,skip_serializing_if="Option::is_none")] pub shutdown_at:Option<u64>,
  #[serde(default,skip_serializing_if="Option::is_none")] pub shutdown_action:Option<String>,
 pub app_groups:Option<[Vec<String>;2]>,
 pub cards:Option<Vec<AppCard>>,
 #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
 pub portables:BTreeMap<String,std::path::PathBuf>,
 #[serde(default,skip_deserializing)]pub safe_mode:bool,
 #[serde(skip)]pub blocked:Vec<String>,
}
impl Config {
 pub fn validate_pins(&self)->R {
  let mut seen=std::collections::HashSet::new();
  if self.pins.len()>256{return Err("最多固定 256 个应用".into())}
  for id in &self.pins {
   let valid=matches!(id.as_str(),"VS Code"|"GitHub"|"Docker"|"Postman"|"Git"|"终端"|"Chrome"|"Figma"|"Notion"|"Slack"|"Firefox"|"Blender")
    || (id.len()==64&&id.bytes().all(|b|b.is_ascii_hexdigit())) || (id.starts_with("exe:")&&self.portables.contains_key(id));
   if !valid||!seen.insert(id){return Err("Dock 项目无效或重复".into())}
  }
  Ok(())
 }
 // Only the untouched legacy pair is a preset. Keep custom names, contents,
 // order and an explicitly empty list when upgrading an existing profile.
 fn init_cards(&mut self){
  let old=[("dev","开发工具",["VS Code","GitHub","Docker","Postman","Git","终端"]),
           ("daily","日常应用",["Chrome","Figma","Notion","Slack","Firefox","Blender"])];
  if self.cards.is_none(){
   if let Some(groups)=self.app_groups.take(){
    self.cards=Some(groups.into_iter().zip(old).map(|(apps,(id,name,_))|AppCard{id:id.into(),name:name.into(),apps}).collect());
   }
  }
  if self.cards.as_ref().is_none_or(|cards|cards.len()==2 && cards.iter().zip(old).all(|(c,(id,name,items))|c.id==id && c.name==name && c.apps==items)){
   self.cards=Some(vec![AppCard{id:"default".into(),name:"默认分组".into(),apps:vec![]}]);
  }
 }
 pub fn active(&self,id:&str)->bool{self.enabled.get(id)==Some(&true)&&!self.blocked.iter().any(|v|v==id)&&(!TOOLS.contains(&id)||self.active("ai"))}
 pub fn plugin(&mut self,id:&str,op:&str)->R{
 if !CATALOG.iter().any(|v|v.0==id){return Err("未知插件".into())}
 if id=="ai"&&op=="remove"&&TOOLS.iter().any(|v|self.enabled.contains_key(*v)){return Err("请先卸载 OpenCode / Codex 适配器".into())}
 if id=="ai"&&op=="disable"&&TOOLS.iter().any(|v|self.active(v)){return Err("请先停用已启用的 AI 适配器".into())}
 if TOOLS.contains(&id)&&matches!(op,"install"|"enable")&&!self.active("ai"){return Err("请先安装并启用 AI 工作空间".into())}
 if op!="install"&&!self.enabled.contains_key(id){return Err("插件尚未安装".into())}
 match op{
  "install"=>{if self.enabled.contains_key(id)&&!self.blocked.iter().any(|x|x==id){return Err("已安装相同版本".into())}if id=="apps"{self.init_cards()}self.blocked.retain(|v|v!=id);self.hidden_cards.retain(|v|v!=id);self.enabled.insert(id.into(),true);},
 "enable"|"disable"=>{self.enabled.insert(id.into(),op=="enable");},
 "remove"=>{self.enabled.remove(id);self.blocked.retain(|v|v!=id);self.hidden.retain(|v|v!=id);self.hidden_cards.retain(|v|v!=id);self.positions.remove(id);
    match id{"monitor"=>{self.interval=2;self.monitor_card=MonitorCardConfig::default()},"dock"=>self.pins.clear(),"apps"=>{self.groups.clear();self.app_groups=None;self.cards=None},"ai"=>{self.projects.clear();self.recent.clear()},"fnmusic"=>{},_=>{self.tools.remove(id);self.recent.retain(|(_,t)|t!=id)}}},
 _=>return Err("不支持的操作".into())} Ok(())
 }
}
pub fn validate_todo(value:&Value)->R<()> {
 use std::collections::{HashMap,HashSet};
 let obj=value.as_object().ok_or("待办数据格式无效")?;
 let projects=obj.get("projects").and_then(Value::as_array).ok_or("待办项目数据无效")?;
 let todos=obj.get("todos").and_then(Value::as_array).ok_or("待办任务数据无效")?;
 let widgets=obj.get("widgets").and_then(Value::as_array).ok_or("桌面卡片数据无效")?;
 if projects.len()>100||todos.len()>5000||widgets.len()>50{return Err("待办数据超过数量限制".into())}
 let mut project_ids:HashSet<&str>=HashSet::new();
 let mut project_statuses:HashMap<&str,HashSet<&str>>=HashMap::new();
 let mut status_ids:HashSet<&str>=HashSet::new();
 let mut has_inbox=false;
 for p in projects {
  let p=p.as_object().ok_or("待办项目数据无效")?;
  let id=p.get("id").and_then(Value::as_str).filter(|v|!v.is_empty()&&v.len()<=64).ok_or("待办项目 ID 无效")?;
  if !project_ids.insert(id){return Err("待办项目 ID 重复".into())}
  if id=="inbox"{has_inbox=true}
  p.get("name").and_then(Value::as_str).map(str::trim).filter(|v|!v.is_empty()&&v.chars().count()<=24).ok_or("待办项目名称无效")?;
  let statuses=p.get("statuses").and_then(Value::as_array).ok_or("项目状态无效")?;
  if statuses.is_empty()||statuses.len()>20{return Err("项目状态数量无效".into())}
  let (mut has_done,mut has_open)=(false,false);
  let mut owned:HashSet<&str>=HashSet::new();
  for s in statuses {
   let s=s.as_object().ok_or("项目状态无效")?;
   let sid=s.get("id").and_then(Value::as_str).filter(|v|!v.is_empty()&&v.len()<=64).ok_or("状态 ID 无效")?;
   if !status_ids.insert(sid){return Err("状态 ID 重复".into())}
   s.get("name").and_then(Value::as_str).map(str::trim).filter(|v|!v.is_empty()&&v.chars().count()<=16).ok_or("状态名称无效")?;
   let done=s.get("isDone").and_then(Value::as_bool).unwrap_or(false);
   if done{has_done=true}else{has_open=true}
   owned.insert(sid);
  }
  if !has_done||!has_open{return Err("每个项目需要至少一个普通状态和一个完成状态".into())}
  project_statuses.insert(id,owned);
 }
 if !has_inbox{return Err("待办数据缺少收件箱".into())}
 let mut task_ids:HashSet<&str>=HashSet::new();
 for t in todos {
  let t=t.as_object().ok_or("待办任务数据无效")?;
  let id=t.get("id").and_then(Value::as_str).filter(|v|!v.is_empty()&&v.len()<=64).ok_or("任务 ID 无效")?;
  if !task_ids.insert(id){return Err("任务 ID 重复".into())}
  t.get("title").and_then(Value::as_str).map(str::trim).filter(|v|!v.is_empty()&&v.chars().count()<=120).ok_or("任务标题无效")?;
  let pid=t.get("projectId").and_then(Value::as_str).ok_or("任务项目无效")?;
  if !project_ids.contains(pid){return Err("任务引用了不存在的项目".into())}
  let sid=t.get("statusId").and_then(Value::as_str).ok_or("任务状态无效")?;
  if !project_statuses.get(pid).is_some_and(|owned|owned.contains(sid)){return Err("任务引用的状态不属于该项目".into())}
 }
 let mut widget_ids:HashSet<&str>=HashSet::new();
 for w in widgets {
  let w=w.as_object().ok_or("桌面卡片数据无效")?;
  let id=w.get("id").and_then(Value::as_str).filter(|v|!v.is_empty()&&v.len()<=64).ok_or("桌面卡片 ID 无效")?;
  if !widget_ids.insert(id){return Err("桌面卡片 ID 重复".into())}
  let kind=w.get("type").and_then(Value::as_str).ok_or("桌面卡片类型无效")?;
  if !matches!(kind,"list"|"board"|"calendar"){return Err("桌面卡片类型无效".into())}
  let pid=w.get("projectId").and_then(Value::as_str).ok_or("桌面卡片项目无效")?;
  if kind=="board"&&!project_ids.contains(pid){return Err("桌面卡片引用了不存在的项目".into())}
  if kind!="board"&&pid!="all"&&!project_ids.contains(pid){return Err("桌面卡片引用了不存在的项目".into())}
  match w.get("range") {
   None=>{},
   Some(Value::String(v)) if v=="month"||v=="week"=>{},
   Some(_)=>return Err("桌面卡片日历视图无效".into()),
  }
 }
 if serde_json::to_vec(value).map_err(|_|"待办数据无法序列化")?.len()>TODO_LIMIT{return Err("待办数据超过大小限制".into())}
 Ok(())
}
pub struct Store{pub db:Connection,pub cfg:Config,pub safe:bool,pub last:Option<(String,Instant)>,pub pomodoro:pomodoro::Runtime}
pub struct Host(pub Mutex<Store>);
impl Store{
 pub fn open(path:&Path,safe:bool)->R<Self>{
 let db=Connection::open(path).map_err(|_|"数据库打开失败")?;
 // Keep the synchronous UI/background polls from blocking on SQLite fsyncs:
 // WAL + NORMAL keeps writes fast while still being crash-safe for this app.
 let _=db.busy_timeout(Duration::from_secs(3));
 let _=db.execute_batch("PRAGMA journal_mode=WAL;PRAGMA synchronous=NORMAL;");
  db.execute_batch("CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY,value TEXT NOT NULL);CREATE TABLE IF NOT EXISTS packages(id TEXT PRIMARY KEY,body BLOB NOT NULL);CREATE TABLE IF NOT EXISTS startup(attempts INTEGER);CREATE TABLE IF NOT EXISTS todo(id INTEGER PRIMARY KEY CHECK(id=1),value TEXT NOT NULL);CREATE TABLE IF NOT EXISTS todo_sync(id INTEGER PRIMARY KEY CHECK(id=1),token TEXT NOT NULL DEFAULT '',repo TEXT NOT NULL DEFAULT '',branch TEXT NOT NULL DEFAULT 'main',path TEXT NOT NULL DEFAULT 'xstar-todos.json',last_sha TEXT NOT NULL DEFAULT '',last_local_hash TEXT NOT NULL DEFAULT '',last_sync_at INTEGER NOT NULL DEFAULT 0);CREATE TABLE IF NOT EXISTS pomodoro(id INTEGER PRIMARY KEY CHECK(id=1),value TEXT NOT NULL);CREATE TABLE IF NOT EXISTS fnmusic_settings(id INTEGER PRIMARY KEY CHECK(id=1),address TEXT NOT NULL,username TEXT NOT NULL,password TEXT NOT NULL DEFAULT '',token TEXT NOT NULL DEFAULT '',updated_at INTEGER NOT NULL DEFAULT 0);CREATE TABLE IF NOT EXISTS fnmusic_tracks(guid TEXT PRIMARY KEY,title TEXT NOT NULL,artist TEXT NOT NULL,album TEXT NOT NULL,quality TEXT NOT NULL,duration_ms INTEGER NOT NULL DEFAULT 0,cover_id TEXT);INSERT INTO startup SELECT 0 WHERE NOT EXISTS(SELECT 1 FROM startup);").map_err(|_|"数据库初始化失败")?;
 let failures:i32=db.query_row("SELECT attempts FROM startup",[],|r|r.get(0)).map_err(|_|"启动记录损坏")?;
 db.execute("UPDATE startup SET attempts=attempts+1",[]).map_err(|_|"无法写入启动记录")?;
 use rusqlite::OptionalExtension;
 let text:Option<String>=db.query_row("SELECT value FROM settings WHERE id=1",[],|r|r.get(0)).optional().map_err(|_|"读取失败")?;
  let mut cfg:Config=serde_json::from_str(text.as_deref().unwrap_or("{\"interval\":2}")).map_err(|_|"配置损坏，已保留原文件")?;
  if cfg.enabled.contains_key("apps"){cfg.init_cards()}
 for id in cfg.enabled.keys(){let bytes:Vec<u8>=db.query_row("SELECT body FROM packages WHERE id=?",[id],|r|r.get(0)).unwrap_or_default();if identify(&bytes).ok().as_ref()!=Some(id){cfg.blocked.push(id.clone())}}
  let pomodoro=load_pomodoro(&db);
  Ok(Self{db,cfg,safe:safe||failures>=2,last:None,pomodoro})
 }
 // Seed only an unconfigured profile. A deliberately emptied Dock or removed
 // plugin must stay that way across restarts, including after an upgrade.
 pub fn init_desktop(&mut self)->R {
  if self.safe || self.db.query_row("SELECT EXISTS(SELECT 1 FROM settings WHERE id=1)",[],|r|r.get::<_,bool>(0)).map_err(|_|"读取配置失败")? {return Ok(())}
  let mut next=self.cfg.clone();
  next.pins=["Chrome","VS Code","终端","Figma","Notion","Slack"].map(String::from).to_vec();
  let err="初始化桌面失败";
  let tx=self.db.transaction().map_err(|_|err)?;
  for id in WIDGETS.into_iter().chain(TOOLS) {
   next.plugin(id,"install")?;
   tx.execute("INSERT OR REPLACE INTO packages VALUES(?,?)",rusqlite::params![id,package(id)?]).map_err(|_|err)?;
  }
  tx.execute("INSERT INTO settings VALUES(1,?)",[serde_json::to_string(&next).map_err(|_|err)?]).map_err(|_|err)?;
  tx.commit().map_err(|_|err)?;
  self.cfg=next;
  Ok(())
 }
 pub fn load_todo(&self)->R<Option<Value>> {
  use rusqlite::OptionalExtension;
  let text:Option<String>=self.db.query_row("SELECT value FROM todo WHERE id=1",[],|r|r.get(0)).optional().map_err(|_|"读取待办数据失败")?;
  match text {
   Some(text)=>{let value:Value=serde_json::from_str(&text).map_err(|_|"待办数据损坏")?;validate_todo(&value)?;Ok(Some(value))},
   None=>Ok(None),
  }
 }
 pub fn save_todo(&mut self,value:&Value)->R<()> {
  validate_todo(value)?;
  let text=serde_json::to_string(value).map_err(|_|"待办数据无法保存")?;
  let tx=self.db.transaction().map_err(|_|"保存待办数据失败")?;
  tx.execute("INSERT OR REPLACE INTO todo(id,value) VALUES(1,?)",[text]).map_err(|_|"保存待办数据失败")?;
  tx.commit().map_err(|_|"保存待办数据失败")?;
  Ok(())
 }
 pub fn save_pomodoro(&mut self)->R<()> {
  let text=self.pomodoro.to_json()?;
  if text.len()>pomodoro::LIMIT{return Err("番茄时钟数据超过大小限制".into())}
  let tx=self.db.transaction().map_err(|_|"保存番茄时钟数据失败")?;
  tx.execute("INSERT OR REPLACE INTO pomodoro(id,value) VALUES(1,?)",[text]).map_err(|_|"保存番茄时钟数据失败")?;
  tx.commit().map_err(|_|"保存番茄时钟数据失败")?;
  Ok(())
 }
 pub fn commit(&mut self,mut next:Config,op:Option<(&str,&str)>)->R{
  next.portables.retain(|key,_|next.pins.contains(key));
 let err="保存失败，已保留上一次配置";
 let tx=self.db.transaction().map_err(|_|err)?;
 match op{
  Some((id,"install"))=>{tx.execute("INSERT OR REPLACE INTO packages VALUES(?,?)",rusqlite::params![id,package(id)?]).map_err(|_|err)?;},
  Some((id,"remove"))=>{
   tx.execute("DELETE FROM packages WHERE id=?",[id]).map_err(|_|err)?;
   if id=="todo"{tx.execute("DELETE FROM todo",[]).map_err(|_|err)?;tx.execute("DELETE FROM todo_sync",[]).map_err(|_|err)?;}
    if id=="pomodoro"{tx.execute("DELETE FROM pomodoro",[]).map_err(|_|err)?;}
    if id=="fnmusic"{tx.execute("DELETE FROM fnmusic_settings",[]).map_err(|_|err)?;tx.execute("DELETE FROM fnmusic_tracks",[]).map_err(|_|err)?;}
  },_=>()}
 tx.execute("INSERT OR REPLACE INTO settings VALUES(1,?)",[serde_json::to_string(&next).map_err(|_|err)?]).map_err(|_|err)?;
 tx.commit().map_err(|_|err)?;self.cfg=next;
 if op==Some(("pomodoro","remove")){self.pomodoro=pomodoro::Runtime::default();}
 Ok(())
 }
}
fn load_pomodoro(db:&Connection)->pomodoro::Runtime{
 use rusqlite::OptionalExtension;
 let text:Option<String>=match db.query_row("SELECT value FROM pomodoro WHERE id=1",[],|r|r.get(0)).optional(){
  Ok(text)=>text,
  Err(_)=>None,
 };
 text.and_then(|text|pomodoro::Runtime::from_json(&text,crate::notify::now_ms()).ok()).unwrap_or_default()
}
#[cfg(test)]mod tests{
  use super::*;
  #[test]fn dock_validates_old_and_new_ids(){
   let mut cfg=Config::default();cfg.pins=vec!["Chrome".into(),"a".repeat(64)];
   assert!(cfg.validate_pins().is_ok());
   for bad in ["Chrome","C:\\test.exe","exe:unknown","file:abc"]{
    cfg.pins.push(bad.into());assert!(cfg.validate_pins().is_err());cfg.pins.pop();
   }
  }
  #[test]fn card_desktop_references(){
   let mut card=AppCard{id:"test".into(),name:"文件".into(),apps:vec![format!("file:{}","b".repeat(64)),"Chrome".into()]};
   assert!(validate_cards(std::slice::from_ref(&card)).is_ok());
   card.apps[0]="file:../sample".into();assert!(validate_cards(&[card]).is_err());
  }
  #[test]fn upgrade_cards_preserves_edits(){
   let mut cfg:Config=serde_json::from_str(r#"{"app_groups":[["Chrome"],[]]}"#).unwrap();
   cfg.init_cards();
   assert_eq!(cfg.cards.as_ref().unwrap()[0].apps,["Chrome"]);
   cfg.cards=Some(vec![]);cfg.init_cards();assert!(cfg.cards.unwrap().is_empty());
   let mut preset:Config=serde_json::from_str(r#"{"app_groups":[["VS Code","GitHub","Docker","Postman","Git","终端"],["Chrome","Figma","Notion","Slack","Firefox","Blender"]]}"#).unwrap();
   preset.init_cards();assert_eq!(preset.cards.unwrap().len(),1);
  }
  #[test]fn card_compatibility(){
   let old:Config=serde_json::from_str(r#"{"app_groups":[["Chrome"],[]]}"#).unwrap();
   assert!(old.cards.is_none() && old.app_groups.unwrap()[0]==["Chrome"]);
   let card=AppCard{id:"tools".into(),name:"工具".into(),apps:vec!["a".repeat(64)]};
   assert!(validate_cards(&[card.clone(),card.clone()]).is_err());
   let mut cfg=Config::default();cfg.cards=Some(vec![card]);
   let restored:Config=serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
   assert!(validate_cards(restored.cards.as_ref().unwrap()).is_ok());
   assert_eq!(restored.cards.unwrap()[0].name,"工具");
  }
 #[test]fn desktop_defaults_are_one_time(){
  let mut store=Store::open(Path::new(":memory:"),false).unwrap();
  store.init_desktop().unwrap();
  assert_eq!(store.cfg.pins.len(),6);
  let cards=store.cfg.cards.as_ref().unwrap();
  assert_eq!(cards.len(),1);assert_eq!(cards[0].name,"默认分组");assert!(cards[0].apps.is_empty());
  assert!(CATALOG.iter().filter(|(id,_,_)|*id!="pomodoro"&&*id!="fnmusic").all(|(id,_,_)|store.cfg.active(id)));
  assert!(!store.cfg.enabled.contains_key("pomodoro"));
  assert!(!store.cfg.enabled.contains_key("fnmusic"));
  let mut next=store.cfg.clone();
  next.plugin("dock","remove").unwrap();
  store.commit(next,Some(("dock","remove"))).unwrap();
  store.init_desktop().unwrap();
  assert!(!store.cfg.active("dock") && store.cfg.pins.is_empty());
 }
 #[test]fn tamper(){let mut b=package("monitor").unwrap();assert_eq!(identify(&b).unwrap(),"monitor");b.push(0);assert!(identify(&b).is_err());}
 #[test]fn dependencies(){let mut c=Config::default();assert!(c.plugin("codex","install").is_err());c.plugin("ai","install").unwrap();c.plugin("codex","install").unwrap();assert!(c.plugin("ai","disable").is_err());c.plugin("codex","disable").unwrap();assert!(c.plugin("ai","remove").is_err());}
 #[test]fn rollback(){let mut db=Store::open(Path::new(":memory:"),false).unwrap();let mut next=db.cfg.clone();next.plugin("clock","install").unwrap();db.db.execute_batch("DROP TABLE settings").unwrap();assert!(db.commit(next,Some(("clock","install"))).is_err());assert!(db.cfg.enabled.is_empty());assert_eq!(db.db.query_row("SELECT count(*) FROM packages",[],|r|r.get::<_,i64>(0)).unwrap(),0);}
 fn todo_fixture()->Value{
  serde_json::json!({
   "projects":[
    {"id":"inbox","name":"收件箱","color":"#38bdf8","statuses":[
     {"id":"s1","name":"待办","color":"#60a5fa","isDone":false},
     {"id":"s2","name":"已完成","color":"#34d399","isDone":true}
    ]},
    {"id":"p1","name":"项目","color":"#818cf8","statuses":[
     {"id":"s3","name":"进行中","color":"#f59e0b","isDone":false},
     {"id":"s4","name":"完成","color":"#34d399","isDone":true}
    ]}
   ],
   "todos":[
    {"id":"t1","title":"任务","notes":"","projectId":"inbox","statusId":"s1","priority":"high","dueDate":null,"position":0,"previousStatusId":null,"createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z"},
    {"id":"t2","title":"完成的任务","notes":"","projectId":"inbox","statusId":"s2","priority":"none","dueDate":"2026-01-02","position":0,"previousStatusId":"s1","createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z"}
   ],
   "widgets":[
    {"id":"w1","type":"list","projectId":"all","x":20,"y":90,"w":344,"h":340,"z":1},
    {"id":"w2","type":"board","projectId":"p1","x":400,"y":90,"w":460,"h":340,"z":2}
   ]
  })
 }
 #[test]fn todo_validation_rejects_invalid_references(){
  assert!(validate_todo(&todo_fixture()).is_ok());
  let mut bad=todo_fixture();bad["projects"][0]["id"]="other".into();assert!(validate_todo(&bad).is_err());
  let mut bad=todo_fixture();bad["projects"][1]["statuses"]=serde_json::json!([{"id":"s3","name":"进行中","color":"#f59e0b","isDone":false}]);assert!(validate_todo(&bad).is_err());
  let mut bad=todo_fixture();bad["projects"][1]["statuses"][0]["id"]="s1".into();assert!(validate_todo(&bad).is_err());
  let mut bad=todo_fixture();bad["todos"][0]["statusId"]="s3".into();assert!(validate_todo(&bad).is_err());
  let mut bad=todo_fixture();bad["widgets"][1]["projectId"]="missing".into();assert!(validate_todo(&bad).is_err());
  let mut bad=todo_fixture();bad["widgets"][0]["type"]="other".into();assert!(validate_todo(&bad).is_err());
  let mut calendar=todo_fixture();calendar["widgets"][1]=serde_json::json!({"id":"w3","type":"calendar","projectId":"all","range":"week","x":20,"y":90,"w":420,"h":380,"z":3});assert!(validate_todo(&calendar).is_ok());
  let mut bad=todo_fixture();bad["widgets"][1]=serde_json::json!({"id":"w3","type":"calendar","projectId":"missing"});assert!(validate_todo(&bad).is_err());
  let mut bad=todo_fixture();bad["widgets"][1]=serde_json::json!({"id":"w3","type":"calendar","projectId":"all","range":"year"});assert!(validate_todo(&bad).is_err());
 }
 #[test]fn todo_disable_keeps_data_and_uninstall_clears_it(){
  let mut store=Store::open(Path::new(":memory:"),false).unwrap();
  let mut cfg=store.cfg.clone();cfg.plugin("todo","install").unwrap();
  store.commit(cfg,Some(("todo","install"))).unwrap();
  store.save_todo(&todo_fixture()).unwrap();
  assert_eq!(store.load_todo().unwrap().unwrap()["todos"].as_array().unwrap().len(),2);
  let mut cfg=store.cfg.clone();cfg.plugin("todo","disable").unwrap();
  store.commit(cfg,Some(("todo","disable"))).unwrap();
  assert!(!store.cfg.active("todo"));
  assert!(store.load_todo().unwrap().is_some());
  let mut cfg=store.cfg.clone();cfg.plugin("todo","remove").unwrap();
  store.commit(cfg,Some(("todo","remove"))).unwrap();
  assert!(!store.cfg.enabled.contains_key("todo"));
  assert!(store.load_todo().unwrap().is_none());
 }
 #[test]fn pomodoro_disable_keeps_data_and_uninstall_clears_it(){
  let mut store=Store::open(Path::new(":memory:"),false).unwrap();
  let mut cfg=store.cfg.clone();cfg.plugin("pomodoro","install").unwrap();
  store.commit(cfg,Some(("pomodoro","install"))).unwrap();
  let mut settings=store.pomodoro.settings.clone();settings.work_min=42;
  store.pomodoro.set_settings(settings,1_000).unwrap();
  store.save_pomodoro().unwrap();
  let mut cfg=store.cfg.clone();cfg.plugin("pomodoro","disable").unwrap();
  store.commit(cfg,Some(("pomodoro","disable"))).unwrap();
  assert!(!store.cfg.active("pomodoro"));
  let kept=load_pomodoro(&store.db);
  assert_eq!(kept.settings.work_min,42);
  let mut cfg=store.cfg.clone();cfg.plugin("pomodoro","remove").unwrap();
  store.commit(cfg,Some(("pomodoro","remove"))).unwrap();
  assert!(!store.cfg.enabled.contains_key("pomodoro"));
  let count:i64=store.db.query_row("SELECT count(*) FROM pomodoro",[],|r|r.get(0)).unwrap();
  assert_eq!(count,0);
  assert_eq!(store.pomodoro.settings.work_min,25);
 }
  #[test]fn pomodoro_is_installed_from_catalog_without_becoming_a_default_widget(){
  assert!(CATALOG.iter().any(|(id,_,_)|*id=="pomodoro"));
  assert!(!WIDGETS.contains(&"pomodoro"));
  assert!(SAFE_HIDDEN.contains(&"pomodoro"));
   assert_eq!(identify(&package("pomodoro").unwrap()).unwrap(),"pomodoro");
  }
  #[test]fn fnmusic_is_available_without_becoming_a_default_widget(){
   assert!(CATALOG.iter().any(|(id,_,_)|*id=="fnmusic"));
   assert!(!WIDGETS.contains(&"fnmusic"));
   assert!(SAFE_HIDDEN.contains(&"fnmusic"));
   assert_eq!(identify(&package("fnmusic").unwrap()).unwrap(),"fnmusic");
   let mut store=Store::open(Path::new(":memory:"),false).unwrap();
   store.db.execute("INSERT INTO fnmusic_tracks(guid,title,artist,album,quality,duration_ms,cover_id) VALUES('g1','T','A','B','标准',1000,NULL)",[]).unwrap();
   store.db.execute("INSERT INTO fnmusic_settings(id,address,username,password,token,updated_at) VALUES(1,'https://nas.example/music','u','p','t',1)",[]).unwrap();
   let mut cfg=store.cfg.clone();cfg.plugin("fnmusic","install").unwrap();
   store.commit(cfg,Some(("fnmusic","install"))).unwrap();
   assert!(store.cfg.active("fnmusic"));
   let mut cfg=store.cfg.clone();cfg.plugin("fnmusic","disable").unwrap();
   store.commit(cfg,Some(("fnmusic","disable"))).unwrap();
   assert!(!store.cfg.active("fnmusic"));
   let mut cfg=store.cfg.clone();cfg.plugin("fnmusic","remove").unwrap();
   store.commit(cfg,Some(("fnmusic","remove"))).unwrap();
   assert!(!store.cfg.enabled.contains_key("fnmusic"));
  }
  #[test]fn display_config_defaults_roundtrip_and_dock_anchor_validation(){
   let cfg:Config=serde_json::from_str("{}").unwrap();
   assert_eq!(cfg.displays.desktop,SurfaceScope::Primary);
   assert_eq!(cfg.displays.dock,DockScope::Primary);
   assert_eq!(cfg.displays.notifications,NotifyScope::Primary);
   assert_eq!(cfg.displays.cards,CardScope::Shared);
   assert!(cfg.dock_anchors.is_empty());
   let scoped:Config=serde_json::from_str(r#"{"displays":{"desktop":"all","dock":"primary","notifications":"primary","cards":"per_monitor"},"card_monitors":{"group-a":"m1234abcd"}}"#).unwrap();
   assert_eq!(scoped.displays.cards,CardScope::PerMonitor);
   assert_eq!(scoped.card_monitors["group-a"],"m1234abcd");
   let round=serde_json::from_str::<Config>(&serde_json::to_string(&scoped).unwrap()).unwrap();
   assert_eq!(round.displays.cards,CardScope::PerMonitor);
   assert_eq!(round.card_monitors["group-a"],"m1234abcd");
   let cfg:Config=serde_json::from_str(r#"{"displays":{"desktop":"all","dock":"per_monitor","notifications":"source"},"dock_anchors":{"m1234abcd":{"edge":2,"offset":40}},"notification_anchors":{"m1234abcd":{"edge":0,"offset":100,"inset":12,"free":[100,200]}},"notification_free_monitor":"m1234abcd"}"#).unwrap();
   assert_eq!(cfg.notification_anchors["m1234abcd"].free, Some((100, 200)));
   assert_eq!(cfg.notification_free_monitor.as_deref(), Some("m1234abcd"));
   assert_eq!(cfg.displays.desktop,SurfaceScope::All);
   assert_eq!(cfg.displays.dock,DockScope::PerMonitor);
   assert_eq!(cfg.displays.notifications,NotifyScope::Source);
   let anchor=cfg.dock_anchors.get("m1234abcd").unwrap();
   assert_eq!((anchor.edge,anchor.offset),(2,40.0));
   assert!(anchor.validate().is_ok());
   assert!(DockAnchor{edge:4,offset:40.}.validate().is_err());
   assert!(DockAnchor{edge:0,offset:2.}.validate().is_err());
   // Older settings without display fields keep the single-primary behavior.
   let legacy:Config=serde_json::from_str(r#"{"interval":2,"dock_always_on_top":true}"#).unwrap();
   assert_eq!(legacy.displays,DisplayConfig::default());
  }
 }
