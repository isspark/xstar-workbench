#![cfg_attr(not(debug_assertions),windows_subsystem="windows")]
 mod store;
mod desktop;
mod desktop_files;
mod tasks;
mod file_actions;
mod launcher;
mod bar;
mod dock;
use std::{fs,path::PathBuf,process::Command,sync::{Mutex,OnceLock},time::{Duration,Instant}};
 use serde::{Deserialize,Serialize};
 use serde_json::Value;
 use sysinfo::{CpuRefreshKind,MemoryRefreshKind,RefreshKind,System};
use tauri::{Emitter,Manager,State};
use tauri::path::BaseDirectory;
use store::{Config,Host,Store,R,WIDGETS};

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
 if s.safe {cfg.hidden=WIDGETS.map(String::from).to_vec()}
 Ok(cfg)
}
 #[tauri::command]
fn set_plugin(host:State<'_,Host>,id:String,op:String)->R<Vec<PluginInfo>>{let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;let mut n=s.cfg.clone();n.plugin(&id,&op)?;s.commit(n,Some((&id,&op)))?;Ok(plugins(&s))}
 #[tauri::command]
fn set_hidden(host:State<'_,Host>,id:String,hidden:bool)->R{let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;let mut n=s.cfg.clone();n.hidden.retain(|v|v!=&id);if hidden{n.hidden.push(id)}s.commit(n,None)}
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
 command.creation_flags(0x08000000);
 command
}
 fn collect_gpu_metrics()->Vec<GpuMetrics>{
  #[cfg(windows)] {
  if let Ok(output)=hidden_command("nvidia-smi").args(["--query-gpu=name,utilization.gpu,temperature.gpu,memory.used,memory.total","--format=csv,noheader,nounits"]).output(){
   if output.status.success(){
    let stdout=String::from_utf8_lossy(&output.stdout);
    let gpus=stdout.lines().filter_map(|line|{let parts:Vec<_>=line.split(',').map(str::trim).collect();(parts.len()>=5).then(||GpuMetrics{name:parts[0].into(),usage:parts[1].parse().ok(),temperature:parts[2].parse().ok(),memory_used:parts[3].parse::<u64>().unwrap_or(0)*1024*1024,memory_total:parts[4].parse::<u64>().unwrap_or(0)*1024*1024})}).collect::<Vec<_>>();
    if !gpus.is_empty(){return gpus}
   }
  }
  // GPU Engine counters can tell physical adapters apart (luid + phys) for
  // Intel/AMD and for NVIDIA when nvidia-smi is unavailable.
  let script=r#"$names=@(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | Where-Object {$_.Name -notmatch 'Basic Display|Remote|Mirror'} | ForEach-Object {$_.Name}); $groups=(Get-Counter '\GPU Engine(*)\Utilization Percentage' -ErrorAction SilentlyContinue).CounterSamples | Group-Object {if($_.InstanceName -match '(luid_[^_]+_[^_]+_phys_\d+)'){$matches[1]}else{'gpu'}}; $i=0; $groups | ForEach-Object {$u=[math]::Round(($_.Group | Measure-Object -Property CookedValue -Maximum).Maximum,0); $n=$names[$i]; if(-not $n){$n="GPU $($i+1)"}; "$n|$u"; $i++}"#;
  if let Ok(output)=hidden_command("powershell").args(["-NoProfile","-NonInteractive","-Command",script]).output(){
   if output.status.success(){
    let gpus=String::from_utf8_lossy(&output.stdout).lines().filter_map(|line|{let (name,usage)=line.split_once('|')?;Some(GpuMetrics{name:name.trim().into(),usage:usage.trim().parse().ok(),..Default::default()})}).collect::<Vec<_>>();
    if !gpus.is_empty(){return gpus}
   }
  }
  }
 Vec::new()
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
   if let Ok(output)=hidden_command("powershell").args(["-NoProfile","-NonInteractive","-Command",script]).output(){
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
 static COMPONENT_TEMPERATURES:OnceLock<Mutex<(Instant,Vec<TemperatureReading>)>>=OnceLock::new(); fn collect_temperatures(gpus:&[GpuMetrics])->Vec<TemperatureReading>{
  let mut readings=gpus.iter().enumerate().filter_map(|(i,gpu)|gpu.temperature.filter(|v|v.is_finite()&&*v>0.0&&*v<150.0).map(|temperature|TemperatureReading{name:if gpus.len()>1{format!("GPU {}",i+1)}else{"GPU".into()},kind:"gpu".into(),temperature})).collect::<Vec<_>>();
  // Hardware sensors change slowly; cache the PowerShell/WMI lookup to keep
  // the two-second sampling loop light while GPU temperatures stay live.
  let extra=COMPONENT_TEMPERATURES.get_or_init(||Mutex::new((Instant::now()-Duration::from_secs(3600),Vec::new()))).lock().ok().map(|mut cache|{
   if cache.0.elapsed()<Duration::from_secs(10){cache.1.clone()}else{let next=collect_component_temperatures();*cache=(Instant::now(),next.clone());next}
  });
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
 #[tauri::command]
 fn install_temperature_sensor(app:tauri::AppHandle)->R<SensorStatus>{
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
 fn read_metrics(sys:&mut System)->Metrics{sys.refresh_cpu_usage();sys.refresh_memory();let total=sys.total_memory();let used=total.saturating_sub(sys.available_memory());let gpus=collect_gpu_metrics();let temperatures=collect_temperatures(&gpus);Metrics{cpu:sys.global_cpu_usage(),memory_used:used,memory_total:total,gpus,temperatures,stale:false}}
#[tauri::command]
fn system_metrics(host:State<'_,Host>)->R<Metrics>{drop(host.0.lock().map_err(|_|"状态锁定失败")?);static SYS:OnceLock<Mutex<System>>=OnceLock::new();let cell=SYS.get_or_init(||Mutex::new(System::new_with_specifics(RefreshKind::nothing().with_cpu(CpuRefreshKind::everything()).with_memory(MemoryRefreshKind::everything()))));let mut sys=cell.lock().map_err(|_|"采样器锁定失败")?;Ok(read_metrics(&mut sys))}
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
    bar::apply_topmost(&window,enabled)?;
    window.set_always_on_top(enabled).map_err(|e|e.to_string())?;
  }
  if let Some(window)=app.get_webview_window("desktop-dock"){
    bar::apply_topmost(&window,enabled)?;
    window.set_always_on_top(enabled).map_err(|e|e.to_string())?;
  }
  Ok(())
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
fn main(){tauri::Builder::default().plugin(tauri_plugin_single_instance::init(|app,_,_|{let _=desktop::restore(app,false);})).plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent,None)).setup(|app|{
 let dir=home(app.handle())?;std::fs::create_dir_all(&dir).map_err(|_|"无法创建应用目录")?;let safe=std::env::args().any(|v|v=="--safe-mode");let mut st=Store::open(&dir.join("xstar.sqlite3"),safe)?;st.init_desktop()?;let is_safe=st.safe;app.manage(Host(Mutex::new(st)));
      desktop::setup(app.handle(),is_safe)?;bar::prepare_desktop_dock(app.handle())?;desktop::restore(app.handle(),false)?;
 let apph=app.handle().clone();
 tauri::async_runtime::spawn(async move {
  let mut sys=System::new();
  loop {
   tokio::time::sleep(Duration::from_secs(2)).await;
    let Some(w)=apph.get_webview_window("main") else {break};
    bar::maintain(&apph);
   if !w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(true) {continue}
   let _=desktop::fit(&w);
   let enabled=apph.state::<Host>().0.lock().is_ok_and(|s|!s.safe && s.cfg.active("monitor") && !s.cfg.hidden.iter().any(|id|id=="monitor"));
   if !enabled {continue}
     let _=apph.emit("metrics",read_metrics(&mut sys));
  }
 });Ok(())})
    .invoke_handler(tauri::generate_handler![get_plugins,get_config,set_plugin,set_hidden,save_layout,add_project,system_metrics,install_temperature_sensor,launch_app,launch_ai,apply_theme,exit_safe_mode,set_dock_offset,set_dock_position,set_dock_always_on_top,sync_desktop_dock,resize_desktop_dock,move_desktop_dock,bar::begin_desktop_dock_drag,bar::open_dock_tray,bar::hide_dock_tray,desktop::desktop_surface,desktop::hide_desktop,desktop::hide_surface,desktop::login_start,tasks::dock_windows,tasks::running_apps,tasks::dock_icon,tasks::activate_window,tasks::toggle_window,tasks::activate_running_app,
     dock::dock_menu,dock::dock_close,dock::open_task_manager,dock::dock_executable,dock::dock_portables,desktop::present_panel,desktop::dock_focus,desktop_files::desktop_entries,desktop_files::desktop_open,desktop_files::desktop_icons,
    file_actions::desktop_edit,launcher::programs,launcher::program_open,launcher::program_icons,
     bar::bar_mode,bar::bar_action,bar::thumbnail,bar::hotkeys,bar::show_group,bar::tray_items,bar::tray_activate
 ]).run(tauri::generate_context!()).expect("XStar 启动失败")}
