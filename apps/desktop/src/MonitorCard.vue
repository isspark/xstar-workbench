<script setup lang="ts">
import {computed} from 'vue'
import MonitorChart from './MonitorChart.vue'
import {fmtBytes,fmtGb,fmtPct,fmtRate,fmtTemp,MONITOR_CARD_DEFAULT,type MonitorCardConfig,type MonitorCardItemKey,type MonitorHistory,type MonitorSnapshot} from './monitor'

const props=defineProps<{snapshot:MonitorSnapshot|null;history:MonitorHistory;config?:MonitorCardConfig}>()
const shown=(key:MonitorCardItemKey)=>props.config?.[key]??MONITOR_CARD_DEFAULT[key]
const dataTileCount=computed(()=>['cpu','memory','gpu','network'].filter(key=>shown(key as MonitorCardItemKey)).length)

const cpu=computed(()=>props.snapshot?.cpu)
const memory=computed(()=>props.snapshot?.memory)
const network=computed(()=>props.snapshot?.network)
const diskIo=computed(()=>props.snapshot?.diskIo)
const gpus=computed(()=>props.snapshot?.gpus.state==='ok'?props.snapshot.gpus.value??[]:[])
const primaryGpu=computed(()=>{
 const list=gpus.value
 if(!list.length)return undefined
 return [...list].sort((a,b)=>(b.usagePct??-1)-(a.usagePct??-1))[0]
})
const primaryGpuHistory=computed(()=>{
 const gpu=primaryGpu.value
 return gpu?(props.history[`gpu:${gpu.id}`]??[]):[]
})
const memoryUsed=computed(()=>{
 const value=memory.value?.value
 if(!value||value.total<=0)return undefined
 return 100*value.used/value.total
})
const primaryVolume=computed(()=>{
 const list=props.snapshot?.disks.state==='ok'?props.snapshot.disks.value??[]:[]
 return list.find(volume=>volume.mount.toUpperCase().startsWith('C:'))??list[0]
})
const volumePct=computed(()=>{
 const volume=primaryVolume.value
 return volume&&volume.total>0?100*volume.used/volume.total:undefined
})
const tempChips=computed(()=>{
 const readings=props.snapshot?.temperatures.state==='ok'?props.snapshot.temperatures.value??[]:[]
 const rows:[string,string,MonitorCardItemKey][]=[
  ['cpu','CPU','temp_cpu'],['gpu','GPU','temp_gpu'],['motherboard','主板','temp_motherboard'],
  ['memory','内存','temp_memory'],['storage','硬盘','temp_storage'],
 ]
 return rows.filter(([, ,key])=>shown(key)).map(([kind,label])=>{
  let list=readings.filter(item=>item.kind===kind)
  if(kind==='gpu'&&!list.length){
   list=gpus.value.filter(gpu=>gpu.temperature!=null).map(gpu=>({id:gpu.id,kind:'gpu',label:gpu.name,hardware:gpu.name,temperature:gpu.temperature!,source:gpu.source}))
  }
  const hottest=list.length?Math.max(...list.map(item=>item.temperature)):undefined
  return {key:kind,label,text:hottest==null?'':fmtTemp(hottest)}
 }).filter(chip=>chip.text)
})
const staleNotice=computed(()=>{
 const snapshot=props.snapshot
 if(!snapshot)return ''
 const labels:Record<string,string>={cpu:'CPU',memory:'内存',disks:'磁盘',diskIo:'磁盘 IO',network:'网络',gpus:'GPU'}
 const affected=Object.entries(labels).filter(([key])=>{
  const section=(snapshot as any)[key]
  return section?.state==='stale'||section?.state==='unavailable'
 }).map(([,label])=>label)
 // Temperature is optional, so only surface it once a running helper starts failing.
 if(snapshot.temperatures.state==='stale')affected.push('温度')
 return affected.length?`${affected.join('、')}不可用或已过期`:''
})
const warming=computed(()=>!props.snapshot||Object.values(props.snapshot).every(value=>typeof value!=='object'||value===null||!('state' in (value as any))||(value as any).state==='warming'))
</script>

<template>
  <div class="monitor-card" :class="{warming}">
    <div class="monitor-grid" :class="`cols-${Math.min(2,dataTileCount)}`" v-if="dataTileCount">
      <div v-if="shown('cpu')" class="monitor-tile" :class="cpu?.state">
        <div class="tile-head"><span>CPU</span><b>{{fmtPct(cpu?.state==='ok'?cpu?.value?.usagePct:undefined)}}</b></div>
        <div class="tile-chart"><MonitorChart :points="history.cpu" :max="100" color="#5cd9bb" compact label="CPU 使用率"/></div>
      </div>
      <div v-if="shown('memory')" class="monitor-tile" :class="memory?.state">
        <div class="tile-head"><span>内存</span><b>{{fmtPct(memoryUsed)}}</b></div>
        <div class="tile-chart"><MonitorChart :points="history.memory" :max="100" color="#87bcff" compact label="内存使用率"/></div>
        <small v-if="memory?.value">{{fmtGb(memory.value.used)}} / {{fmtGb(memory.value.total)}}</small>
      </div>
      <div v-if="shown('gpu')" class="monitor-tile" :class="snapshot?.gpus.state">
        <div class="tile-head"><span :title="primaryGpu?.name||'GPU'">GPU</span><b>{{fmtPct(primaryGpu?.usagePct??undefined)}}</b></div>
        <div class="tile-chart"><MonitorChart :points="primaryGpuHistory" :max="100" color="#ffafbf" compact label="GPU 使用率"/></div>
        <small v-if="primaryGpu">{{primaryGpu.memoryTotal?`显存 ${fmtBytes(primaryGpu.memoryUsed)} / ${fmtBytes(primaryGpu.memoryTotal)}`:primaryGpu.name}}</small>
        <small v-else-if="gpus.length===0&&snapshot?.gpus.state==='unavailable'">不可用</small>
      </div>
      <div v-if="shown('network')" class="monitor-tile" :class="network?.state">
        <div class="tile-head"><span>网络</span><b class="rate">{{fmtRate(network?.state==='ok'?network?.value?.rxBps:undefined)}}</b></div>
        <div class="tile-chart"><MonitorChart :points="history['net:rx']" color="#b49aff" compact label="网络下行速率"/></div>
        <small>↑ {{fmtRate(network?.state==='ok'?network?.value?.txBps:undefined)}}</small>
      </div>
    </div>
    <div class="monitor-disk-line" v-if="shown('disk')&&primaryVolume">
      <span class="disk-name">{{primaryVolume.label||primaryVolume.mount}}</span>
      <span class="disk-bar"><i :style="{width:`${Math.min(100,volumePct??0)}%`}"/></span>
      <span class="disk-value">{{fmtPct(volumePct)}}</span>
      <small>读 {{fmtRate(diskIo?.state==='ok'?diskIo?.value?.readBps:undefined)}} · 写 {{fmtRate(diskIo?.state==='ok'?diskIo?.value?.writeBps:undefined)}}</small>
    </div>
    <div class="metric-temps" v-if="tempChips.length">
      <span v-for="chip in tempChips" :key="chip.key">{{chip.label}} {{chip.text}}</span>
    </div>
    <div v-if="staleNotice" class="monitor-card-warning">{{staleNotice}}</div>
  </div>
</template>

<style scoped>
.monitor-card{display:flex;flex-direction:column;gap:5px;min-height:0}
.monitor-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:4px 8px}
.monitor-grid.cols-1{grid-template-columns:minmax(0,1fr)}
.monitor-tile{min-width:0;padding:4px 7px 3px;border-radius:9px;background:color-mix(in srgb,currentColor 5%,transparent);display:grid;gap:1px}
.tile-head{display:flex;align-items:baseline;justify-content:space-between;gap:6px;min-width:0}
.tile-head span{font-size:10.5px;opacity:.72;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.tile-head b{font-size:12.5px;font-variant-numeric:tabular-nums;font-weight:600;white-space:nowrap}
.tile-head b.rate{font-size:10.5px;font-weight:500}
.tile-chart{height:20px;min-width:0}
.monitor-tile small{display:block;font-size:9.5px;line-height:1.2;opacity:.62;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;margin:0}
.monitor-tile.warming .tile-head b{opacity:.55}
.monitor-tile.stale,.monitor-tile.unavailable{opacity:.68}
.monitor-disk-line{display:flex;align-items:center;gap:7px;min-width:0;font-size:10px;opacity:.82}
.monitor-disk-line .disk-name{flex:none;max-width:76px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.monitor-disk-line .disk-bar{flex:1;height:4px;min-width:24px;border-radius:99px;background:color-mix(in srgb,currentColor 15%,transparent);overflow:hidden}
.monitor-disk-line .disk-bar i{display:block;height:100%;border-radius:99px;background:#b49aff}
.monitor-disk-line .disk-value{flex:none;font-variant-numeric:tabular-nums}
.monitor-disk-line small{margin:0 0 0 auto;font-size:9.5px;opacity:.75;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.monitor-card-warning{font-size:9.5px;line-height:1.25;opacity:.72;color:#ffbd7a}
.metric-temps{margin-top:0!important;font-size:10px!important;gap:1px 10px!important;line-height:1.35!important;flex-wrap:nowrap!important;overflow:hidden}
@media(max-width:880px){.monitor-disk-line small{display:none}}
</style>
