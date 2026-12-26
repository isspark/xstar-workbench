pub mod types;
mod temperature;

#[cfg(windows)]
mod windows;

use crate::monitor::types::*;
use crate::store::{Host,MonitorCardConfig,R};
use std::sync::mpsc;
use std::time::{Duration,Instant};
use tauri::{Emitter,Manager,State};

#[derive(Clone)]
pub struct MonitorService{
 tx:mpsc::Sender<Command>,
}

enum Command{
 Subscribe{window:String,interval_ms:u64,reply:mpsc::SyncSender<Result<SubscribeResponse,String>>},
 Unsubscribe{id:u64,window:String},
}

impl MonitorService{
 pub fn start(app:tauri::AppHandle)->Self{
  temperature::cleanup_legacy_ohm(&app);
  let (tx,rx)=mpsc::channel();
  let _=std::thread::Builder::new().name("xstar-monitor-sampler".into()).spawn(move||{
   Runner::new(app).run(rx);
  });
  Self{tx}
 }

 fn subscribe(&self,window:String,interval_ms:u64)->Result<SubscribeResponse,String>{
  let (reply_tx,reply_rx)=mpsc::sync_channel(1);
  self.tx.send(Command::Subscribe{window,interval_ms,reply:reply_tx}).map_err(|_|"监控服务不可用".to_string())?;
  reply_rx.recv_timeout(Duration::from_secs(3)).map_err(|_|"监控采样超时".to_string())?
 }

 fn unsubscribe(&self,id:u64,window:String){
  let _=self.tx.send(Command::Unsubscribe{id,window});
 }
}

struct Subscription{
 id:u64,
 window:String,
 interval_ms:u64,
 last_sent:Instant,
}

struct Collectors{
 cpu_mem:windows::cpu::CpuMemoryCollector,
 volumes:windows::disk::VolumeCollector,
 disk_io:windows::disk::DiskIoCollector,
 network:windows::network::NetworkCollector,
 gpu:windows::gpu::GpuCollector,
 temperature:temperature::TemperatureCollector,
}

impl Collectors{
 fn new()->Self{
  Self{
   cpu_mem:windows::cpu::CpuMemoryCollector::new(),
   volumes:windows::disk::VolumeCollector::new(),
   disk_io:windows::disk::DiskIoCollector::new(),
   network:windows::network::NetworkCollector::new(),
   gpu:windows::gpu::GpuCollector::new(),
   temperature:temperature::TemperatureCollector::new(),
  }
 }
 fn reset_baselines(&mut self){
  self.cpu_mem.reset_baseline();
  self.disk_io.reset_baseline();
  self.network.reset_baseline();
  self.gpu.reset_baseline();
 }
}

struct Runner{
 app:tauri::AppHandle,
 collectors:Collectors,
 subscriptions:Vec<Subscription>,
 next_id:u64,
 seq:u64,
 snapshot:MonitorSnapshot,
 history:MonitorHistory,
 last_collect:Option<Instant>,
 last_collect_wall_ms:u64,
 collecting:bool,
}

impl Runner{
 fn new(app:tauri::AppHandle)->Self{
  Self{
   app,
   collectors:Collectors::new(),
   subscriptions:Vec::new(),
   next_id:1,
   seq:0,
   snapshot:MonitorSnapshot::empty(2000),
   history:MonitorHistory::new(),
   last_collect:None,
   last_collect_wall_ms:0,
   collecting:false,
  }
 }

 fn run(mut self,rx:mpsc::Receiver<Command>){
  loop{
   let wait=self.next_wait();
   match rx.recv_timeout(wait){
    Ok(command)=>{
     self.handle_command(command);
     while let Ok(command)=rx.try_recv(){self.handle_command(command)}
    }
    Err(mpsc::RecvTimeoutError::Timeout)=>{}
    Err(mpsc::RecvTimeoutError::Disconnected)=>break,
   }
   self.tick();
  }
 }

 fn next_wait(&self)->Duration{
  if self.subscriptions.is_empty(){return Duration::from_secs(3600)}
  let interval=Duration::from_millis(self.effective_interval_ms());
  match self.last_collect{
   None=>Duration::ZERO,
   Some(at)=>{
    let elapsed=at.elapsed();
    if elapsed>=interval{Duration::ZERO}else{interval-elapsed}
   }
  }
 }

 fn effective_interval_ms(&self)->u64{
  self.subscriptions.iter().map(|sub|sub.interval_ms).min().unwrap_or(2000).clamp(1000,5000)
 }

 fn handle_command(&mut self,command:Command){
  match command{
   Command::Subscribe{window,interval_ms,reply}=>{
    // Validate the window still exists before allocating a subscription.
    if self.app.get_webview_window(&window).is_none(){
     let _=reply.send(Err("订阅窗口不存在".into()));
     return;
    }
    let interval_ms=interval_ms.clamp(1000,5000);
    let had_subscriptions=!self.subscriptions.is_empty();
    let id=self.next_id;
    self.next_id+=1;
    let now_instant=Instant::now();
    let need_immediate=!had_subscriptions&&self.last_collect.is_none_or(|at|at.elapsed()>=Duration::from_secs(5));
    if need_immediate{
     // Idle periods invalidate delta baselines (counter/rate collectors);
     // re-warm them so the first frame after subscribing is honest.
     self.collectors.reset_baselines();
     self.last_collect=None;
    }
    self.subscriptions.push(Subscription{id,window:window.clone(),interval_ms,last_sent:now_instant});
    if need_immediate||self.last_collect.is_none_or(|at|at.elapsed()>=Duration::from_millis(250)){
     let effective=self.effective_interval_ms();
     self.collect_once(effective);
     if let Some(sub)=self.subscriptions.iter_mut().find(|sub|sub.id==id){sub.last_sent=Instant::now()}
    }
    let response=SubscribeResponse{
     subscription_id:id,
     snapshot:self.snapshot.clone(),
     history:self.history.clone(),
     interval_ms,
     history_window_ms:HISTORY_WINDOW_MS,
    };
    let _=reply.send(Ok(response));
   }
   Command::Unsubscribe{id,window}=>{
    self.subscriptions.retain(|sub|!(sub.id==id&&sub.window==window));
    if self.subscriptions.is_empty(){
     // Stop sampling immediately; next subscribe re-warms delta collectors.
     self.last_collect=None;
    }
   }
  }
 }

 fn tick(&mut self){
  if self.subscriptions.is_empty(){return}
  self.subscriptions.retain(|sub|self.app.get_webview_window(&sub.window).is_some());
  if self.subscriptions.is_empty(){return}
  let any_visible=self.subscriptions.iter().any(|sub|{
   self.app.get_webview_window(&sub.window).is_some_and(|window|window.is_visible().unwrap_or(false)&&!window.is_minimized().unwrap_or(false))
  });
  if !any_visible{return}
  let effective=self.effective_interval_ms();
  let due=match self.last_collect{
   None=>true,
   Some(at)=>at.elapsed()>=Duration::from_millis(effective),
  };
  if !due{return}
  // Detect sleep/resume or a long stall. Delta collectors are re-warmed so we
  // never report a spike caused by an hours-long measurement gap.
  let wall=now_ms();
  let expected=effective.saturating_mul(3).max(5000);
  let long_gap=self.last_collect.is_some_and(|at|at.elapsed()>Duration::from_millis(expected.saturating_add(3000)));
  let wall_gap=self.last_collect_wall_ms>0&&wall.saturating_sub(self.last_collect_wall_ms)>expected+5000;
  if long_gap||wall_gap{
   self.collectors.reset_baselines();
  }
  self.collect_once(effective);
  self.deliver();
 }

 fn collect_once(&mut self,interval_ms:u64){
  if self.collecting{return}
  self.collecting=true;
  let now=now_ms();
  self.seq+=1;

  let cpu_result=self.collectors.cpu_mem.collect();
  self.snapshot.cpu.apply(cpu_result.0,now,interval_ms);
  self.snapshot.memory.apply(cpu_result.1,now,interval_ms);

  let volumes=self.collectors.volumes.collect().map(Sample::Ready);
  self.snapshot.disks.apply(volumes,now,interval_ms);

  let disk_io=self.collectors.disk_io.collect();
  self.snapshot.disk_io.apply(disk_io,now,interval_ms);

  let network=self.collectors.network.collect();
  self.snapshot.network.apply(network,now,interval_ms);

  let gpu_result=self.collectors.gpu.collect();
  let gpu_for_temps=match &gpu_result{
   Ok(Sample::Ready(gpus))=>gpus.clone(),
   _=>self.snapshot.gpus.value.clone().unwrap_or_default(),
  };
  self.snapshot.gpus.apply(gpu_result,now,interval_ms);

  let helper_temps=self.collectors.temperature.collect();
  let gpu_temps=windows::disk::gpu_temperature_readings(&gpu_for_temps);
  let temps=match helper_temps{
   Ok(mut readings)=>{
    // Prefer NVML GPU temperatures only when the helper provided no GPU sensor
    // of its own, avoiding duplicate readings for the same card.
    if !readings.iter().any(|reading|reading.kind=="gpu"){
     readings.extend(gpu_temps);
    }
    Ok(Sample::Ready(readings))
   }
   Err(error)=>{
    if gpu_temps.is_empty(){Err(error)}else{Ok(Sample::Ready(gpu_temps))}
   }
  };
  self.snapshot.temperatures.apply(temps,now,interval_ms);

  self.snapshot.seq=self.seq;
  self.snapshot.ts=now;
  self.snapshot.interval_ms=interval_ms;

  self.record_history(now);
  self.last_collect=Some(Instant::now());
  self.last_collect_wall_ms=now;
  self.collecting=false;
 }

 fn record_history(&mut self,now:u64){
  if let Some(cpu)=self.snapshot.cpu.value.as_ref().filter(|_|self.snapshot.cpu.state==SectionState::Ok){
   self.push("cpu",now,cpu.usage_pct as f64);
  }
  if let Some(memory)=self.snapshot.memory.value.as_ref().filter(|_|self.snapshot.memory.state==SectionState::Ok){
   if memory.total>0{self.push("memory",now,100.0*memory.used as f64/memory.total as f64);}
  }
  let disk=self.snapshot.disk_io.value.as_ref().filter(|_|self.snapshot.disk_io.state==SectionState::Ok).map(|disk|(disk.read_bps,disk.write_bps));
  if let Some((read,write))=disk{
   self.push("disk:read",now,read);
   self.push("disk:write",now,write);
  }
  let network=self.snapshot.network.value.as_ref().filter(|_|self.snapshot.network.state==SectionState::Ok).map(|network|(network.rx_bps,network.tx_bps));
  if let Some((rx,tx))=network{
   self.push("net:rx",now,rx);
   self.push("net:tx",now,tx);
  }
  let gpu_points=self.snapshot.gpus.value.as_ref().filter(|_|self.snapshot.gpus.state==SectionState::Ok).map(|gpus|{
   gpus.iter().filter_map(|gpu|gpu.usage_pct.map(|usage|(format!("gpu:{}",gpu.id),usage as f64))).collect::<Vec<_>>()
  }).unwrap_or_default();
  for (key,usage) in gpu_points{
   self.push(&key,now,usage);
  }
  let cutoff=now.saturating_sub(HISTORY_WINDOW_MS+1500);
  for points in self.history.values_mut(){
   points.retain(|point|point.ts>=cutoff);
  }
  self.history.retain(|_,points|!points.is_empty());
 }

 fn push(&mut self,key:&str,ts:u64,value:f64){
  if !value.is_finite(){return}
  let entry=self.history.entry(key.to_string()).or_default();
  if entry.last().is_some_and(|last|last.ts==ts){return}
  entry.push(HistoryPoint{ts,v:value});
 }

 fn deliver(&mut self){
  let now=Instant::now();
  for sub in &mut self.subscriptions{
   if now.duration_since(sub.last_sent)<Duration::from_millis(sub.interval_ms){continue}
   let event=MonitorEvent{subscription_id:sub.id,snapshot:self.snapshot.clone()};
   let _=self.app.emit_to(sub.window.clone(),"monitor:snapshot",event);
   sub.last_sent=now;
  }
  // Drop subscriptions whose window was destroyed while subscribed.
  let app=&self.app;
  self.subscriptions.retain(|sub|app.get_webview_window(&sub.window).is_some());
 }
}

fn validate_interval(value:u64)->Result<u64,String>{
 match value{1|2|5=>Ok(value),_=>Err("刷新间隔仅支持 1、2 或 5 秒".into())}
}

fn subscription_window(window:&tauri::WebviewWindow)->Result<String,String>{
 let label=window.label().to_string();
 if crate::displays::is_desktop_label(&label)||label=="panel"{Ok(label)}else{Err("当前窗口无权订阅系统监控".into())}
}

#[tauri::command]
pub async fn monitor_subscribe(
 app:tauri::AppHandle,
 host:State<'_,Host>,
 service:State<'_,MonitorService>,
 window:tauri::WebviewWindow,
 interval:Option<u64>,
)->R<SubscribeResponse>{
 let _=&app;
 let label=subscription_window(&window)?;
 let configured={
  let s=host.0.lock().map_err(|_|"状态锁定失败")?;
  if s.safe{return Err("安全模式下无法使用系统监控".into())}
  if !s.cfg.active("monitor"){return Err("系统资源插件未启用".into())}
  s.cfg.interval.clamp(1,5)
 };
 let interval_ms=match interval{
  Some(seconds)=>validate_interval(seconds)?*1000,
  None=>configured*1000,
 };
 let service=service.inner().clone();
 tauri::async_runtime::spawn_blocking(move||service.subscribe(label,interval_ms)).await.map_err(|_|"监控采样任务失败".to_string())?
}

#[tauri::command]
pub fn monitor_unsubscribe(service:State<'_,MonitorService>,window:tauri::WebviewWindow,subscription_id:u64)->R{
 let label=subscription_window(&window)?;
 service.inner().unsubscribe(subscription_id,label);
 Ok(())
}

#[tauri::command]
pub async fn monitor_sensor_status()->R<SensorStatus>{
 tauri::async_runtime::spawn_blocking(temperature::sensor_status).await.map_err(|_|"温度组件状态读取失败".to_string())
}

#[tauri::command]
pub async fn install_temperature_sensor(app:tauri::AppHandle,host:State<'_,Host>)->R<SensorStatus>{
 {
  let s=host.0.lock().map_err(|_|"状态锁定失败")?;
  if s.safe{return Err("安全模式下无法安装温度组件".into())}
  if !s.cfg.active("monitor"){return Err("系统资源插件未启用".into())}
 }
 let app2=app.clone();
 let result=tauri::async_runtime::spawn_blocking(move||{
  let status=temperature::install_helper(&app2)?;
  temperature::cleanup_legacy_ohm(&app2);
  Ok::<SensorStatus,String>(status)
 }).await.map_err(|_|"温度组件安装任务失败".to_string())?;
 result
}

#[tauri::command]
pub fn set_monitor_interval(host:State<'_,Host>,interval:u64)->R<u64>{
 let interval=validate_interval(interval)?;
 let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
 if !s.cfg.enabled.contains_key("monitor"){return Err("系统资源插件尚未安装".into())}
 let mut next=s.cfg.clone();
 next.interval=interval;
 s.commit(next,None)?;
 Ok(interval)
}

#[tauri::command]
pub fn set_monitor_card_item(host:State<'_,Host>,key:String,enabled:bool)->R<MonitorCardConfig>{
 let mut s=host.0.lock().map_err(|_|"状态锁定失败")?;
 if !s.cfg.enabled.contains_key("monitor"){return Err("系统资源插件尚未安装".into())}
 let mut next=s.cfg.clone();
 next.monitor_card.set(&key,enabled)?;
 let saved=next.monitor_card.clone();
 s.commit(next,None)?;
 Ok(saved)
}

#[cfg(test)]
mod tests{
 use super::*;

 #[test]
 fn validates_interval_choices(){
  assert_eq!(validate_interval(1),Ok(1));
  assert_eq!(validate_interval(2),Ok(2));
  assert_eq!(validate_interval(5),Ok(5));
  assert!(validate_interval(3).is_err());
 }

 #[test]
 fn smoke_collects_real_system_metrics(){
  let mut collectors=Collectors::new();
  let (cpu_first,memory_first)=collectors.cpu_mem.collect();
  assert!(matches!(cpu_first,Ok(Sample::Warming)),"CPU must warm up first: {cpu_first:?}");
  assert!(matches!(memory_first,Ok(Sample::Ready(_))),"memory should be ready immediately");
  let volumes=collectors.volumes.collect().expect("volumes");
  assert!(!volumes.is_empty());
  assert!(matches!(collectors.disk_io.collect(),Ok(Sample::Warming)));
  assert!(matches!(collectors.network.collect(),Ok(Sample::Warming)));
  let gpu_first=collectors.gpu.collect();
  let temp_first=collectors.temperature.collect();
  println!("gpu first: {gpu_first:?}");
  println!("temp first: {temp_first:?}");

  std::thread::sleep(Duration::from_millis(1300));
  let (cpu_second,memory_second)=collectors.cpu_mem.collect();
  match cpu_second{
   Ok(Sample::Ready(cpu))=>assert!(cpu.usage_pct>=0.0&&cpu.usage_pct<=100.0,"cpu usage in range"),
   other=>panic!("cpu did not become ready: {other:?}"),
  }
  assert!(matches!(memory_second,Ok(Sample::Ready(_))));
  let volumes=collectors.volumes.collect().expect("volumes");
  println!("volumes: {}",volumes.len());
  let disk=collectors.disk_io.collect();
  match &disk{
   Ok(Sample::Ready(io))=>assert!(io.read_bps>=0.0&&io.write_bps>=0.0&&io.busy_pct>=0.0),
   other=>panic!("disk io did not become ready: {other:?}"),
  }
  let network=collectors.network.collect();
  match &network{
   Ok(Sample::Ready(net))=>{
    assert!(net.rx_bps>=0.0&&net.tx_bps>=0.0);
    println!("network adapters: {}",net.adapters.len());
   }
   other=>panic!("network did not become ready: {other:?}"),
  }
  let gpu_second=collectors.gpu.collect();
  match &gpu_second{
   Ok(Sample::Ready(gpus))=>{
    assert!(!gpus.is_empty());
    println!("gpus: {gpus:?}");
   }
   other=>panic!("gpu did not become ready: {other:?}"),
  }
  let temp_second=collectors.temperature.collect();
  println!("temp second: {temp_second:?}");
 }
}
