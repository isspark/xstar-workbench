use crate::monitor::types::{CpuValue,MemoryValue,Sample};
use sysinfo::{CpuRefreshKind,MemoryRefreshKind,RefreshKind,System};

/// CPU and physical memory share one sysinfo instance (as required by MON-01).
/// CPU usage is a delta between two refreshes; the first tick only primes it.
pub struct CpuMemoryCollector{
 sys:System,
 cpu_ready:bool,
}

impl CpuMemoryCollector{
 pub fn new()->Self{
  let sys=System::new_with_specifics(RefreshKind::nothing().with_cpu(CpuRefreshKind::everything()).with_memory(MemoryRefreshKind::everything()));
  Self{sys,cpu_ready:false}
 }

 pub fn reset_baseline(&mut self){self.cpu_ready=false;}

 pub fn collect(&mut self)->(Result<Sample<CpuValue>,String>,Result<Sample<MemoryValue>,String>){
  self.sys.refresh_cpu_usage();
  self.sys.refresh_memory();
  let total=self.sys.total_memory();
  let available=self.sys.available_memory();
  let memory=if total==0{
   Err("内存信息暂不可用".into())
  }else{
   Ok(Sample::Ready(MemoryValue{total,used:total.saturating_sub(available),available}))
  };
  let cpu=if !self.cpu_ready{
   self.cpu_ready=true;
   Ok(Sample::Warming)
  }else{
   let usage=self.sys.global_cpu_usage();
   let per_core=self.sys.cpus().iter().map(|cpu|cpu.cpu_usage().clamp(0.0,100.0)).collect();
   if usage.is_finite(){
    Ok(Sample::Ready(CpuValue{usage_pct:usage.clamp(0.0,100.0),per_core}))
   }else{
    Err("CPU 使用率读取失败".into())
   }
  };
  (cpu,memory)
 }
}
