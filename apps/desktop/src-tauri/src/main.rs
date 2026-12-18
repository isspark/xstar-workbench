state lock failed")#![cfg_attr(not(debug_assertions),windows_subsystem="windows")]
mod store;
use std::{path::PathBuf,sync::{Mutex,OnceLock},time::Duration};
use serde::{Deserialize,Serialize};
use serde_json::Value;
use sysinfo::{CpuRefreshKind,MemoryRefreshKind,RefreshKind,System};
use tauri::{Emitter,Manager,State,WebviewUrl,WebviewWindowBuilder};
use tauri::menu::{Menu,MenuItem,PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use store::{Config,Host,Store,R};

#[derive(Clone,Serialize)]struct Metrics{cpu:f32,memory_used:u64,memory_total:u64,stale:bool}
#[derive(Clone,Serialize)]struct PluginInfo{id:String,name:String,installed:bool,enabled:bool,blocked:bool,requires:Vec<String>,description:String}
#[derive(Clone,Serialize)]struct AppInfo{name:String,path:String}
#[derive(Clone,Deserialize)]struct Launch{path:String,tool:String,project:String}
fn home(app:&tauri::AppHandle)->R<PathBuf>{app.path().app_data_dir().map_err(|_|"无法定位应用数据目录".into())}
fn snapshot(s:&Store)->Config{s.cfg.clone()}
fn plugins(s:&Store)->Vec<PluginInfo>{store::CATALOG.iter().map(|(id,n,d)|PluginInfo{id:(*id).into(),name:(*n).into(),installed:s.cfg.enabled.contains_key(*id),enabled:s.cfg.active(id),blocked:s.cfg.blocked.iter().any(|x|x==id),requires:if store::TOOLS.contains(id){vec!["ai".into()]}else{vec![]},description:(*d).into()}).collect()}
fn commit(host:&Host,op:Option<(&str,&str)>,mut next:Config)->R{let mut s=host.0.lock().map_err(|_|"状态锁定失�?)?;s.commit(next,op)}

#[tauri::command]
fn get_plugins(host:State<'_,Host>)->R<Vec<PluginInfo>>{let s=host.0.lock().map_err(|_|"状态锁定失�?)?;Ok(plugins(&s))}
#[tauri::command]
fn get_config(host:State<'_,Host>)->R<Config>{let s=host.0.lock().map_err(|_|"状态锁定失�?)?;Ok(snapshot(&s))}
#[tauri::command]
fn set_plugin(host:State<'_,Host>,id:String,op:String)->R<Vec<PluginInfo>>{let mut s=host.0.lock().map_err(|_|"状态锁定失�?)?;let mut n=s.cfg.clone();n.plugin(&id,&op)?;s.commit(n,Some((&id,&op)))?;Ok(plugins(&s))}
#[tauri::command]
fn set_hidden(host:State<'_,Host>,id:String,hidden:bool)->R{let mut s=host.0.lock().map_err(|_|"状态锁定失�?)?;let mut n=s.cfg.clone();n.hidden.retain(|v|v!=&id);if hidden{n.hidden.push(id)}s.commit(n,None)}
#[tauri::command]
fn save_dock(host:State<'_,Host>,pins:Vec<String>)->R{let mut s=host.0.lock().map_err(|_|"状态锁定失�?)?;let mut n=s.cfg.clone();n.pins=pins;n.plugin("dock","install").ok();s.commit(n,None)}
#[tauri::command]
fn system_metrics(host:State<'_,Host>)->R<Metrics>{let _=host.0.lock().map_err(|_|"状态锁定失�?)?;static SYS:OnceLock<Mutex<System>>=OnceLock::new();let cell=SYS.get_or_init(||Mutex::new(System::new_with_specifics(RefreshKind::nothing().with_cpu(CpuRefreshKind::everything()).with_memory(MemoryRefreshKind::everything()))));let mut sys=cell.lock().map_err(|_|"采样器锁定失�?)?;sys.refresh_cpu_usage();sys.refresh_memory();let total=sys.total_memory();let used=total.saturating_sub(sys.available_memory());Ok(Metrics{cpu:sys.global_cpu_usage(),memory_used:used,memory_total:total,stale:false})}
#[tauri::command]
fn launch_app(path:String)->R{std::process::Command::new(&path).current_dir(std::path::Path::new(&path).parent().unwrap_or(std::path::Path::new("."))).spawn().map(|_|()).map_err(|e|format!("应用启动失败：{e}"))}
#[tauri::command]
fn launch_ai(host:State<'_,Host>,request:Launch)->R{let mut s=host.0.lock().map_err(|_|"状态锁定失�?)?;if !s.cfg.active(&request.tool){return Err("适配器未启用".into())}let exe=s.cfg.tools.get(&request.tool).cloned().unwrap_or_else(||request.tool.clone()+".exe");let path=std::path::Path::new(&request.project);if !path.is_dir(){return Err("项目目录不存�?.into())}let key=(request.project.clone(),request.tool.clone());if let Some((last,when))=&s.last{if *last==format!("{}:{}",key.0,key.1)&&when.elapsed()<Duration::from_millis(800){return Err("正在启动相同会话".into())}}std::process::Command::new(&exe).current_dir(path).spawn().map_err(|e|format!("工具启动失败：{e}"))?;s.last=Some((format!("{}:{}",key.0,key.1),std::time::Instant::now()));let mut n=s.cfg.clone();n.recent.retain(|v|v!=&key);n.recent.insert(0,key);n.recent.truncate(10);s.commit(n,None)}
#[tauri::command]
fn read_theme(host:State<'_,Host>)->R<Value>{Ok(host.0.lock().map_err(|_|"状态锁定失�?)?.cfg.theme.clone())}
#[tauri::command]
fn apply_theme(host:State<'_,Host>,theme:Value)->R{let mut s=host.0.lock().map_err(|_|"状态锁定失�?)?;let mut n=s.cfg.clone();n.theme=theme;s.commit(n,None)}
#[tauri::command]
fn open_editor(app:tauri::AppHandle)->R{if let Some(w)=app.get_webview_window("editor"){w.show().map_err(|_|"无法显示编辑�?)?;w.set_focus().map_err(|_|"无法聚焦编辑�?)?;return Ok(())}WebviewWindowBuilder::new(&app,"editor",WebviewUrl::App("editor.html".into())).title("XStar · 主题工坊").inner_size(1280.,800.).decorations(false).transparent(false).build().map(|_|()).map_err(|e|e.to_string())}
#[tauri::command]
fn dismiss_editor(app:tauri::AppHandle)->R{if let Some(w)=app.get_webview_window("editor"){w.close().map_err(|_|"无法关闭编辑�?.into())}else{Ok(())}}

fn main(){tauri::Builder::default().plugin(tauri_plugin_single_instance::init(|app,_,_|{if let Some(w)=app.get_webview_window("main"){let _=w.show();let _=w.set_focus();}})).plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent,None)).setup(|app|{
 let dir=home(app.handle())?;std::fs::create_dir_all(&dir).map_err(|_|"无法创建应用目录")?;let safe=std::env::args().any(|v|v=="--safe-mode");let st=Store::open(&dir.join("xstar.sqlite3"),safe)?;let is_safe=st.safe;app.manage(Host(Mutex::new(st)));
 let quit=MenuItem::with_id(app,"quit","退�?XStar",true,None::<&str>)?;let open=MenuItem::with_id(app,"open","打开控制中心",true,None::<&str>)?;let safe_i=MenuItem::with_id(app,"safe","安全启动",true,None::<&str>)?;let menu=Menu::with_items(app,&[&open,&safe_i,&PredefinedMenuItem::separator(app)?,&quit])?;
  TrayIconBuilder::new().menu(&menu).tooltip(if is_safe{"XStar（安全模式）"}else{"XStar Desktop"}).on_menu_event(|app,e|match e.id().as_ref(){"quit"=>app.exit(0),"open"=>{if let Some(w)=app.get_webview_window("main"){let _=w.show();let _=w.set_focus();}},"safe"=>{let _=std::process::Command::new(std::env::current_exe().unwrap_or_default()).arg("--safe-mode").spawn();},_=>{}}).build(app)?;
  if is_safe{if let Some(w)=app.get_webview_window("main"){let _=w.emit("safe-mode",true);}}
 let apph=app.handle().clone();tauri::async_runtime::spawn(async move{let mut sys=System::new();loop{sys.refresh_cpu_usage();sys.refresh_memory();let _=apph.emit("metrics",Metrics{cpu:sys.global_cpu_usage(),memory_used:sys.used_memory(),memory_total:sys.total_memory(),stale:false});tokio::time::sleep(Duration::from_secs(2)).await;}});Ok(())})
 .invoke_handler(tauri::generate_handler![get_plugins,get_config,set_plugin,set_hidden,save_dock,system_metrics,launch_app,launch_ai,read_theme,apply_theme,open_editor,dismiss_editor]).run(tauri::generate_context!()).expect("XStar 启动失败")}
