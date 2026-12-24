use crate::monitor::types::{GpuInfo,Sample};
use std::collections::HashMap;
use std::ffi::{c_char,c_void};
use std::time::{Duration,Instant};

#[repr(C)]
#[derive(Clone,Copy)]
struct NvmlUtilization{gpu:u32,memory:u32}
#[repr(C)]
#[derive(Clone,Copy)]
struct NvmlMemory{total:u64,free:u64,used:u64}

type NvmlInit=unsafe extern "system" fn()->i32;
type NvmlShutdown=unsafe extern "system" fn()->i32;
type NvmlCount=unsafe extern "system" fn(*mut u32)->i32;
type NvmlHandle=unsafe extern "system" fn(u32,*mut *mut c_void)->i32;
type NvmlGetName=unsafe extern "system" fn(*mut c_void,*mut c_char,u32)->i32;
type NvmlGetUuid=unsafe extern "system" fn(*mut c_void,*mut c_char,u32)->i32;
type NvmlGetUtil=unsafe extern "system" fn(*mut c_void,*mut NvmlUtilization)->i32;
type NvmlGetMemory=unsafe extern "system" fn(*mut c_void,*mut NvmlMemory)->i32;
type NvmlGetTemp=unsafe extern "system" fn(*mut c_void,u32,*mut u32)->i32;

struct Nvml{
 _lib:libloading::Library,
 shutdown:NvmlShutdown,
 count:NvmlCount,
 handle:NvmlHandle,
 name:NvmlGetName,
 uuid:NvmlGetUuid,
 utilization:NvmlGetUtil,
 memory:NvmlGetMemory,
 temperature:NvmlGetTemp,
}

unsafe impl Send for Nvml{}

impl Nvml{
 fn open()->Result<Self,String>{
  let paths=[
   "nvml.dll".to_string(),
   r"C:\Windows\System32\nvml.dll".to_string(),
   r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll".to_string(),
  ];
  let mut library=None;
  for path in paths{
   if let Ok(lib)=unsafe{libloading::Library::new(&path)}{
    library=Some(lib);break
   }
  }
  let lib=library.ok_or_else(||"未找到 NVML".to_string())?;
  unsafe{
   let init:*const ()=*lib.get(b"nvmlInit_v2\0").map_err(|_|"NVML 缺少初始化接口")?;
   let shutdown:*const ()=*lib.get(b"nvmlShutdown\0").map_err(|_|"NVML 缺少关闭接口")?;
   let count:*const ()=*lib.get(b"nvmlDeviceGetCount_v2\0").map_err(|_|"NVML 缺少设备枚举接口")?;
   let handle:*const ()=*lib.get(b"nvmlDeviceGetHandleByIndex_v2\0").map_err(|_|"NVML 缺少设备句柄接口")?;
   let name:*const ()=*lib.get(b"nvmlDeviceGetName\0").map_err(|_|"NVML 缺少名称接口")?;
   let uuid:*const ()=*lib.get(b"nvmlDeviceGetUUID\0").map_err(|_|"NVML 缺少 UUID 接口")?;
   let utilization:*const ()=*lib.get(b"nvmlDeviceGetUtilizationRates\0").map_err(|_|"NVML 缺少使用率接口")?;
   let memory:*const ()=*lib.get(b"nvmlDeviceGetMemoryInfo\0").map_err(|_|"NVML 缺少显存接口")?;
   let temperature:*const ()=*lib.get(b"nvmlDeviceGetTemperature\0").map_err(|_|"NVML 缺少温度接口")?;
   let init:NvmlInit=std::mem::transmute(init);
   let shutdown:NvmlShutdown=std::mem::transmute(shutdown);
   let count:NvmlCount=std::mem::transmute(count);
   let handle:NvmlHandle=std::mem::transmute(handle);
   let name:NvmlGetName=std::mem::transmute(name);
   let uuid:NvmlGetUuid=std::mem::transmute(uuid);
   let utilization:NvmlGetUtil=std::mem::transmute(utilization);
   let memory:NvmlGetMemory=std::mem::transmute(memory);
   let temperature:NvmlGetTemp=std::mem::transmute(temperature);
   if init()!=0{return Err("NVML 初始化失败".into())}
   Ok(Self{_lib:lib,shutdown,count,handle,name,uuid,utilization,memory,temperature})
  }
 }

 fn devices(&self)->Result<Vec<GpuInfo>,String>{
  let mut count=0u32;
  if unsafe{(self.count)(&mut count)}!=0{return Err("NVML 设备枚举失败".into())}
  let mut gpus=Vec::new();
  for index in 0..count{
   let mut device:*mut c_void=std::ptr::null_mut();
   if unsafe{(self.handle)(index,&mut device)}!=0||device.is_null(){continue}
   let mut name_buf=[0i8;96];
   let name=if unsafe{(self.name)(device,name_buf.as_mut_ptr() as *mut c_char,name_buf.len() as u32)}==0{
    c_string(&name_buf)
   }else{format!("NVIDIA GPU {}",index+1)};
   let mut uuid_buf=[0i8;96];
   let uuid=if unsafe{(self.uuid)(device,uuid_buf.as_mut_ptr() as *mut c_char,uuid_buf.len() as u32)}==0{
    c_string(&uuid_buf)
   }else{String::new()};
   let mut util=NvmlUtilization{gpu:0,memory:0};
   let usage=if unsafe{(self.utilization)(device,&mut util)}==0{Some(util.gpu.clamp(0,100) as f32)}else{None};
   let mut memory=NvmlMemory{total:0,free:0,used:0};
   let (memory_used,memory_total)=if unsafe{(self.memory)(device,&mut memory)}==0&&memory.total>0{
    (Some(memory.used),Some(memory.total))
   }else{(None,None)};
   let mut temp=0u32;
   let temperature=if unsafe{(self.temperature)(device,0,&mut temp)}==0&&temp>0&&temp<150{Some(temp as f32)}else{None};
   gpus.push(GpuInfo{
    id:if uuid.is_empty(){format!("nvml:{index}")}else{format!("nvml:{uuid}")},
    name,
    vendor:"NVIDIA".into(),
    usage_pct:usage,
    memory_used,
    memory_total,
    temperature,
    source:"nvml".into(),
   });
  }
  Ok(gpus)
 }
}

impl Drop for Nvml{
 fn drop(&mut self){unsafe{let _=(self.shutdown)();}}
}

fn c_string(buf:&[i8])->String{
 let bytes:Vec<u8>=buf.iter().take_while(|&&c|c!=0).map(|&c|c as u8).collect();
 String::from_utf8_lossy(&bytes).trim().to_string()
}

// ---------------------------------------------------------------------------
// PDH fallback: all vendors, per-adapter aggregation via LUID.
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod pdh{
 use super::*;
 use windows::core::PCWSTR;
 use windows::Win32::Foundation::LUID;
 use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1,IDXGIFactory1};
 use windows::Win32::System::Performance::{PdhAddEnglishCounterW,PdhCloseQuery,PdhCollectQueryData,PdhGetFormattedCounterArrayW,PdhOpenQueryW,PDH_CSTATUS_NEW_DATA,PDH_CSTATUS_VALID_DATA,PDH_FMT_COUNTERVALUE_ITEM_W,PDH_FMT_DOUBLE,PDH_HCOUNTER,PDH_HQUERY,PDH_MORE_DATA};

 struct Query{handle:PDH_HQUERY}
 impl Drop for Query{fn drop(&mut self){unsafe{let _=PdhCloseQuery(self.handle);}}}
 unsafe impl Send for Query{}

 pub struct AdapterInfo{name:String,vendor:String,memory_total:u64}

 pub struct GpuPdh{
 query:Option<Query>,
 engine:Option<PDH_HCOUNTER>,
 memory_usage:Option<PDH_HCOUNTER>,
 memory_limit:Option<PDH_HCOUNTER>,
 ready:bool,
 last_init:Option<Instant>,
 adapter_cache:HashMap<u64,AdapterInfo>,
 adapter_cache_at:Option<Instant>,
 retry_at:Option<Instant>,
 }

 impl GpuPdh{
  pub fn new()->Self{Self{
   query:None,engine:None,memory_usage:None,memory_limit:None,ready:false,
   last_init:None,adapter_cache:HashMap::new(),adapter_cache_at:None,retry_at:None,
  }}

  pub fn reset_baseline(&mut self){
   self.ready=false;
   if let Some(query)=self.query.as_ref(){unsafe{let _=PdhCollectQueryData(query.handle);}}
  }

  pub fn collect(&mut self)->Result<Sample<Vec<GpuInfo>>,String>{
   if self.retry_at.is_some_and(|at|Instant::now()<at){return Err("GPU 性能计数器等待重试".into())}
   if self.query.is_none(){self.open()?;}
   self.refresh_adapter_names();
   let query=self.query.as_ref().ok_or("GPU 性能计数器不可用")?;
   if unsafe{PdhCollectQueryData(query.handle)}!=0{self.query=None;self.ready=false;self.retry_at=Some(Instant::now()+Duration::from_secs(5));return Err("GPU 性能采样失败".into())}
   if !self.ready{self.ready=true;return Ok(Sample::Warming)}
   let engines=read_array(self.engine.ok_or("缺少 GPU 引擎计数器")?)?;
   let usage_arrays=read_array_optional(self.memory_usage);
   let limit_arrays=read_array_optional(self.memory_limit);

   let mut engine_by_luid:HashMap<u64,HashMap<String,f64>>=HashMap::new();
   for (name,value) in engines{
    let Some(luid)=parse_luid(&name) else {continue};
    let engine=engine_type(&name);
    let entry=engine_by_luid.entry(luid).or_default();
    let current=entry.entry(engine).or_insert(0.0);
    *current+=value.max(0.0);
   }

   let mut memory_used=HashMap::new();
   for (name,value) in usage_arrays.unwrap_or_default(){
    if let Some(luid)=parse_luid(&name){memory_used.insert(luid,value.max(0.0) as u64);}
   }
   let mut memory_total=HashMap::new();
   for (name,value) in limit_arrays.unwrap_or_default(){
    if let Some(luid)=parse_luid(&name){memory_total.insert(luid,value.max(0.0) as u64);}
   }

   let mut adapters:Vec<GpuInfo>=engine_by_luid.into_iter().map(|(luid,engines)|{
    let usage=engines.values().copied().fold(0.0f64,f64::max).clamp(0.0,100.0) as f32;
    let info=self.adapter_cache.get(&luid);
    let name=info.map(|a|a.name.clone()).unwrap_or_else(||format!("GPU {:08X}",(luid&0xffff_ffff) as u32));
    let vendor=info.map(|a|a.vendor.clone()).unwrap_or_else(||"Other".into());
    let used=memory_used.get(&luid).copied();
    let total=memory_total.get(&luid).copied().filter(|total|*total>0).or_else(||{
     let dxgi_total=info.map(|a|a.memory_total).unwrap_or(0);
     if dxgi_total>0&&used.is_none_or(|value|value<=dxgi_total){Some(dxgi_total)}else{None}
    });
    GpuInfo{
     id:format!("pdh:luid:{luid:016x}"),
     name,
     vendor,
     usage_pct:Some(usage),
     memory_used:used,
     memory_total:total,
     temperature:None,
     source:"pdh".into(),
    }
   }).collect();

   // When DXGI names are available, hide software/basic-render adapters that
   // are not physical GPUs (their LUID won't be in the cache).
   if !self.adapter_cache.is_empty(){
    adapters.retain(|gpu|{
     let luid=parse_hex_luid_from_id(&gpu.id);
     luid.is_none_or(|key|self.adapter_cache.contains_key(&key))
    });
   }
   adapters.sort_by(|a,b|a.name.cmp(&b.name));
   if adapters.is_empty(){Err("未检测到支持监控的 GPU".into())}else{Ok(Sample::Ready(adapters))}
  }

  fn open(&mut self)->Result<(),String>{
   if self.last_init.is_some_and(|at|at.elapsed()<Duration::from_secs(15)){
    return Err("GPU 性能计数器等待重试".into())
   }
   self.last_init=Some(Instant::now());
   let mut handle=PDH_HQUERY::default();
   if unsafe{PdhOpenQueryW(PCWSTR::null(),0,&mut handle)}!=0{return Err("无法打开 GPU 性能查询".into())}
   let query=Query{handle};
   let add=|path:&str|->Option<PDH_HCOUNTER>{
    let wide:Vec<u16>=path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut counter=PDH_HCOUNTER::default();
    let status=unsafe{PdhAddEnglishCounterW(query.handle,PCWSTR(wide.as_ptr()),0,&mut counter)};
    if status==0{Some(counter)}else{None}
   };
   let engine=add(r"\GPU Engine(*)\Utilization Percentage");
   let Some(engine)=engine else {
    self.retry_at=Some(Instant::now()+Duration::from_secs(15));
    return Err("系统不支持 GPU 引擎性能计数器".into())
   };
   self.engine=Some(engine);
   self.memory_usage=add(r"\GPU Adapter Memory(*)\Dedicated Usage");
   self.memory_limit=add(r"\GPU Adapter Memory(*)\Dedicated Limit");
   self.query=Some(query);
   self.ready=false;
   Ok(())
  }

  fn refresh_adapter_names(&mut self){
   if self.adapter_cache_at.is_some_and(|at|at.elapsed()<Duration::from_secs(60)){return}
   self.adapter_cache_at=Some(Instant::now());
   match dxgi_adapters(){
    Ok(map)=>{self.adapter_cache=map;}
    Err(_)=>{}
   }
  }
 }

 fn parse_hex_luid_from_id(id:&str)->Option<u64>{
  let hex=id.strip_prefix("pdh:luid:")?;
  u64::from_str_radix(hex,16).ok()
 }

 fn parse_luid(name:&str)->Option<u64>{
  let index=name.find("luid_")?;
  let rest=&name[index+5..];
  let mut parts=rest.split('_');
  let high=parts.next()?.strip_prefix("0x")?;
  let low=parts.next()?.strip_prefix("0x")?;
  let high=u32::from_str_radix(high,16).ok()?;
  let low=u32::from_str_radix(low,16).ok()?;
  Some(((high as u64)<<32)|low as u64)
 }

 fn engine_type(name:&str)->String{
  name.find("engtype_").map(|index|{
   let value=&name[index+8..];
   let end=value.find('_').unwrap_or(value.len());
   value[..end].to_string()
  }).unwrap_or_else(||"Other".into())
 }

 fn dxgi_adapters()->Result<HashMap<u64,AdapterInfo>,String>{
  unsafe{
   let factory:IDXGIFactory1=CreateDXGIFactory1().map_err(|_|"DXGI 初始化失败".to_string())?;
   let mut map=HashMap::new();
   let mut index=0u32;
   loop{
    let Ok(adapter)=factory.EnumAdapters1(index) else {break};
    index+=1;
    let Ok(desc)=adapter.GetDesc1() else {continue};
    if desc.Flags&2!=0{continue} // DXGI_ADAPTER_FLAG_SOFTWARE
    let len=desc.Description.iter().position(|&c|c==0).unwrap_or(desc.Description.len());
    let name=String::from_utf16_lossy(&desc.Description[..len]).trim().to_string();
    if name.is_empty(){continue}
    let vendor=match desc.VendorId{
     0x10de=>"NVIDIA",
     0x1002|0x1022=>"AMD",
     0x8086=>"Intel",
     _=>"Other",
    }.to_string();
    let luid:LUID=desc.AdapterLuid;
    let key=((luid.HighPart as u32 as u64)<<32)|(luid.LowPart as u64);
    map.insert(key,AdapterInfo{name,vendor,memory_total:desc.DedicatedVideoMemory as u64});
   }
   if map.is_empty(){Err("未枚举到 DXGI 适配器".into())}else{Ok(map)}
  }
 }

 fn read_array(counter:PDH_HCOUNTER)->Result<Vec<(String,f64)>,String>{
  read_array_inner(counter).map_err(|_|"GPU 性能计数器读取失败".to_string())
 }

 fn read_array_optional(counter:Option<PDH_HCOUNTER>)->Option<Vec<(String,f64)>>{
  let counter=counter?;
  read_array_inner(counter).ok()
 }

 fn read_array_inner(counter:PDH_HCOUNTER)->Result<Vec<(String,f64)>,u32>{
  let mut size=0u32;
  let mut count=0u32;
  let status=unsafe{PdhGetFormattedCounterArrayW(counter,PDH_FMT_DOUBLE,&mut size,&mut count,None)};
  if status!=PDH_MORE_DATA||size==0||count==0{return Err(status)}
  let mut buffer=vec![0u64;(size as usize+7)/8];
  let status=unsafe{PdhGetFormattedCounterArrayW(counter,PDH_FMT_DOUBLE,&mut size,&mut count,Some(buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W))};
  if status!=0{return Err(status)}
  let items=unsafe{std::slice::from_raw_parts(buffer.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W,count as usize)};
  let mut rows=Vec::with_capacity(items.len());
  for item in items{
   let status=item.FmtValue.CStatus;
   if status!=PDH_CSTATUS_VALID_DATA&&status!=PDH_CSTATUS_NEW_DATA{continue}
   let value=unsafe{item.FmtValue.Anonymous.doubleValue};
   if !value.is_finite(){continue}
   let name=unsafe{item.szName.to_string()}.unwrap_or_default();
   if name.is_empty(){continue}
   rows.push((name,value));
  }
  Ok(rows)
 }
}

pub struct GpuCollector{
 nvml:Option<Nvml>,
 nvml_retry_at:Option<Instant>,
 #[cfg(windows)] pdh:pdh::GpuPdh,
}

impl GpuCollector{
 pub fn new()->Self{Self{
  nvml:None,nvml_retry_at:None,
  #[cfg(windows)] pdh:pdh::GpuPdh::new(),
 }}

 pub fn reset_baseline(&mut self){
  // NVML has no delta state; PDH rate counters need a fresh baseline.
  #[cfg(windows)] self.pdh.reset_baseline();
 }

 pub fn collect(&mut self)->Result<Sample<Vec<GpuInfo>>,String>{
  let nvml_gpus=self.collect_nvml();
  #[cfg(windows)]{
   let pdh_result=self.pdh.collect();
   match (&nvml_gpus,&pdh_result){
    (Ok(nvml),Ok(Sample::Ready(pdh)))=>{
     let mut combined=nvml.clone();
     for gpu in pdh{
      if nvml.is_empty()||!gpu.name.to_ascii_lowercase().contains("nvidia"){combined.push(gpu.clone());}
     }
     return Ok(Sample::Ready(combined))
    }
    (Ok(nvml),Ok(Sample::Warming))=>{
     if nvml.is_empty(){return Ok(Sample::Warming)}
     return Ok(Sample::Ready(nvml.clone()))
    }
    (Ok(nvml),Err(error))=>{
     if nvml.is_empty(){return Err(error.clone())}
     return Ok(Sample::Ready(nvml.clone()))
    }
    (Err(_error),Ok(Sample::Ready(pdh)))=>return Ok(Sample::Ready(pdh.clone())),
    (Err(_),Ok(Sample::Warming))=>return Ok(Sample::Warming),
    (Err(nvml_error),Err(pdh_error))=>{
     return Err(format!("GPU 不可用：{nvml_error}；{pdh_error}"))
    }
   }
  }
  #[cfg(not(windows))]
  {
   match nvml_gpus{
    Ok(list) if !list.is_empty()=>Ok(Sample::Ready(list)),
    _=>Err("当前平台不支持 GPU 监控".into()),
   }
  }
 }

 fn collect_nvml(&mut self)->Result<Vec<GpuInfo>,String>{
  if self.nvml.is_none(){
   if self.nvml_retry_at.is_some_and(|at|Instant::now()<at){return Err("NVML 暂不可用".into())}
   match Nvml::open(){
    Ok(nvml)=>{self.nvml=Some(nvml);self.nvml_retry_at=None;}
    Err(error)=>{self.nvml_retry_at=Some(Instant::now()+Duration::from_secs(30));return Err(error)}
   }
  }
  let result=self.nvml.as_ref().map(|nvml|nvml.devices());
  match result{
   Some(Ok(list))=>Ok(list),
   Some(Err(error))=>{
    self.nvml=None;
    self.nvml_retry_at=Some(Instant::now()+Duration::from_secs(5));
    Err(error)
   }
   None=>Err("NVML 不可用".into()),
  }
 }
}
