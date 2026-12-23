#![cfg_attr(not(debug_assertions),windows_subsystem="windows")]
 mod store;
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
mod fnmusic;
mod power;
mod wallpapers;
// Keep WebView2 renderers/audio alive while hidden, occluded or unfocused.
// Wry replaces its defaults when custom arguments are supplied, so the default
// disabled features are kept alongside the occlusion/backgrounding switches.
pub const BROWSER_ARGS: &str = "--disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion,IntensiveWakeUpThrottling";
use std::{fs,path::PathBuf,process::Command,sync::{Mutex,OnceLock},time::{Duration,Instant}};
 use serde::{Deserialize,Serialize};
 use serde_json::Value;
 use sysinfo::{CpuRefreshKind,MemoryRefreshKind,RefreshKind,System};
use tauri::{Emitter,Manager,State};
use tauri::path::BaseDirectory;
use store::{Config,Host,Store,R,SAFE_HIDDEN};
static EXITING:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);

 #[derive(Clone,Serialize,Default)]struct GpuMetrics{name:String,usage:Option<f32>,temperature:Option<f32>,memory_used:u64,memory_total:u64}
 #[derive(Clone,Serialize,Default)]struct TemperatureReading{name:String,kind:String,temperature:f32}
 #[derive(Clone,Serialize)]struct Metrics{cpu:f32,memory_used:u64,memory_total:u64,gpus:Vec<GpuMetrics>,temperatures:Vec<TemperatureReading>,stale:bool}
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
 if n.active("apps"){store::validate_cards(&cards)?;n.cards=Some(cards)}
 s.commit(n,None)?;
 let pins=s.cfg.pins.clone();drop(s);
 let _=app.emit("bar-pins",pins);
 Ok(())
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
#[cfg(windows)]
fn command_output_timeout(mut command:Command,timeout:Duration)->Option<std::process::Output>{
 use std::process::Stdio;
 let mut child=command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
 let deadline=Instant::now()+timeout;
 loop {
  match child.try_wait() {
   Ok(Some(_))=>return child.wait_with_output().ok(),
   Ok(None) if Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(25)),
   _=>{let _=child.kill();return child.wait_with_output().ok();}
  }
 }
}
 static NVIDIA_CACHE:OnceLock<Mutex<Option<(Instant,Vec<GpuMetrics>)>>>=OnceLock::new();

 // Native GPU usage via PDH; no subprocess and no PowerShell.
 #[cfg(windows)]
 mod gpu_counters {
  use super::GpuMetrics;
  use std::ffi::OsStr;
  use std::os::windows::ffi::OsStrExt;
  use std::sync::{Mutex,OnceLock};
  use windows::core::PCWSTR;
  use windows::Win32::System::Performance::{PdhAddEnglishCounterW,PdhCloseQuery,PdhCollectQueryData,PdhGetFormattedCounterArrayW,PdhOpenQueryW,PDH_CSTATUS_NEW_DATA,PDH_CSTATUS_VALID_DATA,PDH_FMT_COUNTERVALUE_ITEM_W,PDH_FMT_DOUBLE,PDH_HCOUNTER,PDH_HQUERY,PDH_MORE_DATA};
  struct Query{handle:PDH_HQUERY,counter:PDH_HCOUNTER}
  unsafe impl Send for Query{}
  impl Drop for Query{fn drop(&mut self){unsafe{let _=PdhCloseQuery(self.handle);}}}
  fn init()->Option<Query>{
   let path:Vec<u16>=OsStr::new(r"\GPU Engine(*)\Utilization Percentage").encode_wide().chain(std::iter::once(0)).collect();
   unsafe{
    let mut handle=PDH_HQUERY::default();
    if PdhOpenQueryW(PCWSTR::null(),0,&mut handle)!=0{return None}
    let mut counter=PDH_HCOUNTER::default();
    if PdhAddEnglishCounterW(handle,PCWSTR(path.as_ptr()),0,&mut counter)!=0{let _=PdhCloseQuery(handle);return None}
    let _=PdhCollectQueryData(handle);
    Some(Query{handle,counter})
   }
  }
  pub fn read()->Vec<GpuMetrics>{
   static QUERY:OnceLock<Mutex<Option<Query>>>=OnceLock::new();
   let cell=QUERY.get_or_init(||Mutex::new(init()));
   let Ok(mut guard)=cell.lock() else{return Vec::new()};
   let Some(state)=guard.as_mut() else{return Vec::new()};
   unsafe{
    if PdhCollectQueryData(state.handle)!=0{return Vec::new()}
    let mut size=0u32; let mut count=0u32;
    let status=PdhGetFormattedCounterArrayW(state.counter,PDH_FMT_DOUBLE,&mut size,&mut count,None);
    if status!=PDH_MORE_DATA||size==0||count==0{return Vec::new()}
    // PDH_FMT_COUNTERVALUE_ITEM_W requires pointer alignment.
    let mut buffer=vec![0u64;(size as usize+7)/8];
    let status=PdhGetFormattedCounterArrayW(state.counter,PDH_FMT_DOUBLE,&mut size,&mut count,Some(buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W));
    if status!=0{return Vec::new()}
    let items=std::slice::from_raw_parts(buffer.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W,count as usize);
    let mut peak=0.0f32;
    for item in items{
     let value=item.FmtValue;
     if value.CStatus!=PDH_CSTATUS_VALID_DATA&&value.CStatus!=PDH_CSTATUS_NEW_DATA{continue}
     let usage=value.Anonymous.doubleValue;
     if usage.is_finite()&&usage as f32>peak{peak=usage as f32}
    }
    vec![GpuMetrics{name:"GPU".into(),usage:Some(peak.clamp(0.0,100.0)),temperature:None,memory_used:0,memory_total:0}]
   }
  }
 }

 fn collect_nvidia_metrics()->Vec<GpuMetrics>{
  #[cfg(windows)] {
   let cache=NVIDIA_CACHE.get_or_init(||Mutex::new(None));
   if let Ok(guard)=cache.lock(){
    if let Some((when,gpus))=guard.as_ref(){
     // Don't probe a missing nvidia-smi every few seconds; retry once a minute.
     let ttl=if gpus.is_empty(){Duration::from_secs(60)}else{Duration::from_secs(15)};
     if when.elapsed()<ttl{return gpus.clone()}
    }
   }
   let mut nvidia=hidden_command("nvidia-smi");nvidia.args(["--query-gpu=name,utilization.gpu,temperature.gpu,memory.used,memory.total","--format=csv,noheader,nounits"]);
   let next=if let Some(output)=command_output_timeout(nvidia,Duration::from_secs(4)){
    if output.status.success(){
     String::from_utf8_lossy(&output.stdout).lines().filter_map(|line|{let parts:Vec<_>=line.split(',').map(str::trim).collect();(parts.len()>=5).then(||GpuMetrics{name:parts[0].into(),usage:parts[1].parse().ok(),temperature:parts[2].parse().ok(),memory_used:parts[3].parse::<u64>().unwrap_or(0)*1024*1024,memory_total:parts[4].parse::<u64>().unwrap_or(0)*1024*1024})}).collect::<Vec<_>>()
    }else{Vec::new()}
   }else{Vec::new()};
   if let Ok(mut guard)=cache.lock(){*guard=Some((Instant::now(),next.clone()));}
   return next;
  }
  #[cfg(not(windows))]{Vec::new()}
 }
 fn collect_gpu_metrics()->Vec<GpuMetrics>{
  let nvidia=collect_nvidia_metrics();
  if !nvidia.is_empty(){return nvidia}
  #[cfg(windows)]{return gpu_counters::read()}
  #[cfg(not(windows))]{Vec::new()}
 }
 fn temperature_kind(name:&str)->&'static str{
  let name=name.to_ascii_lowercase();
  if name.contains("gpu")||name.contains("nvidia")||name.contains("radeon")||name.contains("graphics"){"gpu"}
  else if name.contains("memory")||name.contains("dimm")||name.contains("ram"){"memory"}
  else if name.contains("motherboard")||name.contains("mainboard")||name.contains("chipset")||name.contains("system")||name.contains("vrm"){"motherboard"}
  else if name.contains("cpu")||name.contains("package")||name.contains("core"){"cpu"}
  else{"other"}
 }
 fn collect_component_temperatures()->Vec<TemperatureReading>{
  let mut readings=Vec::new();
  #[cfg(windows)] {
   // LibreHardwareMonitor/OpenHardwareMonitor expose named CPU, memory and
   // motherboard sensors. Without them, fall back to ACPI thermal zones,
   // including the unprivileged "Thermal Zone Information" performance class.
   let script=r#"$rows=@(); foreach($ns in @('root/LibreHardwareMonitor','root/OpenHardwareMonitor')) {$rows += Get-CimInstance -Namespace $ns -ClassName Sensor -ErrorAction SilentlyContinue | Where-Object {$_.SensorType -eq 'Temperature' -and $null -ne $_.Value} | ForEach-Object {"S|$($_.Name)|$([math]::Round($_.Value,1))"}}; $rows += Get-CimInstance -Namespace root/wmi -ClassName MSAcpi_ThermalZoneTemperature -ErrorAction SilentlyContinue | ForEach-Object {"A|$($_.InstanceName)|$([math]::Round($_.CurrentTemperature / 10 - 273.15,1))"}; $rows += Get-CimInstance -ClassName Win32_PerfFormattedData_Counters_ThermalZoneInformation -ErrorAction SilentlyContinue | Where-Object {$_.HighPrecisionTemperature -gt 0} | ForEach-Object {"A|$($_.Name)|$([math]::Round($_.HighPrecisionTemperature / 10 - 273.15,1))"}; $rows"#;
   let mut powershell=hidden_command("powershell");powershell.args(["-NoLogo","-NoProfile","-NonInteractive","-Command",script]);
   if let Some(output)=command_output_timeout(powershell,Duration::from_secs(15)){
    if output.status.success(){
     for line in String::from_utf8_lossy(&output.stdout).lines(){
      let mut parts=line.split('|');
      let (Some(tag),Some(name),Some(value))=(parts.next(),parts.next(),parts.next()) else {continue};
      let Ok(temperature)=value.trim().parse::<f32>() else {continue};
      if !temperature.is_finite()||!(0.0..150.0).contains(&temperature){continue}
      let acpi=tag.trim()=="A";
      readings.push(TemperatureReading{name:if acpi{"ACPI 热区".into()}else{name.trim().into()},kind:if acpi{"motherboard".into()}else{temperature_kind(name).into()},temperature});
     }
    }
   }
  }
  readings
 }
 static COMPONENT_TEMPERATURES:OnceLock<Mutex<Option<(Instant,Vec<TemperatureReading>)>>>=OnceLock::new();
 static TEMPERATURE_REFRESHING:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
 fn refresh_component_temperatures(refresh:bool){
  if !refresh||crate::fnmusic::music_is_playing(){return}
  let cache=COMPONENT_TEMPERATURES.get_or_init(||Mutex::new(None));
  let stale=cache.lock().map(|guard|guard.as_ref().is_none_or(|(when,_)|when.elapsed()>=Duration::from_secs(300))).unwrap_or(false);
  if !stale{return}
  if TEMPERATURE_REFRESHING.compare_exchange(false,true,std::sync::atomic::Ordering::AcqRel,std::sync::atomic::Ordering::Acquire).is_err(){return}
  let next=collect_component_temperatures();
  if let Ok(mut guard)=cache.lock(){*guard=Some((Instant::now(),next));}
  TEMPERATURE_REFRESHING.store(false,std::sync::atomic::Ordering::Release);
 }
 fn collect_temperatures(gpus:&[GpuMetrics],refresh:bool)->Vec<TemperatureReading>{
  refresh_component_temperatures(refresh);
  let mut readings=gpus.iter().enumerate().filter_map(|(i,gpu)|gpu.temperature.filter(|v|v.is_finite()&&*v>0.0&&*v<150.0).map(|temperature|TemperatureReading{name:if gpus.len()>1{format!("GPU {}",i+1)}else{"GPU".into()},kind:"gpu".into(),temperature})).collect::<Vec<_>>();
  // The background sampler only reuses the cached sensor snapshot; the
  // PowerShell/WMI lookup runs on explicit metrics requests and at most every
  // five minutes, never while music is streaming or on the two-second path.
  let extra=COMPONENT_TEMPERATURES.get_or_init(||Mutex::new(None)).lock().ok().and_then(|guard|guard.as_ref().map(|(_,readings)|readings.clone()));
  if let Some(extra)=extra {
   for reading in extra {
    if reading.kind=="gpu"&&readings.iter().any(|r|r.kind=="gpu"){continue}
    if reading.name=="ACPI 热区"&&readings.iter().any(|r|r.kind=="motherboard"&&r.name!="ACPI 热区"){continue}
    match readings.iter_mut().find(|r|r.kind==reading.kind){
     Some(existing)=>if reading.temperature>existing.temperature{*existing=reading},
     None=>readings.push(reading),
    }
   }
  }
  readings.sort_by_key(|r|match r.kind.as_str(){"cpu"=>0,"memory"=>1,"gpu"=>2,"motherboard"=>3,_=>4});
  readings
 }
 const SENSOR_TASK:&str="XStarTemperatureSensor";
 #[derive(Clone,Serialize)]struct SensorStatus{installed:bool,running:bool,path:String}
 fn sensor_exe(app:&tauri::AppHandle)->R<PathBuf>{Ok(home(app)?.join("temperature").join("OpenHardwareMonitor_x64.exe"))}
 fn bundled_sensor(app:&tauri::AppHandle)->R<PathBuf>{
  if let Ok(path)=app.path().resolve("resources/OpenHardwareMonitor_x64.exe",BaseDirectory::Resource){if path.is_file(){return Ok(path)}}
  let dev=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join("OpenHardwareMonitor_x64.exe");
  if dev.is_file(){return Ok(dev)}
  Err("安装包缺少温度组件".into())
 }
 fn sensor_running()->bool{
  hidden_command("tasklist").args(["/FI","IMAGENAME eq OpenHardwareMonitor_x64.exe","/NH"]).output().is_ok_and(|o|String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("openhardwaremonitor"))
 }
 #[cfg(windows)]
 fn run_elevated(program:&str,parameters:&str)->R{
  use windows::core::PCWSTR;
  use windows::Win32::Foundation::CloseHandle;
  use windows::Win32::System::Threading::{GetExitCodeProcess,WaitForSingleObject,INFINITE};
  use windows::Win32::UI::Shell::{ShellExecuteExW,SHELLEXECUTEINFOW,SEE_MASK_NOCLOSEPROCESS,SEE_MASK_NOASYNC};
  let wide=|value:&str|value.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
  let verb=wide("runas");let file=wide(program);let params=wide(parameters);
  let mut info=SHELLEXECUTEINFOW{cbSize:std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,fMask:SEE_MASK_NOCLOSEPROCESS|SEE_MASK_NOASYNC,lpVerb:PCWSTR::from_raw(verb.as_ptr()),lpFile:PCWSTR::from_raw(file.as_ptr()),lpParameters:PCWSTR::from_raw(params.as_ptr()),nShow:0,..Default::default()};
  unsafe{ShellExecuteExW(&mut info).map_err(|e|if e.code().0 as u32==0x800704C7{"已取消管理员授权".to_string()}else{format!("无法请求管理员权限：{e}")})?;
   WaitForSingleObject(info.hProcess,INFINITE);
   let mut code=1u32;
   let _=GetExitCodeProcess(info.hProcess,&mut code);
   let _=CloseHandle(info.hProcess);
   if code!=0{return Err("温度组件安装失败".into())}}
  Ok(())
 }
 fn install_temperature_sensor_blocking(app:tauri::AppHandle)->R<SensorStatus>{
  let exe=sensor_exe(&app)?;
  if !exe.is_file(){
   let source=bundled_sensor(&app)?;
   if let Some(dir)=exe.parent(){fs::create_dir_all(dir).map_err(|_|"无法创建温度组件目录")?}
   fs::copy(source,&exe).map_err(|e|format!("无法安装温度组件：{e}"))?;
  }
  let created=Command::new("schtasks").args(["/Query","/TN",SENSOR_TASK]).output().is_ok_and(|o|o.status.success());
  if !created{
   #[cfg(windows)]run_elevated("schtasks.exe",&format!("/Create /TN \"{SENSOR_TASK}\" /TR \"{}\" /SC ONLOGON /RL HIGHEST /F",exe.display()))?;
  }
  let started=Command::new("schtasks").args(["/Run","/TN",SENSOR_TASK]).output().is_ok_and(|o|o.status.success());
  if !started{return Err("温度组件已安装，但无法启动，请重新登录后重试".into())}
  Ok(SensorStatus{installed:true,running:sensor_running(),path:exe.display().to_string()})
 }
 #[tauri::command]
 async fn install_temperature_sensor(app:tauri::AppHandle)->R<SensorStatus>{
  tauri::async_runtime::spawn_blocking(move||install_temperature_sensor_blocking(app)).await.map_err(|_|"温度组件安装任务失败".to_string())?
 }
 fn metrics_system()->&'static Mutex<System>{
  static SYS:OnceLock<Mutex<System>>=OnceLock::new();
  SYS.get_or_init(||Mutex::new(System::new_with_specifics(RefreshKind::nothing().with_cpu(CpuRefreshKind::everything()).with_memory(MemoryRefreshKind::everything()))))
 }
 fn read_metrics(refresh_temperatures:bool)->R<Metrics>{
  let (cpu,memory_used,memory_total)={
   let mut sys=metrics_system().lock().map_err(|_|"采样器锁定失败")?;
   sys.refresh_cpu_usage();sys.refresh_memory();
   let total=sys.total_memory();let used=total.saturating_sub(sys.available_memory());
   (sys.global_cpu_usage(),used,total)
  };
  // Hardware queries run without holding the sysinfo lock or any cache lock.
  let gpus=collect_gpu_metrics();
  let temperatures=collect_temperatures(&gpus,refresh_temperatures);
  Ok(Metrics{cpu,memory_used,memory_total,gpus,temperatures,stale:false})
 }
#[tauri::command]
async fn system_metrics(host:State<'_,Host>,refresh:bool)->R<Metrics>{
 drop(host.0.lock().map_err(|_|"状态锁定失败")?);
 tauri::async_runtime::spawn_blocking(move||read_metrics(refresh)).await.map_err(|_|"系统信息采样失败".to_string())?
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
  if let Some(window)=app.get_webview_window("dock"){
    // Only update the taskbar that is actually on screen; changing the
    // setting must never resurrect a closed XStar taskbar window.
    if window.is_visible().unwrap_or(false){bar::apply_topmost(&window,enabled)?;}
  }
  if let Some(window)=app.get_webview_window("desktop-dock"){
    if window.is_visible().unwrap_or(false){bar::apply_dock_topmost(&window,enabled)?;}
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
fn set_dock_position(host:State<'_,Host>,edge:u8,offset:f64,x:Option<i32>,y:Option<i32>)->R{
  if edge>3||!offset.is_finite()||!(4.0..=96.0).contains(&offset){return Err("Dock 位置无效".into())}
  let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;let mut n=s.cfg.clone();
  let theme=n.theme.as_object_mut().ok_or("主题配置无效")?;theme.insert("dock".into(),serde_json::json!(edge));theme.insert("dockOffset".into(),serde_json::json!(offset));
  if let (Some(x),Some(y))=(x,y){theme.insert("dockX".into(),serde_json::json!(x));theme.insert("dockY".into(),serde_json::json!(y));}
  s.commit(n,None)
}
#[tauri::command]
fn sync_desktop_dock(app:tauri::AppHandle)->R<bool>{bar::sync_desktop_dock(&app)}
#[tauri::command]
fn resize_desktop_dock(app:tauri::AppHandle,width:u32,height:u32,place:Option<bool>,scale:Option<f64>)->R<bool>{bar::resize_desktop_dock(&app,width,height,place.unwrap_or(false),scale)}
#[tauri::command]
fn move_desktop_dock(app:tauri::AppHandle,x:i32,y:i32)->R<bool>{bar::move_desktop_dock(&app,x,y)}
fn main(){
 #[cfg(windows)]
 if native_taskbar::run_guard(){return;}
 tauri::Builder::default().register_asynchronous_uri_scheme_protocol("wallpaper",wallpapers::protocol).plugin(tauri_plugin_single_instance::init(|app,_,_|{let _=desktop::restore(app,false);})).plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent,None)).setup(|app|{
 let dir=home(app.handle())?;
 native_taskbar::recover(&dir);
 std::fs::create_dir_all(&dir).map_err(|_|"无法创建应用目录")?;let safe=std::env::args().any(|v|v=="--safe-mode");let mut st=Store::open(&dir.join("xstar.sqlite3"),safe)?;st.init_desktop()?;let is_safe=st.safe;
  let tray_enabled=!is_safe&&st.cfg.tray_dock_enabled;let dnd=st.cfg.notification_dnd;
  app.manage(Host(Mutex::new(st)));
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
      desktop::setup(app.handle(),is_safe)?;bar::prepare_desktop_dock(app.handle())?;show_desktop::start(app.handle().clone());bar::start_dock_guard(app.handle().clone());desktop::restore(app.handle(),false)?;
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
    let Some(w)=apph.get_webview_window("main") else {break};
    bar::maintain(&apph);
   if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(true) {continue}
   let _=desktop::fit(&w);
  }
 });
 let appm=app.handle().clone();
 std::thread::spawn(move || {
  loop {
   std::thread::sleep(Duration::from_secs(2));
    if EXITING.load(std::sync::atomic::Ordering::Relaxed){break;}
    let Some(w)=appm.get_webview_window("main") else {break};
   if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(true) {continue}
   let enabled=appm.state::<Host>().0.lock().is_ok_and(|s|!s.safe && s.cfg.active("monitor") && !s.cfg.hidden.iter().any(|id|id=="monitor"));
   if !enabled {continue}
   if let Ok(metrics)=read_metrics(false){let _=appm.emit("metrics",metrics);}
  }
 });Ok(())})
    .invoke_handler(tauri::generate_handler![get_plugins,get_config,set_plugin,set_hidden,save_layout,add_project,get_todo_state,save_todo_state,export_todo_file,import_todo_file,get_pomodoro_state,pomodoro_action,pomodoro_set_settings,system_metrics,install_temperature_sensor,launch_app,launch_ai,apply_theme,exit_safe_mode,set_dock_offset,set_dock_position,set_dock_always_on_top,set_win_d_xstar_desktop,set_hide_native_taskbar,sync_desktop_dock,resize_desktop_dock,move_desktop_dock,bar::begin_desktop_dock_drag,bar::open_dock_tray,bar::hide_dock_tray,desktop::desktop_surface,desktop::hide_desktop,desktop::hide_surface,desktop::login_start,tasks::dock_windows,tasks::running_apps,tasks::dock_icon,tasks::activate_window,tasks::toggle_window,tasks::activate_running_app,
     dock::dock_menu,dock::dock_close,dock::open_task_manager,dock::dock_executable,dock::dock_portables,desktop::present_panel,desktop::dock_focus,desktop_files::desktop_entries,desktop_files::desktop_open,desktop_files::desktop_icons,
    file_actions::desktop_edit,launcher::programs,launcher::program_open,launcher::program_icons,
     power_action,schedule_shutdown,schedule_restart,cancel_shutdown,shutdown_status,bar::bar_mode,bar::bar_action,bar::thumbnail,bar::hotkeys,bar::show_group,bar::tray_items,bar::tray_activate,
  tray::tray_snapshot,tray::tray_click,tray::tray_set_pin,tray::tray_reorder_pinned,
  notify::notification_snapshot,notify::notification_hide,notify::notification_click,notify::notification_dismiss,notify::notification_clear,notify::notification_set_dnd,notify::notification_set_toast,notify::toast_status,notify::toast_request_access,notify::notification_dock_state,
  notification_dock::notification_dock_resize,notification_dock::notification_dock_area,notification_dock::notification_dock_set_anchor,notification_dock::notification_dock_open,notification_dock::notification_dock_enabled,notification_dock::notification_dock_set_enabled,
  dock_popup::dock_popup_show,dock_popup::dock_popup_state,dock_popup::dock_popup_hide,dock_popup::dock_popup_hold,dock_popup::dock_popup_layout,
  notification_panel::notification_panel_show,notification_panel::notification_panel_anchor,notification_panel::notification_panel_hide,notification_panel::notification_panel_layout,
  fnmusic::fnmusic_get_config,fnmusic::fnmusic_library,fnmusic::fnmusic_save_config,fnmusic::fnmusic_test_connection,fnmusic::fnmusic_sync_library,fnmusic::fnmusic_lyrics,fnmusic::fnmusic_stream_url,
  wallpapers::wallpaper_library,wallpapers::wallpaper_add_files,wallpapers::wallpaper_add_folder,wallpapers::wallpaper_remove_single,wallpapers::wallpaper_remove_folder
 ]).build(tauri::generate_context!()).expect("XStar 启动失败").run(|_,event|{if let tauri::RunEvent::Exit=event{EXITING.store(true,std::sync::atomic::Ordering::Relaxed);native_taskbar::shutdown();toast::shutdown();tray::stop();show_desktop::shutdown();attention::shutdown();bar::shutdown_hotkeys();}})}