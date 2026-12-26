#![cfg_attr(not(debug_assertions),windows_subsystem="windows")]
 mod store;
mod displays;
#[cfg(debug_assertions)]
mod test_bridge;
mod desktop;
mod desktop_files;
mod tasks;
mod file_actions;
mod launcher;
mod bar;
mod dock;
mod attention;
mod notify;
mod tray;
mod toast;
mod notification_dock;
mod notification_panel;
mod dock_popup;
mod show_desktop;
mod native_taskbar;
 mod pomodoro;
mod todo_sync;
mod fnmusic;
mod power;
mod wallpapers;
mod wallpaper_engine;
mod workshop;
mod monitor;
// Keep WebView2 renderers/audio alive while hidden, occluded or unfocused.
// Wry replaces its defaults when custom arguments are supplied, so the default
// disabled features are kept alongside the occlusion/backgrounding switches.
// HardwareMediaKeyHandling is disabled because Windows' system media controls
// integration was delivering a pause action right after playback started,
// which made the desktop music card pause itself.
pub fn browser_args() -> &'static str {
    static ARGS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ARGS.get_or_init(|| {
        let base = String::from("--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion,IntensiveWakeUpThrottling,HardwareMediaKeyHandling");
        #[cfg(debug_assertions)]
        if let Ok(extra) = std::env::var("XSTAR_WEBVIEW_ARGS") {
            let extra = extra.trim();
            if !extra.is_empty() {
                return format!("{base} {extra}");
            }
        }
        base
    })
}
use std::{path::PathBuf,process::Command,sync::Mutex,time::Duration};
 use serde::{Deserialize,Serialize};
 use serde_json::Value;
use tauri::{Emitter,Manager,State};
use store::{Config,Host,Store,R,SAFE_HIDDEN};
static EXITING:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);

 #[derive(Clone,Serialize)]struct PluginInfo{id:String,name:String,installed:bool,enabled:bool,blocked:bool,requires:Vec<String>,description:String}
#[derive(Clone,Deserialize)]struct Launch{tool:String,project:String}
 fn home(app:&tauri::AppHandle)->R<PathBuf>{app.path().app_data_dir().map_err(|_|"无法定位应用数据目录".into())}
fn snapshot(s:&Store)->Config{let mut cfg=s.cfg.clone();cfg.portables.clear();cfg}
 fn plugins(s:&Store)->Vec<PluginInfo>{store::CATALOG.iter().map(|(id,n,d)|PluginInfo{id:(*id).into(),name:(*n).into(),installed:s.cfg.enabled.contains_key(*id),enabled:s.cfg.active(id),blocked:s.cfg.blocked.iter().any(|x|x==id),requires:if store::TOOLS.contains(id){vec!["ai".into()]}else{vec![]},description:(*d).into()}).collect()}

 #[tauri::command]
fn get_plugins(host:State<'_,Host>)->R<Vec<PluginInfo>>{let s=host.0.lock().map_err(|_|"状态锁定失败")?;Ok(plugins(&s))}
 #[tauri::command]
fn get_config(host:State<'_,Host>)->R<Config>{
 let s=host.0.lock().map_err(|_|"状态锁定失败")?;
 s.db.execute("UPDATE startup SET attempts=0",[]).map_err(|_|"启动记录写入失败")?;
 let mut cfg=snapshot(&s);
 cfg.safe_mode=s.safe;
 if s.safe {cfg.hidden=SAFE_HIDDEN.map(String::from).to_vec()}
 Ok(cfg)
}
 #[tauri::command]
async fn set_plugin(app:tauri::AppHandle,host:State<'_,Host>,id:String,op:String)->R<Vec<PluginInfo>>{
 let list;
 {
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;let mut n=s.cfg.clone();n.plugin(&id,&op)?;s.commit(n,Some((&id,&op)))?;
  if id=="pomodoro"&&op=="disable"{
   let now=notify::now_ms();
   let _=s.pomodoro.pause(now);
   if let Err(e)=s.save_pomodoro(){eprintln!("pomodoro save: {e}");}
  }
  list=plugins(&s);
 }
 // The independent Dock window is created at startup only when the plugin is
 // already active. Enabling it later must create and show that window too,
 // otherwise the desktop falls back to the inline footer Dock. Building a
 // window touches the UI thread, so this command stays async to keep it free.
 if id=="dock"{
  let _=bar::prepare_desktop_dock(&app);
  let _=bar::sync_desktop_dock(&app);
  crate::native_taskbar::apply(&app);
  crate::show_desktop::refresh(&app);
 }
 Ok(list)
}
 #[derive(Clone,Serialize)]
struct TodoChanged{state:Value,origin:Option<String>}
#[tauri::command]
fn get_todo_state(host:State<'_,Host>)->R<Option<Value>>{
 let s=host.0.lock().map_err(|_|"状态锁定失败")?;
 if !s.cfg.enabled.contains_key("todo"){return Err("待办插件尚未安装".into())}
 if !s.cfg.active("todo"){return Err("待办插件已停用".into())}
 if s.safe{return Err("安全模式下无法读取待办数据".into())}
 s.load_todo()
}
#[tauri::command]
fn save_todo_state(app:tauri::AppHandle,host:State<'_,Host>,state:Value,origin:Option<String>)->R<()>{
 let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
 if !s.cfg.active("todo"){return Err("待办插件未启用".into())}
 if s.safe{return Err("安全模式下无法修改待办数据".into())}
 s.save_todo(&state)?;
 drop(s);
 let _=app.emit("todo-changed",TodoChanged{state,origin});
 Ok(())
}
fn pomodoro_allowed(s:&Store)->R<()>{
 if !s.cfg.enabled.contains_key("pomodoro"){return Err("番茄时钟插件尚未安装".into())}
 if !s.cfg.active("pomodoro"){return Err("番茄时钟插件已停用".into())}
 if s.safe{return Err("安全模式下无法使用番茄时钟".into())}
 Ok(())
}
#[tauri::command]
fn get_pomodoro_state(host:State<'_,Host>)->R<pomodoro::Snapshot>{
 let s=host.0.lock().map_err(|_|"状态锁定失败")?;
 pomodoro_allowed(&s)?;
 Ok(s.pomodoro.snapshot(notify::now_ms()))
}
#[tauri::command]
fn pomodoro_action(app:tauri::AppHandle,host:State<'_,Host>,action:String)->R<pomodoro::Snapshot>{
 let snapshot:pomodoro::Snapshot;
 {
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
  pomodoro_allowed(&s)?;
  let before=s.pomodoro.clone();
  let now=notify::now_ms();
  let result=match action.as_str(){
   "start"=>s.pomodoro.start(now),
   "pause"=>s.pomodoro.pause(now),
   "resume"=>s.pomodoro.resume(now),
   "skip"=>s.pomodoro.skip(now),
   "reset"=>s.pomodoro.reset(),
   _=>Err("不支持的番茄时钟操作".into()),
  };
  if let Err(e)=result{s.pomodoro=before;return Err(e)}
  if let Err(e)=s.save_pomodoro(){s.pomodoro=before;return Err(e)}
  snapshot=s.pomodoro.snapshot(notify::now_ms());
 }
 let _=app.emit("pomodoro-changed",&snapshot);
 Ok(snapshot)
}
#[tauri::command]
fn pomodoro_set_settings(app:tauri::AppHandle,host:State<'_,Host>,settings:pomodoro::Settings)->R<pomodoro::Snapshot>{
 let snapshot:pomodoro::Snapshot;
 {
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
  pomodoro_allowed(&s)?;
  let before=s.pomodoro.clone();
  let now=notify::now_ms();
  if let Err(e)=s.pomodoro.set_settings(settings,now){s.pomodoro=before;return Err(e)}
  if let Err(e)=s.save_pomodoro(){s.pomodoro=before;return Err(e)}
  snapshot=s.pomodoro.snapshot(now);
 }
 let _=app.emit("pomodoro-changed",&snapshot);
 Ok(snapshot)
}
#[cfg(windows)]
fn pick_json_file(app:&tauri::AppHandle,save:bool,default_name:&str,title:&str)->R<Option<PathBuf>>{
 use windows::core::{PCWSTR,PWSTR};
 use windows::Win32::Foundation::HWND;
 use windows::Win32::UI::Controls::Dialogs::{GetOpenFileNameW,GetSaveFileNameW,OPENFILENAMEW,OFN_EXPLORER,OFN_FILEMUSTEXIST,OFN_HIDEREADONLY,OFN_NOCHANGEDIR,OFN_OVERWRITEPROMPT,OFN_PATHMUSTEXIST};
 let owner:HWND=app.get_webview_window("panel").and_then(|w|w.hwnd().ok()).unwrap_or_default();
 let wide=|value:&str|->Vec<u16>{value.encode_utf16().chain(std::iter::once(0)).collect()};
 let title_w=wide(title);
 let mut filter_w:Vec<u16>=Vec::new();
 for (label,pattern) in [("Todo 备份 (*.json)","*.json"),("所有文件 (*.*)","*.*")] {
  filter_w.extend(label.encode_utf16());filter_w.push(0);
  filter_w.extend(pattern.encode_utf16());filter_w.push(0);
 }
 filter_w.push(0);
 let mut buffer:Vec<u16>=vec![0u16;1024];
 if save {for (i,ch) in default_name.encode_utf16().enumerate(){if i+1<buffer.len(){buffer[i]=ch;}}}
 let default_ext=wide("json");
 let mut file=OPENFILENAMEW{
  lStructSize:std::mem::size_of::<OPENFILENAMEW>() as u32,
  hwndOwner:owner,
  lpstrFilter:PCWSTR(filter_w.as_ptr()),
  nFilterIndex:1,
  lpstrFile:PWSTR(buffer.as_mut_ptr()),
  nMaxFile:buffer.len() as u32,
  lpstrTitle:PCWSTR(title_w.as_ptr()),
  lpstrDefExt:PCWSTR(default_ext.as_ptr()),
  Flags:OFN_EXPLORER|OFN_NOCHANGEDIR|OFN_PATHMUSTEXIST|OFN_HIDEREADONLY|if save{OFN_OVERWRITEPROMPT}else{OFN_FILEMUSTEXIST},
  ..Default::default()
 };
 let ok=unsafe{if save{GetSaveFileNameW(&mut file)}else{GetOpenFileNameW(&mut file)}};
 if !ok.as_bool(){return Ok(None)}
 let len=buffer.iter().position(|&c|c==0).unwrap_or(buffer.len());
 let path=String::from_utf16_lossy(&buffer[..len]);
 if path.is_empty(){return Ok(None)}
 Ok(Some(PathBuf::from(path)))
}
#[tauri::command]
fn export_todo_file(app:tauri::AppHandle,data:String,filename:Option<String>)->R<Option<String>>{
 if data.len()>store::TODO_LIMIT*2{return Err("导出内容过大".into())}
 if serde_json::from_str::<Value>(&data).is_err(){return Err("导出内容格式无效".into())}
 let name=filename.as_deref().unwrap_or("xstar-todos.json");
 let name=std::path::Path::new(name).file_name().and_then(|v|v.to_str()).filter(|v|!v.is_empty()).unwrap_or("xstar-todos.json").to_string();
 #[cfg(windows)]
 {
  let Some(mut path)=pick_json_file(&app,true,&name,"导出待办数据")? else {return Ok(None)};
  if path.extension().and_then(|v|v.to_str()).is_none_or(|ext|!ext.eq_ignore_ascii_case("json")){path.set_extension("json");}
  std::fs::write(&path,data.as_bytes()).map_err(|e|format!("写入导出文件失败：{e}"))?;
  Ok(Some(path.display().to_string()))
 }
 #[cfg(not(windows))]
 {let _=(&app,name);Err("当前平台不支持文件对话框".into())}
}
#[tauri::command]
fn import_todo_file(app:tauri::AppHandle)->R<Option<String>>{
 #[cfg(windows)]
 {
  let Some(path)=pick_json_file(&app,false,"","导入待办数据")? else {return Ok(None)};
  let meta=std::fs::metadata(&path).map_err(|e|format!("读取导入文件失败：{e}"))?;
  if meta.len()>2*1024*1024{return Err("文件不能超过 2 MB".into())}
  std::fs::read_to_string(&path).map(Some).map_err(|e|format!("读取导入文件失败：{e}"))
 }
 #[cfg(not(windows))]
 {let _=app;Err("当前平台不支持文件对话框".into())}
}
#[tauri::command]
fn set_card_hidden(app:tauri::AppHandle,host:State<'_,Host>,id:String,hidden:bool)->R{
 if !matches!(id.as_str(),"monitor"|"ai"|"pomodoro"|"fnmusic"){return Err("未知桌面卡片".into())}
 let emitted;
 {
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
  let mut n=s.cfg.clone();
  n.hidden_cards.retain(|v|v!=&id);
  if hidden{n.hidden_cards.push(id.clone());n.card_monitors.remove(&id);}
  emitted=n.displays.clone();
  s.commit(n,None)?;
 }
 let _=app.emit("display-config",emitted);
 Ok(())
}
#[tauri::command]
fn set_hidden(app:tauri::AppHandle,host:State<'_,Host>,id:String,hidden:bool)->R{
 let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
 let mut n=s.cfg.clone();n.hidden.retain(|v|v!=&id);if hidden{n.hidden.push(id.clone())}
 s.commit(n,None)?;
 drop(s);
 if id=="dock"{
  crate::native_taskbar::apply(&app);
  crate::show_desktop::refresh(&app);
 }
 Ok(())
}
 #[tauri::command]
fn save_layout(app:tauri::AppHandle,host:State<'_,Host>,pins:Vec<String>,cards:Vec<store::AppCard>,previous:Vec<store::AppCard>,previous_pins:Vec<String>)->R{
 let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
  if s.safe{return Err("安全模式下无法编辑布局".into())}
  if s.cfg.cards.as_deref().unwrap_or_default()!=previous || s.cfg.pins!=previous_pins{return Err("布局刚刚发生变化，已刷新，请重试".into())}
 let mut n=s.cfg.clone();
 if n.active("dock"){n.pins=pins;n.validate_pins()?}
 if n.active("apps"){
  store::validate_cards(&cards)?;
  let ids:std::collections::HashSet<String>=cards.iter().map(|c|format!("group-{}",c.id)).collect();
  n.card_monitors.retain(|key,_|!key.starts_with("group-")||ids.contains(key));
  n.cards=Some(cards)
 }
 s.commit(n,None)?;
 let pins=s.cfg.pins.clone();drop(s);
 let _=app.emit("bar-pins",pins);
 Ok(())
}
fn valid_card_key(value:&str)->bool{
 !value.is_empty()&&value.len()<=128&&value.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'|b':'))
}
fn valid_frame_card(value:&str)->bool{
 !value.is_empty()&&value.len()<=60&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')
}
#[tauri::command]
fn set_card_monitor(app:tauri::AppHandle,host:State<'_,Host>,card_id:String,monitor:String)->R{
 if !valid_card_key(&card_id){return Err("卡片标识无效".into())}
 if displays::find(&app,&monitor).is_none(){return Err("目标显示器不存在".into())}
 let emitted;
 let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
 let mut n=s.cfg.clone();
 n.card_monitors.insert(card_id,monitor);
 emitted=n.displays.clone();
 s.commit(n,None)?;
 drop(s);
 let _=app.emit("display-config",emitted);
 Ok(())
}
#[derive(Serialize)]
struct MoveCardResult{moved:bool,target:Option<String>,x:Option<f64>,y:Option<f64>}
#[tauri::command]
fn move_card_to_monitor(app:tauri::AppHandle,window:tauri::WebviewWindow,host:State<'_,Host>,card_id:String,frame_card:Option<String>,grab_x:f64,grab_y:f64,width:f64,height:f64,slot_height:Option<f64>,target:Option<String>,layout:Option<u32>,source_scale:Option<f64>)->R<MoveCardResult>{
 if !valid_card_key(&card_id){return Err("卡片标识无效".into())}
 if !width.is_finite()||!height.is_finite()||width<40.0||height<40.0{return Err("卡片尺寸无效".into())}
 if !grab_x.is_finite()||!grab_y.is_finite(){return Err("卡片位置无效".into())}
 if let Some(card)=frame_card.as_deref(){if !valid_frame_card(card){return Err("卡片标识无效".into())}}
 if let Some(value)=layout{if value>4{return Err("布局无效".into())}}
 let source=displays::monitor_for_label(&app,window.label()).or_else(||displays::monitor_for_window(&window)).ok_or("未找到卡片所在显示器")?;
 let (target,explicit)=match target.as_deref().filter(|v|!v.is_empty()){
  Some(key)=>{
   let monitor=displays::find(&app,key).ok_or("目标显示器不存在")?;
   (monitor,true)
  }
  None=>{
   let Some(monitor)=displays::cursor_monitor(&app) else{return Ok(MoveCardResult{moved:false,target:None,x:None,y:None})};
   (monitor,false)
  }
 };
 if target.key==source.key{return Ok(MoveCardResult{moved:false,target:None,x:None,y:None})}
 if !displays::desktop_enabled(&app,&target){
  if explicit{return Err("目标桌面未启用".into())}
  return Ok(MoveCardResult{moved:false,target:None,x:None,y:None})
 }
 let target_scale=target.scale.max(0.5);
 let source_scale=source_scale.filter(|v|v.is_finite()&&(0.5..=4.0).contains(v)).unwrap_or_else(||source.scale.max(0.5));
 let tw=(target.work_w as f64/target_scale).max(1.0);
 let th=(target.work_h as f64/target_scale).max(1.0);
 let w=width.min(tw);
 let h=height.min(th);
 let (mut x,mut y)=if explicit{
  ((tw-w)/2.0,(th-h)/2.0)
 }else{
  let (cx,cy)=displays::cursor_position().ok_or("无法读取鼠标位置")?;
  let left=cx as f64-grab_x*source_scale;
  let top=cy as f64-grab_y*source_scale;
  ((left-target.work_x as f64)/target_scale,(top-target.work_y as f64)/target_scale)
 };
 x=x.clamp(0.0,(tw-w).max(0.0));
 y=y.clamp(0.0,(th-h).max(0.0));
 let mut todo_saved=false;
 let emitted;
 {
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
  if s.safe{return Err("安全模式下无法移动卡片".into())}
  let mut n=s.cfg.clone();
  n.card_monitors.insert(card_id.clone(),target.key.clone());
  if let Some(card)=frame_card.as_deref(){
   let layout=layout.unwrap_or_else(||n.theme.get("layout").and_then(Value::as_u64).unwrap_or(0).min(4) as u32);
   let theme=n.theme.as_object_mut().ok_or("主题配置无效")?;
   let frames=theme.entry("frames".to_string()).or_insert_with(||serde_json::json!({}));
   if !frames.is_object(){*frames=serde_json::json!({})}
   let source_scope=if source.primary{String::new()}else{format!("@{}",source.key)};
   let target_scope=if target.primary{String::new()}else{format!("@{}",target.key)};
   if let Some(map)=frames.as_object_mut(){
    map.remove(&format!("{layout}{source_scope}:{card}"));
    if source.primary{map.remove(&format!("{layout}:{card}"));}
    let left=if tw>w{(x*100.0/(tw-w)).clamp(0.0,100.0)}else{0.0};
    let top=if th>h{(y*100.0/(th-h)).clamp(0.0,100.0)}else{0.0};
    let slot=slot_height.filter(|v|v.is_finite()&&*v>0.0).unwrap_or(h).max(0.0);
    map.insert(format!("{layout}{target_scope}:{card}"),serde_json::json!([left,top,w,h,slot]));
   }
  }else if let Some(todo_id)=card_id.strip_prefix("todo:"){
   if let Ok(Some(mut value))=s.load_todo(){
    let mut changed=false;
    if let Some(widgets)=value.get_mut("widgets").and_then(Value::as_array_mut){
     for widget in widgets{
      if widget.get("id").and_then(Value::as_str)==Some(todo_id){
       if let Some(obj)=widget.as_object_mut(){
        obj.insert("x".into(),serde_json::json!(x.round() as i64));
        obj.insert("y".into(),serde_json::json!(y.round() as i64));
        changed=true;
       }
       break;
      }
     }
    }
    if changed{s.save_todo(&value)?;todo_saved=true}
   }
  }
  emitted=n.displays.clone();
  s.commit(n,None)?;
 }
 let _=todo_saved;
 let _=app.emit("display-config",emitted);
 Ok(MoveCardResult{moved:true,target:Some(target.key),x:Some(x),y:Some(y)})
}
 #[tauri::command]
fn add_project(host:State<'_,Host>,path:String)->R{
 let dir=std::path::Path::new(&path);
 if !dir.is_absolute() || !dir.is_dir(){return Err("请输入有效的项目绝对路径".into())}
 let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
 if !s.cfg.active("ai"){return Err("请先启用 AI 工作空间".into())}
 let mut n=s.cfg.clone();
 if !n.projects.contains(&path){n.projects.push(path)}
 s.commit(n,None)
}
#[cfg(windows)]
fn hidden_command(program:&str)->Command{
 use std::os::windows::process::CommandExt;
 let mut command=Command::new(program);
 // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS: background helpers must
 command.creation_flags(0x08000000|0x00004000);
 command
}
 #[tauri::command]
fn launch_app(path:String)->R{
 let (exe,relative)=match path.as_str(){
  "VS Code"=>("Code.exe",r"Programs\Microsoft VS Code\Code.exe"),
  "GitHub"=>("GitHubDesktop.exe",r"GitHubDesktop\GitHubDesktop.exe"),
  "Docker"=>("Docker Desktop.exe",r"Docker\Docker\Docker Desktop.exe"),
  "Postman"=>("Postman.exe",r"Postman\Postman.exe"),
  "Git"=>("git-bash.exe",r"Git\git-bash.exe"),
  "终端"=>("wt.exe",r"Microsoft\WindowsApps\wt.exe"),
  "Chrome"=>("chrome.exe",r"Google\Chrome\Application\chrome.exe"),
  "Figma"=>("Figma.exe",r"Figma\Figma.exe"),
  "Notion"=>("Notion.exe",r"Programs\Notion\Notion.exe"),
  "Slack"=>("slack.exe",r"slack\slack.exe"),
  "Firefox"=>("firefox.exe",r"Mozilla Firefox\firefox.exe"),
  "Blender"=>("blender.exe",r"Blender Foundation\Blender\blender.exe"),
  _=>return Err("未知应用".into())
 };
 let file=["LOCALAPPDATA","ProgramFiles","ProgramFiles(x86)"].into_iter()
  .filter_map(std::env::var_os).map(|base|PathBuf::from(base).join(relative))
  .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).filter(|p|p.is_absolute()).map(|dir|dir.join(exe)))
  .find(|file|file.is_file()).ok_or_else(||format!("未找到 {path}，请检查安装位置"))?;
 std::process::Command::new(&file).spawn().map(|_|()).map_err(|e|format!("应用启动失败：{e}"))
}
 #[tauri::command]
fn launch_ai(host:State<'_,Host>,request:Launch)->R{let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;if !s.cfg.active(&request.tool){return Err("适配器未启用".into())}let exe=s.cfg.tools.get(&request.tool).cloned().unwrap_or_else(||request.tool.clone()+".exe");let path=std::path::Path::new(&request.project);if !path.is_dir(){return Err("项目目录不存在".into())}let key=(request.project.clone(),request.tool.clone());if let Some((last,when))=&s.last{if *last==format!("{}:{}",key.0,key.1)&&when.elapsed()<Duration::from_millis(800){return Err("正在启动相同会话".into())}}std::process::Command::new(&exe).current_dir(path).spawn().map_err(|e|format!("工具启动失败：{e}"))?;s.last=Some((format!("{}:{}",key.0,key.1),std::time::Instant::now()));let mut n=s.cfg.clone();n.recent.retain(|v|v!=&key);n.recent.insert(0,key);n.recent.truncate(10);s.commit(n,None)}
 #[tauri::command]
fn apply_theme(host:State<'_,Host>,theme:Value)->R{let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;let mut n=s.cfg.clone();n.theme=theme;s.commit(n,None)}
 #[tauri::command]
fn exit_safe_mode(app:tauri::AppHandle,host:State<'_,Host>)->R{
 let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
 s.db.execute("UPDATE startup SET attempts=0",[]).map_err(|_|"无法清除安全模式启动记录")?;
 s.safe=false;
 let exe=std::env::current_exe().map_err(|_|"无法定位 XStar 程序")?;
 let args=std::env::args_os().skip(1).filter(|arg|arg!="--safe-mode").collect::<Vec<_>>();
 std::process::Command::new(exe).args(args).spawn().map_err(|_|"无法启动正常模式")?;
 drop(s);
 app.exit(0);
 Ok(())
}
 #[tauri::command]
fn set_dock_offset(host:State<'_,Host>,offset:f64)->R{
 let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
 if !offset.is_finite()||!(4.0..=96.0).contains(&offset){return Err("Dock 位置无效".into())}
 let mut n=s.cfg.clone();
 if let Some(theme)=n.theme.as_object_mut(){theme.insert("dockOffset".into(),serde_json::json!(offset));}
 s.commit(n,None)
}

#[tauri::command]
fn set_dock_always_on_top(app:tauri::AppHandle,host:State<'_,Host>,enabled:bool)->R{
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
  let mut n=s.cfg.clone();n.dock_always_on_top=enabled;s.commit(n,None)?;drop(s);
  for (_, window) in bar::bar_windows(&app) {
    if window.is_visible().unwrap_or(false) { bar::apply_topmost(&window, enabled)?; }
  }
  for (_, window) in bar::desktop_dock_windows(&app) {
    if window.is_visible().unwrap_or(false) { bar::apply_dock_topmost(&window, enabled)?; }
  }
  show_desktop::refresh(&app);
  Ok(())
}

#[tauri::command]
fn set_win_d_xstar_desktop(app:tauri::AppHandle,host:State<'_,Host>,enabled:bool)->R<bool>{
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
  let mut n=s.cfg.clone();n.win_d_xstar_desktop=enabled;s.commit(n,None)?;drop(s);
  show_desktop::refresh(&app);
  Ok(enabled)
}

#[tauri::command]
fn set_hide_native_taskbar(app:tauri::AppHandle,host:State<'_,Host>,enabled:bool)->R<bool>{
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
  let mut n=s.cfg.clone();n.hide_native_taskbar=enabled;s.commit(n,None)?;drop(s);
  native_taskbar::apply(&app);
  let _=app.emit("native-taskbar-setting",enabled);
  Ok(enabled)
}

fn unix_seconds()->u64{
  std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}
fn run_shutdown(args:&[&str])->R<()>{
  #[cfg(windows)] {
    let output=hidden_command("shutdown").args(args).output().map_err(|_|"无法执行系统电源操作".to_string())?;
    if output.status.success(){return Ok(())}
    return Err("无法执行系统电源操作，请确认系统支持该功能".into());
  }
  #[cfg(not(windows))] {let _=args;Err("当前平台不支持电源操作".into())}
}
fn clear_shutdown_record(host:&State<'_,Host>)->R<()>{
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
  if s.cfg.shutdown_at.is_none()&&s.cfg.shutdown_action.is_none(){return Ok(())}
  let mut n=s.cfg.clone();n.shutdown_at=None;n.shutdown_action=None;s.commit(n,None)
}
#[tauri::command]
fn power_action(host:State<'_,Host>,action:String)->R<()>{
  match action.as_str(){
    "shutdown"=>{
      let _=run_shutdown(&["/a"]);
      run_shutdown(&["/s","/t","0","/f"])?;
      clear_shutdown_record(&host)?;
    }
    "restart"=>{
      let _=run_shutdown(&["/a"]);
      run_shutdown(&["/r","/t","0","/f"])?;
      clear_shutdown_record(&host)?;
    }
    "hibernate"=>{run_shutdown(&["/h"])?;}
    _=>return Err("未知电源操作".into()),
  }
  Ok(())
}
fn schedule_power(host:&State<'_,Host>,seconds:u64,action:&str)->R<()>{
  let label=if action=="restart"{"定时重启"}else{"定时关机"};
  if !(60..=30*24*60*60).contains(&seconds){return Err(format!("{label}需在 1 分钟到 30 天之间"))}
  let timeout=seconds.to_string();
  let flag=if action=="restart"{"/r"}else{"/s"};
  let _=run_shutdown(&["/a"]);
  run_shutdown(&[flag,"/t",&timeout,"/f"])?;
  let deadline=unix_seconds().saturating_add(seconds);
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
  let mut n=s.cfg.clone();n.shutdown_at=Some(deadline);n.shutdown_action=Some(action.into());s.commit(n,None)
}
#[tauri::command]
fn schedule_shutdown(host:State<'_,Host>,seconds:u64)->R<()>{schedule_power(&host,seconds,"shutdown")}
#[tauri::command]
fn schedule_restart(host:State<'_,Host>,seconds:u64)->R<()>{schedule_power(&host,seconds,"restart")}
#[tauri::command]
fn cancel_shutdown(host:State<'_,Host>)->R<()>{
  let _=run_shutdown(&["/a"]);
  clear_shutdown_record(&host)
}
#[derive(Serialize)]
struct PowerStatus{remaining:u64,action:String}
#[tauri::command]
fn shutdown_status(host:State<'_,Host>)->R<Option<PowerStatus>>{
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
  let Some(deadline)=s.cfg.shutdown_at else{return Ok(None)};
  let now=unix_seconds();
  if deadline<=now{
    let mut n=s.cfg.clone();n.shutdown_at=None;n.shutdown_action=None;let _=s.commit(n,None);
    return Ok(None)
  }
  let action=s.cfg.shutdown_action.as_deref().filter(|v|*v=="restart").unwrap_or("shutdown").to_string();
  Ok(Some(PowerStatus{remaining:deadline-now,action}))
}

#[tauri::command]
fn set_dock_position(app:tauri::AppHandle,window:tauri::WebviewWindow,host:State<'_,Host>,edge:u8,offset:f64,x:Option<i32>,y:Option<i32>)->R{
  let anchor=store::DockAnchor{edge,offset};anchor.validate()?;
  let key=displays::monitor_key_for_label(&app,window.label()).ok_or("未找到 Dock 显示器")?;
  let primary=window.label()=="desktop-dock";
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;let mut n=s.cfg.clone();
  if primary {
    let theme=n.theme.as_object_mut().ok_or("主题配置无效")?;
    let direction=theme.get("dockDirection").and_then(Value::as_f64).unwrap_or(0.).round() as i64;
    let old_dock=theme.get("dock").and_then(Value::as_f64).unwrap_or(0.).round() as i64;
    let vertical=direction==2||(direction==0&&old_dock>=2);
    theme.insert("dock".into(),serde_json::json!(edge));theme.insert("dockOffset".into(),serde_json::json!(offset));
    if let (Some(x),Some(y))=(x,y){
      theme.insert("dockX".into(),serde_json::json!(x));theme.insert("dockY".into(),serde_json::json!(y));
      // Free-dragging the primary Dock must not rotate it: theme.dock is the
      // nearest edge (used for popup direction), while orientation otherwise
      // falls back to dock>=2 and flips after restart when dragged sideways.
      if direction==0{theme.insert("dockDirection".into(),serde_json::json!(if vertical{2}else{1}));}
    }
    else{theme.remove("dockX");theme.remove("dockY");}
  }
  n.dock_anchors.insert(key,anchor);
  s.commit(n,None)
}
#[derive(Serialize)]
struct DisplayPayload{monitors:Vec<displays::MonitorInfo>,config:store::DisplayConfig}
#[tauri::command]
fn display_list(app:tauri::AppHandle)->R<DisplayPayload>{
  Ok(DisplayPayload{monitors:displays::list(&app),config:displays::config(&app)})
}
#[tauri::command]
async fn set_display_config(app:tauri::AppHandle,host:State<'_,Host>,config:store::DisplayConfig)->R<store::DisplayConfig>{
  config.validate()?;
  {
    let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
    let mut n=s.cfg.clone();
    let was_source=n.displays.notifications==store::NotifyScope::Source;
    if config.notifications==store::NotifyScope::Source && !was_source {
      // Entering source-follow mode unpins and forgets manually dragged
      // positions, including legacy theme fields, so the Dock follows the
      // cursor again after switching primary-only -> follow source.
      n.notification_free_monitor=None;
      for anchor in n.notification_anchors.values_mut(){anchor.free=None;}
      if let Some(theme)=n.theme.as_object_mut(){theme.remove("trayDockX");theme.remove("trayDockY");}
    } else if config.notifications!=store::NotifyScope::Source && was_source {
      n.notification_free_monitor=None;
    }
    n.displays=config.clone();s.commit(n,None)?;
  }
  // Creating/destroying WebView windows must run off the UI event-loop thread;
  // doing that from a synchronous command deadlocks the IPC handler.
  tauri::async_runtime::spawn_blocking(move || -> R<store::DisplayConfig> {
    crate::notification_panel::hide(&app);
    crate::dock_popup::hide(&app);
    displays::reconcile(&app)?;
    show_desktop::refresh(&app);
    let _=app.emit("display-config",&config);
    Ok(config)
  }).await.map_err(|e|e.to_string())?
}

#[derive(Serialize)]
struct DesktopDockArea { x: i32, y: i32, width: i32, height: i32 }
#[tauri::command]
fn desktop_dock_area(app:tauri::AppHandle,window:tauri::WebviewWindow)->R<DesktopDockArea>{
  let monitor=displays::monitor_for_label(&app,window.label())
    .or_else(||displays::monitor_for_window(&window))
    .ok_or("no monitor")?;
  Ok(DesktopDockArea{x:monitor.work_x,y:monitor.work_y,width:monitor.work_w,height:monitor.work_h})
}
#[tauri::command]
fn desktop_dock_visible()->bool{bar::dock_visible()}
#[tauri::command]
async fn sync_desktop_dock(app:tauri::AppHandle)->R<bool>{
  tauri::async_runtime::spawn_blocking(move || bar::sync_desktop_dock(&app))
    .await.map_err(|e|e.to_string())?
}
#[tauri::command]
fn resize_desktop_dock(app:tauri::AppHandle,window:tauri::WebviewWindow,width:u32,height:u32,place:Option<bool>,scale:Option<f64>)->R<bool>{bar::resize_desktop_dock(&app,window,width,height,place.unwrap_or(false),scale)}
#[tauri::command]
fn move_desktop_dock(app:tauri::AppHandle,window:tauri::WebviewWindow,x:i32,y:i32)->R<bool>{bar::move_desktop_dock(&app,window,x,y)}
fn main(){
 #[cfg(windows)]
 if native_taskbar::run_guard(){return;}
 tauri::Builder::default().register_asynchronous_uri_scheme_protocol("wallpaper",wallpapers::protocol).register_asynchronous_uri_scheme_protocol("wallpaper-web",wallpapers::protocol).plugin(tauri_plugin_single_instance::init(|app,_,_|{let _=desktop::restore(app,false);})).plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent,None)).setup(|app|{
 let dir=home(app.handle())?;
 native_taskbar::recover(&dir);
 std::fs::create_dir_all(&dir).map_err(|_|"无法创建应用目录")?;let safe=std::env::args().any(|v|v=="--safe-mode");let mut st=Store::open(&dir.join("xstar.sqlite3"),safe)?;st.init_desktop()?;let is_safe=st.safe;
  let tray_enabled=!is_safe&&st.cfg.tray_dock_enabled;let dnd=st.cfg.notification_dnd;
  app.manage(Host(Mutex::new(st)));
  workshop::init(app.handle());
  let monitor_service=monitor::MonitorService::start(app.handle().clone());app.manage(monitor_service);
  notify::prepare(app.handle(),dnd);
  attention::start(app.handle().clone());
  let app_pomodoro=app.handle().clone();
  tauri::async_runtime::spawn(async move {
   loop {
    tokio::time::sleep(Duration::from_millis(500)).await;
    if EXITING.load(std::sync::atomic::Ordering::Relaxed){break;}
    pomodoro::tick(&app_pomodoro);
   }
  });
  if tray_enabled {
   tray::start(app.handle().clone());
   toast::prepare(app.handle());
   if let Err(e)=notification_dock::prepare(app.handle()){eprintln!("notification dock: {e}");}
  }
      desktop::setup(app.handle(),is_safe)?;bar::prepare_desktop_dock(app.handle())?;show_desktop::start(app.handle().clone());bar::start_dock_guard(app.handle().clone());displays::reconcile(app.handle())?;desktop::restore(app.handle(),false)?;
  #[cfg(debug_assertions)]
  if let Some(port)=std::env::var("XSTAR_TEST_PORT").ok().and_then(|value|value.parse::<u16>().ok()) {
   test_bridge::start(app.handle().clone(),port);
  }
  native_taskbar::start(app.handle().clone());
 power::disable_process_tree_power_throttling();
 std::thread::spawn(move || loop {
  std::thread::sleep(Duration::from_secs(2));
  if EXITING.load(std::sync::atomic::Ordering::Relaxed){break;}
  if fnmusic::music_is_playing(){power::disable_process_tree_power_throttling();}
 });
 // Keep Dock visibility maintenance independent from the slower hardware
 // sampling (PowerShell/WMI can block for seconds).
 let apph=app.handle().clone();
 // A dedicated OS thread keeps blocking window-manager calls off the shared
 // tokio workers used by IPC commands.
 std::thread::spawn(move || {
  loop {
   std::thread::sleep(Duration::from_secs(1));
    if EXITING.load(std::sync::atomic::Ordering::Relaxed){break;}
    let _=displays::reconcile_if_changed(&apph);
    bar::maintain(&apph);
    desktop::ensure_layer_order(&apph);
   }
  });
Ok(())})
    .invoke_handler(tauri::generate_handler![display_list,set_display_config,set_card_monitor,move_card_to_monitor,desktop_dock_area,desktop_dock_visible,get_plugins,get_config,set_plugin,set_card_hidden,set_hidden,save_layout,add_project,get_todo_state,save_todo_state,export_todo_file,import_todo_file,todo_sync::todo_sync_get_config,todo_sync::todo_sync_save_config,todo_sync::todo_sync_test_connection,todo_sync::todo_sync_run,todo_sync::todo_sync_upload,todo_sync::todo_sync_download,todo_sync::todo_sync_mark_synced,get_pomodoro_state,pomodoro_action,pomodoro_set_settings,monitor::monitor_subscribe,monitor::monitor_unsubscribe,monitor::monitor_sensor_status,monitor::install_temperature_sensor,monitor::set_monitor_interval,monitor::set_monitor_card_item,launch_app,launch_ai,apply_theme,exit_safe_mode,set_dock_offset,set_dock_position,set_dock_always_on_top,set_win_d_xstar_desktop,set_hide_native_taskbar,sync_desktop_dock,resize_desktop_dock,move_desktop_dock,bar::begin_desktop_dock_drag,bar::open_dock_tray,bar::hide_dock_tray,desktop::desktop_surface,desktop::hide_desktop,desktop::hide_surface,desktop::login_start,tasks::dock_windows,tasks::running_apps,tasks::dock_icon,tasks::activate_window,tasks::toggle_window,tasks::activate_running_app,
     dock::dock_menu,dock::dock_close,dock::open_task_manager,dock::dock_executable,dock::dock_portables,desktop::present_panel,desktop::dock_focus,desktop_files::desktop_entries,desktop_files::desktop_open,desktop_files::desktop_icons,
    file_actions::desktop_edit,launcher::programs,launcher::program_open,launcher::program_icons,
     power_action,schedule_shutdown,schedule_restart,cancel_shutdown,shutdown_status,bar::bar_mode,bar::bar_action,bar::thumbnail,bar::hotkeys,bar::show_group,bar::tray_items,bar::tray_activate,
  tray::tray_snapshot,tray::tray_click,tray::tray_set_pin,tray::tray_reorder_pinned,tray::tray_reorder,tray::tray_native_popup,
  notify::notification_snapshot,notify::notification_hide,notify::notification_click,notify::notification_dismiss,notify::notification_clear,notify::notification_set_dnd,notify::notification_set_toast,notify::toast_status,notify::toast_request_access,notify::notification_dock_state,
  notification_dock::notification_dock_resize,notification_dock::notification_dock_area,notification_dock::notification_dock_anchor_state,notification_dock::notification_dock_set_anchor,notification_dock::notification_dock_open,notification_dock::notification_dock_enabled,notification_dock::notification_dock_set_enabled,notification_dock::notification_dock_set_order,
  dock_popup::dock_popup_show,dock_popup::dock_popup_state,dock_popup::dock_popup_hide,dock_popup::dock_popup_hold,dock_popup::dock_popup_layout,
  notification_panel::notification_panel_show,notification_panel::notification_panel_anchor,notification_panel::notification_panel_hide,notification_panel::notification_panel_layout,
  fnmusic::fnmusic_get_config,fnmusic::fnmusic_library,fnmusic::fnmusic_save_config,fnmusic::fnmusic_test_connection,fnmusic::fnmusic_sync_library,fnmusic::fnmusic_lyrics,fnmusic::fnmusic_stream_url,
  wallpapers::wallpaper_library,wallpapers::wallpaper_add_files,wallpapers::wallpaper_add_folder,wallpapers::wallpaper_remove_single,wallpapers::wallpaper_remove_folder,wallpaper_engine::wallpaper_engine_scan,
  workshop::workshop_search,workshop::workshop_item,workshop::workshop_tool_status,workshop::workshop_tool_install,workshop::workshop_credentials_status,workshop::workshop_save_credentials,workshop::workshop_clear_credentials,workshop::workshop_login_qr_start,workshop::workshop_login_qr_status,workshop::workshop_login_qr_cancel,workshop::workshop_downloads,workshop::workshop_download,workshop::workshop_download_cancel,workshop::workshop_download_retry,workshop::workshop_download_guard,workshop::workshop_download_remove,workshop::workshop_downloads_clear
 ]).build(tauri::generate_context!()).expect("XStar 启动失败").run(|_,event|{if let tauri::RunEvent::Exit=event{EXITING.store(true,std::sync::atomic::Ordering::Relaxed);native_taskbar::shutdown();toast::shutdown();tray::stop();show_desktop::shutdown();attention::shutdown();bar::shutdown_hotkeys();}})}