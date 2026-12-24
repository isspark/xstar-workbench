import {ref,watch,onScopeDispose,type Ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen,type UnlistenFn} from '@tauri-apps/api/event'

export type SectionState='warming'|'ok'|'stale'|'unavailable'
export type Section<T>={state:SectionState;value?:T;updatedAt?:number;error?:string}
export type CpuValue={usagePct:number;perCore:number[]}
export type MemoryValue={total:number;used:number;available:number}
export type VolumeInfo={id:string;mount:string;label:string;fs:string;total:number;used:number;free:number;removable:boolean}
export type DiskIoValue={readBps:number;writeBps:number;busyPct:number}
export type NetAdapter={id:string;name:string;description:string;virtualAdapter:boolean;rxBps:number;txBps:number;linkMbps?:number}
export type NetworkValue={rxBps:number;txBps:number;adapters:NetAdapter[]}
export type GpuInfo={id:string;name:string;vendor:string;usagePct?:number;memoryUsed?:number;memoryTotal?:number;temperature?:number;source:string}
export type TemperatureValue={id:string;kind:string;label:string;hardware:string;temperature:number;source:string}
export type MonitorSnapshot={
 seq:number;ts:number;intervalMs:number
 cpu:Section<CpuValue>
 memory:Section<MemoryValue>
 disks:Section<VolumeInfo[]>
 diskIo:Section<DiskIoValue>
 network:Section<NetworkValue>
 gpus:Section<GpuInfo[]>
 temperatures:Section<TemperatureValue[]>
}
export type HistoryPoint={ts:number;v:number}
export type MonitorHistory=Record<string,HistoryPoint[]>
export type SubscribeResponse={subscriptionId:number;snapshot:MonitorSnapshot;history:MonitorHistory;intervalMs:number;historyWindowMs:number}
export type MonitorEvent={subscriptionId:number;snapshot:MonitorSnapshot}
export type SensorStatus={installed:boolean;running:boolean;pawnio?:boolean;path:string;version?:string;error?:string}
export type MonitorStatus='idle'|'connecting'|'live'|'error'
export type MonitorCardItemKey='cpu'|'memory'|'gpu'|'network'|'disk'|'temp_cpu'|'temp_gpu'|'temp_motherboard'|'temp_memory'|'temp_storage'
export type MonitorCardConfig=Record<MonitorCardItemKey,boolean>
export const MONITOR_CARD_DEFAULT:MonitorCardConfig={
 cpu:true,memory:true,gpu:true,network:true,disk:true,
 temp_cpu:true,temp_gpu:true,temp_motherboard:true,temp_memory:true,temp_storage:true,
}
export const MONITOR_CARD_DATA_ITEMS:{key:MonitorCardItemKey;label:string}[]=[
 {key:'cpu',label:'CPU'},{key:'memory',label:'内存'},{key:'gpu',label:'GPU'},{key:'network',label:'网络'},{key:'disk',label:'磁盘'},
]
export const MONITOR_CARD_TEMP_ITEMS:{key:MonitorCardItemKey;label:string}[]=[
 {key:'temp_cpu',label:'CPU 温度'},{key:'temp_gpu',label:'GPU 温度'},{key:'temp_motherboard',label:'主板温度'},{key:'temp_memory',label:'内存温度'},{key:'temp_storage',label:'硬盘温度'},
]

export function fmtPct(value?:number|null,digits=0){
 return value==null||!Number.isFinite(value)?'—':`${value.toFixed(digits)}%`
}
export function fmtBytes(value?:number|null,digits=1){
 if(value==null||!Number.isFinite(value))return '—'
 if(value<1024)return `${Math.round(value)} B`
 const units=['KB','MB','GB','TB']
 let v=value/1024,i=0
 while(v>=1024&&i<units.length-1){v/=1024;i++}
 return `${v.toFixed(digits)} ${units[i]}`
}
export function fmtRate(value?:number|null){
 if(value==null||!Number.isFinite(value))return '—'
 if(value<1024)return `${Math.round(value)} B/s`
 const units=['KB/s','MB/s','GB/s']
 let v=value/1024,i=0
 while(v>=1024&&i<units.length-1){v/=1024;i++}
 return `${v.toFixed(v>=100?0:1)} ${units[i]}`
}
export function fmtTemp(value?:number|null){
 return value==null||!Number.isFinite(value)?'—':`${Math.round(value)} °C`
}
export function fmtGb(value?:number|null){
 return value==null||!Number.isFinite(value)?'—':`${(value/1024**3).toFixed(1)} GB`
}
export function sectionErrorText(section:{state:SectionState;error?:string;updatedAt?:number}|undefined){
 if(!section)return ''
 if(section.state==='warming')return '采集中…'
 if(section.state==='unavailable')return section.error||'不可用'
 if(section.state==='stale')return `数据已过期${section.updatedAt?` · 最后更新 ${Math.max(0,Math.round((Date.now()-section.updatedAt)/1000))} 秒前`:''}`
 return section.error?`部分数据异常：${section.error}`:''
}
export function isStale(section:{state:SectionState}){
 return section.state==='stale'||section.state==='unavailable'
}
export const TEMP_KIND_LABELS:Record<string,string>={cpu:'CPU',gpu:'GPU',motherboard:'主板',memory:'内存',storage:'硬盘',other:'其他'}
export const TEMP_KIND_ORDER=['cpu','gpu','motherboard','memory','storage','other']

function pruneHistory(history:MonitorHistory,windowMs:number){
 const cutoff=Date.now()-windowMs-3000
 const next:MonitorHistory={}
 for(const [key,points] of Object.entries(history||{})){
  const kept=(points||[]).filter(point=>point.ts>=cutoff)
  if(kept.length)next[key]=kept
 }
 return next
}

export function useMonitor(options:{enabled:()=>boolean;interval:()=>number;onError?:(error:unknown)=>void}){
 const snapshot=ref<MonitorSnapshot|null>(null)
 const history=ref<MonitorHistory>({})
 const status=ref<MonitorStatus>('idle')
 const error=ref('')
 const pageVisible=ref(typeof document==='undefined'?true:document.visibilityState!=='hidden')
 let subscriptionId:number|undefined
 let unlisten:UnlistenFn|undefined
 let serial=0
 let lastSeq=-1

 function handleVisibility(){pageVisible.value=document.visibilityState!=='hidden'}
 if(typeof document!=='undefined')document.addEventListener('visibilitychange',handleVisibility)

 function appendPoint(key:string,ts:number,value:number|undefined|null){
  if(value==null||!Number.isFinite(value))return
  const row=history.value[key]??[]
  if(row.length&&row[row.length-1].ts===ts)return
  history.value[key]=[...row,{ts,v:value}]
 }

 function applySnapshot(next:MonitorSnapshot,force=false){
  if(!force&&next.seq<=lastSeq)return
  lastSeq=next.seq
  snapshot.value=next
  const ts=next.ts
  appendPoint('cpu',ts,next.cpu.state==='ok'?next.cpu.value?.usagePct:undefined)
  appendPoint('memory',ts,next.memory.state==='ok'&&next.memory.value&&next.memory.value.total>0?100*next.memory.value.used/next.memory.value.total:undefined)
  appendPoint('net:rx',ts,next.network.state==='ok'?next.network.value?.rxBps:undefined)
  appendPoint('net:tx',ts,next.network.state==='ok'?next.network.value?.txBps:undefined)
  appendPoint('disk:read',ts,next.diskIo.state==='ok'?next.diskIo.value?.readBps:undefined)
  appendPoint('disk:write',ts,next.diskIo.state==='ok'?next.diskIo.value?.writeBps:undefined)
  if(next.gpus.state==='ok'){
   for(const gpu of next.gpus.value??[])appendPoint(`gpu:${gpu.id}`,ts,gpu.usagePct)
  }
  // Keep only the configured two-minute window on the client as well.
  const cutoff=ts-120000-3000
  for(const [key,points] of Object.entries(history.value)){
   const kept=points.filter(point=>point.ts>=cutoff)
   if(kept.length)history.value[key]=kept
   else delete history.value[key]
  }
 }

 async function stop(){
  serial++
  const old=subscriptionId
  subscriptionId=undefined
  lastSeq=-1
  snapshot.value=null
  history.value={}
  status.value='idle'
  error.value=''
  if(old!=null){
   try{await invoke('monitor_unsubscribe',{subscriptionId:old})}catch{}
  }
 }

 async function start(){
  const my=++serial
  const old=subscriptionId
  subscriptionId=undefined
  lastSeq=-1
  status.value='connecting'
  error.value=''
  if(old!=null){
   try{await invoke('monitor_unsubscribe',{subscriptionId:old})}catch{}
   if(my!==serial)return
  }
  try{
   unlisten??=await listen<MonitorEvent>('monitor:snapshot',event=>{
    if(event.payload.subscriptionId!==subscriptionId)return
    applySnapshot(event.payload.snapshot)
   })
   const response=await invoke<SubscribeResponse>('monitor_subscribe',{interval:options.interval()})
   if(my!==serial){
    void invoke('monitor_unsubscribe',{subscriptionId:response.subscriptionId}).catch(()=>{})
    return
   }
   subscriptionId=response.subscriptionId
   lastSeq=-1
   history.value=pruneHistory(response.history??{},response.historyWindowMs||120000)
   applySnapshot(response.snapshot,true)
   status.value='live'
  }catch(e){
   if(my!==serial)return
   status.value='error'
   error.value=String(e)
   options.onError?.(e)
  }
 }

 watch([()=>options.enabled(),()=>options.interval(),pageVisible],([enabled])=>{
  if(enabled)void start()
  else void stop()
 },{immediate:true})

 onScopeDispose(()=>{
  if(typeof document!=='undefined')document.removeEventListener('visibilitychange',handleVisibility)
  void stop()
  if(unlisten){unlisten();unlisten=undefined}
 })

 return {snapshot,history,status,error}
}
