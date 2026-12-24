use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const HISTORY_WINDOW_MS:u64=120_000;

#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq,Default)]
#[serde(rename_all="lowercase")]
pub enum SectionState{
 #[default]
 Warming,
 Ok,
 Stale,
 Unavailable,
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct Section<T>{
 pub state:SectionState,
 #[serde(skip_serializing_if="Option::is_none")] pub value:Option<T>,
 #[serde(skip_serializing_if="Option::is_none")] pub updated_at:Option<u64>,
 #[serde(skip_serializing_if="Option::is_none")] pub error:Option<String>,
}

impl<T> Section<T>{
 pub fn warming()->Self{Self{state:SectionState::Warming,value:None,updated_at:None,error:None}}
}

impl<T:Clone> Section<T>{
 /// Apply a collection result. Missing/failed updates keep the last good value
 /// for a short grace period, then become stale instead of pretending fresh.
 pub fn apply(&mut self,result:Result<Sample<T>,String>,now:u64,interval_ms:u64){
  match result{
   Ok(Sample::Warming)=>{
    self.state=SectionState::Warming;
    self.value=None;
    self.updated_at=None;
    self.error=None;
   }
   Ok(Sample::Ready(value))=>{
    self.state=SectionState::Ok;
    self.value=Some(value);
    self.updated_at=Some(now);
    self.error=None;
   }
   Err(error)=>{
    self.error=Some(error);
    let grace=interval_ms.saturating_mul(3).max(3000);
    let fresh=self.updated_at.is_some_and(|at|now.saturating_sub(at)<=grace);
    if self.value.is_none(){
     self.state=SectionState::Unavailable;
    }else if fresh{
     // Keep the previous good value for brief hiccups; the error field still
     // lets the UI show a non-blocking warning if wanted.
     self.state=SectionState::Ok;
    }else{
     self.state=SectionState::Stale;
    }
   }
  }
 }
}

#[derive(Clone,Debug)]
pub enum Sample<T>{Warming,Ready(T)}

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
#[serde(rename_all="camelCase")]
pub struct CpuValue{pub usage_pct:f32,pub per_core:Vec<f32>}

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
#[serde(rename_all="camelCase")]
pub struct MemoryValue{pub total:u64,pub used:u64,pub available:u64}

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
#[serde(rename_all="camelCase")]
pub struct VolumeInfo{
 pub id:String,
 pub mount:String,
 #[serde(default)] pub label:String,
 #[serde(default)] pub fs:String,
 pub total:u64,
 pub used:u64,
 pub free:u64,
 #[serde(default)] pub removable:bool,
}

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
#[serde(rename_all="camelCase")]
pub struct DiskIoValue{pub read_bps:f64,pub write_bps:f64,pub busy_pct:f32}

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
#[serde(rename_all="camelCase")]
pub struct NetAdapter{
 pub id:String,
 pub name:String,
 #[serde(default)] pub description:String,
 #[serde(default)] pub virtual_adapter:bool,
 pub rx_bps:f64,
 pub tx_bps:f64,
 #[serde(skip_serializing_if="Option::is_none")] pub link_mbps:Option<u64>,
}

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
#[serde(rename_all="camelCase")]
pub struct NetworkValue{pub rx_bps:f64,pub tx_bps:f64,pub adapters:Vec<NetAdapter>}

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
#[serde(rename_all="camelCase")]
pub struct GpuInfo{
 pub id:String,
 pub name:String,
 #[serde(default)] pub vendor:String,
 #[serde(skip_serializing_if="Option::is_none")] pub usage_pct:Option<f32>,
 #[serde(skip_serializing_if="Option::is_none")] pub memory_used:Option<u64>,
 #[serde(skip_serializing_if="Option::is_none")] pub memory_total:Option<u64>,
 #[serde(skip_serializing_if="Option::is_none")] pub temperature:Option<f32>,
 pub source:String,
}

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
#[serde(rename_all="camelCase")]
pub struct TemperatureValue{
 pub id:String,
 pub kind:String,
 pub label:String,
 #[serde(default)] pub hardware:String,
 pub temperature:f32,
 pub source:String,
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct MonitorSnapshot{
 pub seq:u64,
 pub ts:u64,
 pub interval_ms:u64,
 pub cpu:Section<CpuValue>,
 pub memory:Section<MemoryValue>,
 pub disks:Section<Vec<VolumeInfo>>,
 pub disk_io:Section<DiskIoValue>,
 pub network:Section<NetworkValue>,
 pub gpus:Section<Vec<GpuInfo>>,
 pub temperatures:Section<Vec<TemperatureValue>>,
}

impl MonitorSnapshot{
 pub fn empty(interval_ms:u64)->Self{
  Self{
   seq:0,
   ts:now_ms(),
   interval_ms,
   cpu:Section::warming(),
   memory:Section::warming(),
   disks:Section::warming(),
   disk_io:Section::warming(),
   network:Section::warming(),
   gpus:Section::warming(),
   temperatures:Section::warming(),
  }
 }
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct HistoryPoint{pub ts:u64,pub v:f64}

pub type MonitorHistory=HashMap<String,Vec<HistoryPoint>>;

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct SubscribeResponse{
 pub subscription_id:u64,
 pub snapshot:MonitorSnapshot,
 pub history:MonitorHistory,
 pub interval_ms:u64,
 pub history_window_ms:u64,
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct MonitorEvent{
 pub subscription_id:u64,
 pub snapshot:MonitorSnapshot,
}

#[derive(Clone,Debug,Serialize,Deserialize,Default)]
#[serde(rename_all="camelCase")]
pub struct SensorStatus{
 pub installed:bool,
 pub running:bool,
 pub pawnio:bool,
 pub path:String,
 #[serde(skip_serializing_if="Option::is_none")] pub version:Option<String>,
 #[serde(skip_serializing_if="Option::is_none")] pub error:Option<String>,
}

pub fn now_ms()->u64{
 use std::time::{SystemTime,UNIX_EPOCH};
 SystemTime::now().duration_since(UNIX_EPOCH).map(|d|d.as_millis() as u64).unwrap_or(0)
}

#[cfg(test)]
mod tests{
 use super::*;

 #[test]
 fn section_state_lifecycle(){
  let mut section:Section<u32>=Section::warming();
  assert_eq!(section.state,SectionState::Warming);
  section.apply(Err("no sensor".into()),1000,1000);
  assert_eq!(section.state,SectionState::Unavailable);
  assert!(section.value.is_none());
  section.apply(Ok(Sample::Ready(42)),2000,1000);
  assert_eq!(section.state,SectionState::Ok);
  assert_eq!(section.value,Some(42));
  assert_eq!(section.updated_at,Some(2000));
  // A single failed cycle inside the grace window keeps the last good value.
  section.apply(Err("temporary".into()),3000,1000);
  assert_eq!(section.state,SectionState::Ok);
  assert_eq!(section.value,Some(42));
  // Three missed cycles turn the same value into an explicit stale section.
  section.apply(Err("temporary".into()),7000,1000);
  assert_eq!(section.state,SectionState::Stale);
  assert_eq!(section.value,Some(42));
  section.apply(Ok(Sample::Warming),8000,1000);
  assert_eq!(section.state,SectionState::Warming);
  assert!(section.value.is_none());
 }
}
