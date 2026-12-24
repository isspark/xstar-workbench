use crate::monitor::types::{DiskIoValue,Sample,TemperatureValue,VolumeInfo};
use std::time::{Duration,Instant};

#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::System::Performance::{PdhAddEnglishCounterW,PdhCloseQuery,PdhCollectQueryData,PdhGetFormattedCounterValue,PdhOpenQueryW,PDH_CSTATUS_NEW_DATA,PDH_CSTATUS_VALID_DATA,PDH_FMT_COUNTERVALUE,PDH_FMT_DOUBLE,PDH_HCOUNTER,PDH_HQUERY};

pub struct VolumeCollector{
 cache:Option<(Instant,Result<Vec<VolumeInfo>,String>)>,
}

impl VolumeCollector{
 pub fn new()->Self{Self{cache:None}}
 pub fn collect(&mut self)->Result<Vec<VolumeInfo>,String>{
  if let Some((when,result))=self.cache.as_ref(){
   if when.elapsed()<Duration::from_secs(5){return result.clone()}
  }
  let result=read_volumes();
  self.cache=Some((Instant::now(),result.clone()));
  result
 }
}

#[cfg(windows)]
fn read_volumes()->Result<Vec<VolumeInfo>,String>{
 use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW,GetDriveTypeW,GetLogicalDriveStringsW,GetVolumeInformationW};
 let mut buffer=vec![0u16;512];
 let copied=unsafe{GetLogicalDriveStringsW(buffer.len() as u32,buffer.as_mut_ptr())};
 if copied==0{return Err("无法枚举磁盘卷".into())}
 let mut volumes=Vec::new();
 let mut start=0usize;
 while start<copied as usize&&start<buffer.len(){
  let len=buffer[start..].iter().position(|&c|c==0).unwrap_or(buffer.len()-start);
  if len==0{break}
  let root=String::from_utf16_lossy(&buffer[start..start+len]);
  start+=len+1;
  if root.is_empty(){continue}
  let wide:Vec<u16>=root.encode_utf16().chain(std::iter::once(0)).collect();
  let drive_type=unsafe{GetDriveTypeW(wide.as_ptr())};
  // Fixed disks and removable storage only; skip CD-ROM/network/unknown.
  if drive_type!=3&&drive_type!=2{continue}
  let mut free_to_caller=0u64;
  let mut total=0u64;
  let mut total_free=0u64;
  let ok=unsafe{GetDiskFreeSpaceExW(wide.as_ptr(),&mut free_to_caller,&mut total,&mut total_free)};
  if ok==0||total==0{continue}
  let mut label_buf=vec![0u16;256];
  let mut fs_buf=vec![0u16;64];
  let ok=unsafe{GetVolumeInformationW(wide.as_ptr(),label_buf.as_mut_ptr(),label_buf.len() as u32,std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),fs_buf.as_mut_ptr(),fs_buf.len() as u32)};
  let label=if ok!=0{wide_string(&label_buf)}else{String::new()};
  let fs=if ok!=0{wide_string(&fs_buf)}else{String::new()};
  volumes.push(VolumeInfo{
   id:root.clone(),
   mount:root,
   label,
   fs,
   total,
   used:total.saturating_sub(total_free),
   free:free_to_caller,
   removable:drive_type==2,
  });
 }
 volumes.sort_by(|a,b|a.mount.cmp(&b.mount));
 if volumes.is_empty(){Err("未检测到本地磁盘卷".into())}else{Ok(volumes)}
}

#[cfg(windows)]
fn wide_string(buf:&[u16])->String{
 let len=buf.iter().position(|&c|c==0).unwrap_or(buf.len());
 String::from_utf16_lossy(&buf[..len]).trim().to_string()
}

#[cfg(not(windows))]
fn read_volumes()->Result<Vec<VolumeInfo>,String>{Err("当前平台不支持磁盘读取".into())}

#[cfg(windows)]
struct PdhQuery{handle:PDH_HQUERY}
#[cfg(windows)]
impl Drop for PdhQuery{fn drop(&mut self){unsafe{let _=PdhCloseQuery(self.handle);}}}
#[cfg(windows)]
unsafe impl Send for PdhQuery{}

#[cfg(windows)]
struct DiskIoQuery{
 read:PDH_HCOUNTER,
 write:PDH_HCOUNTER,
 idle:PDH_HCOUNTER,
 _query:PdhQuery,
}

#[cfg(windows)]
impl DiskIoQuery{
 fn open()->Result<Self,String>{
  let mut handle=PDH_HQUERY::default();
  let open=unsafe{PdhOpenQueryW(PCWSTR::null(),0,&mut handle)};
  if open!=0{return Err("无法打开磁盘性能查询".into())}
  let query=PdhQuery{handle};
  let add=|path:&str|->Result<PDH_HCOUNTER,String>{
   let wide:Vec<u16>=path.encode_utf16().chain(std::iter::once(0)).collect();
   let mut counter=PDH_HCOUNTER::default();
   let status=unsafe{PdhAddEnglishCounterW(query.handle,PCWSTR(wide.as_ptr()),0,&mut counter)};
   if status!=0{Err(format!("缺少性能计数器：{path}"))}else{Ok(counter)}
  };
  let read=add(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec")?;
  let write=add(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec")?;
  let idle=add(r"\PhysicalDisk(_Total)\% Idle Time")?;
  Ok(Self{read,write,idle,_query:query})
 }

 fn read_value(counter:PDH_HCOUNTER)->Result<f64,u32>{
  let mut value=PDH_FMT_COUNTERVALUE::default();
  let status=unsafe{PdhGetFormattedCounterValue(counter,PDH_FMT_DOUBLE,None,&mut value)};
  if status!=0{return Err(status)}
  unsafe{
   if value.CStatus!=PDH_CSTATUS_VALID_DATA&&value.CStatus!=PDH_CSTATUS_NEW_DATA{return Err(value.CStatus)}
   let double=value.Anonymous.doubleValue;
   if double.is_finite(){Ok(double)}else{Err(0)}
  }
 }
}

pub struct DiskIoCollector{
 #[cfg(windows)] query:Option<DiskIoQuery>,
 #[cfg(windows)] last_init:Option<Instant>,
 ready:bool,
}

impl DiskIoCollector{
 pub fn new()->Self{Self{
  #[cfg(windows)] query:None,
  #[cfg(windows)] last_init:None,
  ready:false,
 }}

 pub fn reset_baseline(&mut self){
  self.ready=false;
  #[cfg(windows)]
  if let Some(query)=self.query.as_ref(){unsafe{let _=PdhCollectQueryData(query._query.handle);}}
 }

 pub fn collect(&mut self)->Result<Sample<DiskIoValue>,String>{
  #[cfg(windows)]{
   if self.query.is_none(){
    if self.last_init.is_some_and(|at|at.elapsed()<Duration::from_secs(15)){
     return Err("磁盘性能计数器正在等待重试".into())
    }
    self.last_init=Some(Instant::now());
    match DiskIoQuery::open(){
     Ok(query)=>{self.query=Some(query);self.ready=false;}
     Err(error)=>return Err(error),
    }
   }
   let query=self.query.as_ref().ok_or("磁盘性能计数器不可用")?;
   let collected=unsafe{PdhCollectQueryData(query._query.handle)};
   if collected!=0{self.query=None;self.ready=false;return Err("磁盘性能采样失败".into())}
   if !self.ready{
    self.ready=true;
    return Ok(Sample::Warming);
   }
   let read=DiskIoQuery::read_value(query.read).map_err(|_|"磁盘读取速率暂不可用".to_string())?;
   let write=DiskIoQuery::read_value(query.write).map_err(|_|"磁盘写入速率暂不可用".to_string())?;
   let idle=DiskIoQuery::read_value(query.idle).unwrap_or(100.0);
   Ok(Sample::Ready(DiskIoValue{
    read_bps:read.max(0.0),
    write_bps:write.max(0.0),
    busy_pct:(100.0-idle).clamp(0.0,100.0) as f32,
   }))
  }
  #[cfg(not(windows))]
  {
   let _=self.ready;
   Err("当前平台不支持磁盘 IO 读取".into())
  }
 }
}

pub fn gpu_temperature_readings(gpus:&[crate::monitor::types::GpuInfo])->Vec<TemperatureValue>{
 gpus.iter().enumerate().filter_map(|(index,gpu)|{
  let temperature=gpu.temperature.filter(|value|value.is_finite()&&*value>0.0&&*value<150.0)?;
  Some(TemperatureValue{
   id:format!("gpu:{}:temp",gpu.id),
   kind:"gpu".into(),
   label:if gpus.len()>1{format!("{} {}",gpu.name,index+1)}else{gpu.name.clone()},
   hardware:gpu.name.clone(),
   temperature,
   source:gpu.source.clone(),
  })
 }).collect()
}
