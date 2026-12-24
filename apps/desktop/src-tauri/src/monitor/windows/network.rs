use crate::monitor::types::{NetAdapter,NetworkValue,Sample};
use std::time::Instant;

/// Convert the freshly collected network counters to rates.
#[cfg(windows)]
#[derive(Clone)]
struct InterfaceSample{
 index:u32,
 name:String,
 description:String,
 virtual_adapter:bool,
 rx:u64,
 tx:u64,
 receive_link:u64,
 send_link:u64,
}

#[cfg(windows)]
fn enumerate_interfaces()->Result<Vec<InterfaceSample>,String>{
 use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable,GetIfTable2,MIB_IF_TABLE2};
 use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
 let mut table:*mut MIB_IF_TABLE2=std::ptr::null_mut();
 let status=unsafe{GetIfTable2(&mut table)};
 if status.0!=0||table.is_null(){return Err("无法枚举网络接口".into())}
 let mut rows=Vec::new();
 unsafe{
  let count=(*table).NumEntries as usize;
  let entries=std::slice::from_raw_parts((*table).Table.as_ptr(),count);
  for row in entries{
   if row.OperStatus!=IfOperStatusUp{continue}
   // IF_TYPE_SOFTWARE_LOOPBACK = 24, IF_TYPE_TUNNEL = 131
   if row.Type==24||row.Type==131{continue}
   let alias=wide_string(&row.Alias);
   let description=wide_string(&row.Description);
   if alias.is_empty()&&description.is_empty(){continue}
   let lower=format!("{alias} {description}").to_ascii_lowercase();
   // GetIfTable2 also lists NDIS filter layers and WAN miniport pseudo
   // interfaces. They duplicate the physical adapter counters and would both
   // clutter the UI and multiply the aggregate throughput.
   let pseudo=["lightweight filter","filter driver","packet scheduler","wan miniport","pseudo-interface","teredo","isatap","kernel debug","-wfp","wfplwfilter","native wifi filter","virtual wifi filter"];
   if pseudo.iter().any(|keyword|lower.contains(keyword)){continue}
   let is_virtual=["virtual","hyper-v","vmware","vethernet","wintun","tap-windows","openvpn","wireguard","loopback","vpn","zerotier","tailscale","npcap","wi-fi direct","bluetooth"]
    .iter().any(|keyword|lower.contains(keyword));
   rows.push(InterfaceSample{
    index:row.InterfaceIndex,
    name:if alias.is_empty(){description.clone()}else{alias},
    description,
    virtual_adapter:is_virtual,
    rx:row.InOctets,
    tx:row.OutOctets,
    receive_link:row.ReceiveLinkSpeed,
    send_link:row.TransmitLinkSpeed,
   });
  }
 }
 unsafe{FreeMibTable(table as *const _)};
 Ok(rows)
}

#[cfg(windows)]
fn wide_string(buf:&[u16])->String{
 let len=buf.iter().position(|&c|c==0).unwrap_or(buf.len());
 String::from_utf16_lossy(&buf[..len]).trim().to_string()
}

pub struct NetworkCollector{
 #[cfg(windows)]
 previous:Option<(Instant,Vec<InterfaceSample>)>,
 #[cfg(windows)]
 next_retry:Option<Instant>,
}

impl NetworkCollector{
 pub fn new()->Self{Self{
  #[cfg(windows)] previous:None,
  #[cfg(windows)] next_retry:None,
 }}

 pub fn reset_baseline(&mut self){
  #[cfg(windows)]
  {self.previous=None;}
 }

 pub fn collect(&mut self)->Result<Sample<NetworkValue>,String>{
  #[cfg(windows)]{
   if self.next_retry.is_some_and(|at|Instant::now()<at){return Err("网络接口枚举暂时不可用".into())}
   let current=match enumerate_interfaces(){
    Ok(rows)=>rows,
    Err(error)=>{
     self.next_retry=Some(Instant::now()+std::time::Duration::from_secs(5));
     return Err(error)
    }
   };
   let now=Instant::now();
   let Some((previous_at,previous))=self.previous.replace((now,current.clone())) else {
    return Ok(Sample::Warming)
   };
   let elapsed=now.duration_since(previous_at).as_secs_f64();
   if elapsed<=0.0{return Ok(Sample::Warming)}
   let mut adapters=Vec::with_capacity(current.len());
   let mut physical_rx=0.0f64;
   let mut physical_tx=0.0f64;
   let mut all_rx=0.0f64;
   let mut all_tx=0.0f64;
   for item in &current{
    let previous_row=previous.iter().find(|row|row.index==item.index);
    let (rx,tx)=if let Some(old)=previous_row{
     let rx=rate(item.rx,old.rx,elapsed);
     let tx=rate(item.tx,old.tx,elapsed);
     (rx,tx)
    }else{(0.0,0.0)};
    all_rx+=rx;all_tx+=tx;
    if !item.virtual_adapter{physical_rx+=rx;physical_tx+=tx}
    let link_bps=item.receive_link.max(item.send_link);
    adapters.push(NetAdapter{
     id:format!("ifindex:{}",item.index),
     name:item.name.clone(),
     description:item.description.clone(),
     virtual_adapter:item.virtual_adapter,
     rx_bps:rx,
     tx_bps:tx,
     link_mbps:if link_bps>0{Some(link_bps/1_000_000)}else{None},
    });
   }
   adapters.sort_by(|a,b|{
    let total=|row:&NetAdapter|row.rx_bps+row.tx_bps;
    total(b).partial_cmp(&total(a)).unwrap_or(std::cmp::Ordering::Equal)
   });
   // Avoid double-counting VPN/virtual adapters when a physical adapter exists;
   // if the machine only has virtual links, still surface their traffic.
   let has_physical=current.iter().any(|item|!item.virtual_adapter);
   let (rx_bps,tx_bps)=if has_physical{(physical_rx,physical_tx)}else{(all_rx,all_tx)};
   Ok(Sample::Ready(NetworkValue{
    rx_bps:rx_bps.max(0.0),
    tx_bps:tx_bps.max(0.0),
    adapters,
   }))
  }
  #[cfg(not(windows))]
  {Err("当前平台不支持网络读取".into())}
 }
}

#[cfg(windows)]
fn rate(current:u64,previous:u64,elapsed:f64)->f64{
 if current>=previous{((current-previous) as f64/elapsed).max(0.0)}else{0.0}
}
