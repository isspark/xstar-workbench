use crate::monitor::types::{SensorStatus,TemperatureValue};
use serde::Deserialize;
use std::io::{BufRead,BufReader,Write};
use std::path::{Path,PathBuf};
use std::sync::mpsc::{self,SyncSender,TrySendError};
use std::time::Duration;

#[cfg(windows)]
const PIPE_PATH:&str=r"\\.\pipe\xstar-sensor-v1";
const HELPER_EXE:&str="xstar-sensor-helper.exe";
const HELPER_VERSION:&str="0.9.6";

#[derive(Deserialize)]
struct HelperResponse{
 #[serde(default)] v:u32,
 #[serde(default)] ts_ms:u64,
 #[serde(default)] sensors:Vec<HelperSensor>,
}

#[derive(Deserialize)]
struct HelperSensor{
 #[serde(default)] id:String,
 #[serde(default)] kind:String,
 #[serde(default)] label:String,
 #[serde(default)] hardware:String,
 value:f32,
}

pub fn helper_exe()->PathBuf{
 if let Some(path)=std::env::var_os("XSTAR_SENSOR_HELPER_PATH"){return PathBuf::from(path)}
 let base=std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(||PathBuf::from(r"C:\Program Files"));
 base.join("XStar").join("Sensor").join(HELPER_EXE)
}

fn pawnio_installed()->bool{
 let dir=std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(||PathBuf::from(r"C:\Program Files")).join("PawnIO");
 dir.join("PawnIOLib.dll").is_file()||dir.join("PawnIOUtil.exe").is_file()
}

pub fn sensor_status()->SensorStatus{
 let path=helper_exe();
 let installed=path.is_file();
 let running=installed&&query_helper().is_ok();
 SensorStatus{
  installed,
  running,
  pawnio:pawnio_installed(),
  path:path.display().to_string(),
  version:installed.then(||HELPER_VERSION.to_string()),
  error:if installed&&!running{Some("温度组件未运行".into())}else if !installed{Some("温度组件未安装".into())}else{None},
 }
}

fn query_helper()->Result<Vec<TemperatureValue>,String>{
 #[cfg(windows)]
 {
  let mut file=std::fs::OpenOptions::new().read(true).write(true).open(PIPE_PATH).map_err(|_|"无法连接温度组件".to_string())?;
  file.write_all(b"get\n").map_err(|_|"温度组件通信失败".to_string())?;
  file.flush().map_err(|_|"温度组件通信失败".to_string())?;
  let mut reader=BufReader::new(file);
  let mut line=String::new();
  reader.read_line(&mut line).map_err(|_|"温度组件响应失败".to_string())?;
  parse_helper_response(&line)
 }
 #[cfg(not(windows))]
 {
  Err("当前平台不支持温度组件".into())
 }
}

fn parse_helper_response(line:&str)->Result<Vec<TemperatureValue>,String>{
 let response:HelperResponse=serde_json::from_str(line.trim()).map_err(|_|"温度组件返回了无效数据".to_string())?;
 if response.v!=0&&response.v!=1{return Err("温度组件版本不兼容".into())}
 let _=response.ts_ms;
 let mut values=Vec::new();
 for sensor in response.sensors{
  if !sensor.value.is_finite()||sensor.value<=0.0||sensor.value>=200.0{continue}
  let kind=normalize_kind(&sensor.kind);
  let label=if sensor.label.trim().is_empty(){sensor.hardware.clone()}else{sensor.label.trim().to_string()};
  if label.is_empty(){continue}
  // Ignore threshold/resolution pseudo sensors from SPD/NVMe metadata.
  let lower=label.to_ascii_lowercase();
  if ["limit","resolution","warning","critical","threshold","hysteresis"].iter().any(|keyword|lower.contains(keyword)){continue}
  let id=if sensor.id.trim().is_empty(){format!("helper:{kind}:{label}")}else{sensor.id};
  values.push(TemperatureValue{id,kind,label,hardware:sensor.hardware,temperature:sensor.value,source:"helper".into()});
 }
 // Remove duplicate sensor identifiers and sort by kind priority.
 values.sort_by(|a,b|(kind_order(&a.kind),&a.label).cmp(&(kind_order(&b.kind),&b.label)));
 values.dedup_by(|a,b|a.id==b.id);
 Ok(values)
}

fn normalize_kind(kind:&str)->String{
 match kind.to_ascii_lowercase().as_str(){
  "cpu"=>"cpu",
  "gpu"=>"gpu",
  "memory"=>"memory",
  "motherboard"=>"motherboard",
  "storage"|"disk"=>"storage",
  _=>"other",
 }.to_string()
}

fn kind_order(kind:&str)->u8{
 match kind{"cpu"=>0,"gpu"=>1,"motherboard"=>2,"memory"=>3,"storage"=>4,_=>5}
}

/// Temperature readings are fetched on a dedicated worker thread so a stalled
/// helper pipe can never block the shared metrics sampler.
pub struct TemperatureCollector{
 request:SyncSender<SyncSender<Result<Vec<TemperatureValue>,String>>>,
}

impl TemperatureCollector{
 pub fn new()->Self{
  let (request,rx)=mpsc::sync_channel::<SyncSender<Result<Vec<TemperatureValue>,String>>>(1);
  let _=std::thread::Builder::new().name("xstar-monitor-temp".into()).spawn(move||{
   while let Ok(reply)=rx.recv(){
    let result=if helper_exe().is_file(){
     query_helper().map(|mut values|{
      values.iter_mut().for_each(|value|value.source="helper".into());
      values
     })
    }else{
     Err("温度组件未安装".into())
    };
    let _=reply.send(result);
   }
  });
  Self{request}
 }

 pub fn collect(&mut self)->Result<Vec<TemperatureValue>,String>{
  let (reply_tx,reply_rx)=mpsc::sync_channel(1);
  match self.request.try_send(reply_tx){
   Ok(())=>{},
   Err(TrySendError::Full(_))=>return Err("温度组件响应超时".into()),
   Err(TrySendError::Disconnected(_))=>return Err("温度采集线程不可用".into()),
  }
  match reply_rx.recv_timeout(Duration::from_millis(450)){
   Ok(result)=>result,
   Err(_)=>Err("温度组件响应超时".into()),
  }
 }
}

pub fn bundled_helper_dir(app:&tauri::AppHandle)->Result<PathBuf,String>{
 use tauri::Manager;
 use tauri::path::BaseDirectory;
 if let Ok(path)=app.path().resolve("resources/sensor/xstar-sensor-helper.exe",BaseDirectory::Resource){
  if path.is_file(){
   if let Some(dir)=path.parent(){return Ok(dir.to_path_buf())}
  }
 }
 let dev=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join("sensor");
 if dev.join(HELPER_EXE).is_file(){return Ok(dev)}
 Err("安装包缺少温度组件".into())
}

pub fn install_helper(app:&tauri::AppHandle)->Result<SensorStatus,String>{
 let dir=bundled_helper_dir(app)?;
 let exe=dir.join(HELPER_EXE);
 run_elevated(&exe,"--install")?;
 // Give the service a moment to start and answer the first pipe request.
 for _ in 0..40{
  let status=sensor_status();
  if status.installed&&status.running{return Ok(status)}
  std::thread::sleep(Duration::from_millis(150));
 }
 let status=sensor_status();
 if status.installed{
  Err(if status.running{"温度组件已启动但状态异常".into()}else{"温度组件已安装，但服务未能启动".into()})
 }else{
  Err("温度组件安装失败".into())
 }
}

#[cfg(windows)]
fn run_elevated(program:&Path,parameters:&str)->Result<(),String>{
 use windows::core::PCWSTR;
 use windows::Win32::Foundation::CloseHandle;
 use windows::Win32::System::Threading::{GetExitCodeProcess,WaitForSingleObject,INFINITE};
 use windows::Win32::UI::Shell::{ShellExecuteExW,SHELLEXECUTEINFOW,SEE_MASK_NOCLOSEPROCESS,SEE_MASK_NOASYNC};
 let wide=|value:&str|value.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
 let verb=wide("runas");
 let file=wide(&program.display().to_string());
 let params=wide(parameters);
 let mut info=SHELLEXECUTEINFOW{
  cbSize:std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
  fMask:SEE_MASK_NOCLOSEPROCESS|SEE_MASK_NOASYNC,
  lpVerb:PCWSTR::from_raw(verb.as_ptr()),
  lpFile:PCWSTR::from_raw(file.as_ptr()),
  lpParameters:PCWSTR::from_raw(params.as_ptr()),
  nShow:0,
  ..Default::default()
 };
 unsafe{
  ShellExecuteExW(&mut info).map_err(|e|{
   if e.code().0 as u32==0x800704C7{"已取消管理员授权".to_string()}else{format!("无法请求管理员权限：{e}")}
  })?;
  WaitForSingleObject(info.hProcess,INFINITE);
  let mut code=1u32;
  let _=GetExitCodeProcess(info.hProcess,&mut code);
  let _=CloseHandle(info.hProcess);
  if code!=0{return Err(format!("温度组件安装失败（错误码 {code}）"))}
 }
 Ok(())
}

#[cfg(not(windows))]
fn run_elevated(_program:&Path,_parameters:&str)->Result<(),String>{Err("当前平台不支持温度组件".into())}

/// Best-effort cleanup of the legacy OpenHardwareMonitor component. Files are
/// under the app data directory; the scheduled task itself needs elevation and
/// is also removed by the new helper installer.
pub fn cleanup_legacy_ohm(app:&tauri::AppHandle){
 use tauri::Manager;
 if let Ok(dir)=app.path().app_data_dir(){
  let legacy=dir.join("temperature");
  if legacy.exists(){
   let _=std::fs::remove_dir_all(&legacy);
  }
 }
}

#[cfg(test)]
mod tests{
 use super::*;

 #[test]
 fn parses_helper_payload(){
  let line=r#"{"v":1,"ts_ms":123,"sensors":[{"id":"lhm:/cpu/0/temp/1","kind":"cpu","label":"Core (Tctl/Tdie)","hardware":"AMD Ryzen","value":47.5},{"id":"lhm:/ram/limit","kind":"memory","label":"Thermal Sensor Critical High Limit","hardware":"RAM","value":85},{"id":"bad","kind":"cpu","label":"ignored","hardware":"x","value":0}]}"#;
  let readings=parse_helper_response(line).expect("valid payload");
  assert_eq!(readings.len(),1);
  assert_eq!(readings[0].kind,"cpu");
  assert_eq!(readings[0].label,"Core (Tctl/Tdie)");
  assert!((readings[0].temperature-47.5).abs()<0.01);
  assert_eq!(normalize_kind("Storage"),"storage");
 }
}
