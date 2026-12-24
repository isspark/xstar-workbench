<script setup lang="ts">
import {computed,onMounted,onUnmounted,ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {Activity,AlertTriangle,Cpu,Download,HardDrive,LoaderCircle,MemoryStick,Monitor,Network,RefreshCw,Thermometer,Upload} from 'lucide-vue-next'
import MonitorChart from './MonitorChart.vue'
import {
 fmtBytes,fmtGb,fmtPct,fmtRate,fmtTemp,sectionErrorText,TEMP_KIND_LABELS,TEMP_KIND_ORDER,
 type MonitorHistory,type MonitorSnapshot,type SensorStatus,type TemperatureValue,type GpuInfo
} from './monitor'

const props=defineProps<{
 snapshot:MonitorSnapshot|null
 history:MonitorHistory
 interval:number
 monitorStatus?:string
 monitorError?:string
}>()
const emit=defineEmits<{interval:[seconds:number]}>()

type Tab='overview'|'cpu'|'memory'|'gpu'|'disk'|'network'|'temperature'
const tabs:{id:Tab;label:string}[]=[
 {id:'overview',label:'概览'},{id:'cpu',label:'CPU'},{id:'memory',label:'内存'},{id:'gpu',label:'GPU'},
 {id:'disk',label:'磁盘'},{id:'network',label:'网络'},{id:'temperature',label:'温度'}
]
const tab=ref<Tab>('overview')
const intervals=[1,2,5]

const sensorStatus=ref<SensorStatus|null>(null)
const sensorBusy=ref(false)
const sensorError=ref('')
const sensorNotice=ref('')
let sensorTimer:number|undefined

async function loadSensorStatus(){
 try{sensorStatus.value=await invoke<SensorStatus>('monitor_sensor_status')}
 catch(e){sensorError.value=String(e)}
}
async function installSensor(){
 if(sensorBusy.value)return
 sensorBusy.value=true;sensorError.value='';sensorNotice.value=''
 try{
  sensorStatus.value=await invoke<SensorStatus>('install_temperature_sensor')
  sensorNotice.value='温度组件已安装并启动'
  await loadSensorStatus()
 }catch(e){sensorError.value=String(e)}
 finally{sensorBusy.value=false}
}
onMounted(()=>{
 void loadSensorStatus()
 sensorTimer=window.setInterval(()=>{if(!sensorBusy.value)void loadSensorStatus()},6000)
})
onUnmounted(()=>{window.clearInterval(sensorTimer)})

const snapshot=computed(()=>props.snapshot)
const cpu=computed(()=>snapshot.value?.cpu)
const memory=computed(()=>snapshot.value?.memory)
const memoryPct=computed(()=>{
 const value=memory.value?.value
 return value&&value.total>0?100*value.used/value.total:undefined
})
const disks=computed(()=>snapshot.value?.disks)
const diskIo=computed(()=>snapshot.value?.diskIo)
const network=computed(()=>snapshot.value?.network)
const gpus=computed(()=>snapshot.value?.gpus)
const gpuList=computed(()=>gpus.value?.state==='ok'?gpus.value.value??[]:[])
const primaryGpu=computed(()=>{
 const list=gpuList.value
 if(!list.length)return undefined
 return [...list].sort((a,b)=>(b.usagePct??-1)-(a.usagePct??-1))[0]
})
const temperatures=computed(()=>snapshot.value?.temperatures)
const tempList=computed(()=>temperatures.value?.value??[])
const primaryVolume=computed(()=>{
 const list=disks.value?.state==='ok'?disks.value.value??[]:[]
 return list.find(volume=>volume.mount.toUpperCase().startsWith('C:'))??list[0]
})
function volumePct(total:number,used:number){return total>0?100*used/total:0}

const tempGroups=computed(()=>{
 const map=new Map<string,TemperatureValue[]>()
 for(const item of tempList.value){
  const key=TEMP_KIND_ORDER.includes(item.kind)?item.kind:'other'
  const list=map.get(key)??[]
  list.push(item);map.set(key,list)
 }
 return TEMP_KIND_ORDER.filter(kind=>map.has(kind)).map(kind=>({
  kind,label:TEMP_KIND_LABELS[kind]??kind,
  readings:[...(map.get(kind)??[])].sort((a,b)=>b.temperature-a.temperature)
 }))
})
const tempChips=computed(()=>{
 const kinds=tempGroups.value.map(group=>{
  const hottest=Math.max(...group.readings.map(item=>item.temperature))
  return {kind:group.kind,label:group.label,value:fmtTemp(hottest)}
 })
 if(kinds.length)return kinds
 return [['cpu','CPU'],['gpu','GPU'],['motherboard','主板']].map(([kind,label])=>({kind,label,value:'—'}))
})
const gpuTempLabel=computed(()=>{
 const gpu=primaryGpu.value
 if(gpu?.temperature!=null)return fmtTemp(gpu.temperature)
 const gpuReadings=tempList.value.filter(item=>item.kind==='gpu')
 return gpuReadings.length?fmtTemp(Math.max(...gpuReadings.map(item=>item.temperature))):'—'
})
function gpuTemp(gpu:GpuInfo){
 if(gpu.temperature!=null)return gpu.temperature
 const readings=tempList.value.filter(item=>item.kind==='gpu')
 const exact=readings.filter(item=>item.hardware===gpu.name||item.hardware.includes(gpu.name)||gpu.name.includes(item.hardware))
 const list=exact.length?exact:(gpuList.value.length===1?readings:[])
 return list.length?Math.max(...list.map(item=>item.temperature)):undefined
}
const adapterList=computed(()=>network.value?.state==='ok'?network.value.value?.adapters??[]:[])
const volumeList=computed(()=>disks.value?.state==='ok'?disks.value.value??[]:[])

function gpuPoints(id:string){return props.history[`gpu:${id}`]??[]}
function tempStatusText(){
 if(!sensorStatus.value)return '正在检测温度组件…'
 if(sensorStatus.value.running&&!sensorStatus.value.pawnio)return '温度组件运行中 · 缺少 PawnIO 驱动'
 if(sensorStatus.value.running)return '温度组件运行中'
 if(sensorStatus.value.installed)return '温度组件已安装但未运行'
 return '温度组件未安装'
}
function installButtonText(){
 if(sensorBusy.value)return '安装中…'
 if(sensorStatus.value?.running&&!sensorStatus.value.pawnio)return '安装 PawnIO 驱动'
 if(sensorStatus.value?.installed)return '启动温度组件'
 return '安装温度组件'
}
</script>

<template>
  <div class="monitor-page">
    <div class="mon-head">
      <div class="mon-head-title">
        <span class="mon-status-dot" :class="monitorStatus" aria-hidden="true"></span>
        <div>
          <b>系统资源监控</b>
          <small>CPU · 内存 · GPU · 磁盘 · 网络 · 温度 · 最近 2 分钟</small>
        </div>
      </div>
      <div class="mon-intervals" role="group" aria-label="刷新间隔">
        <span>刷新</span>
        <button v-for="seconds in intervals" :key="seconds" type="button" :aria-pressed="interval===seconds" @click="emit('interval',seconds)">{{seconds}} 秒</button>
      </div>
    </div>

    <div v-if="!snapshot" class="mon-empty">
      <LoaderCircle v-if="monitorStatus!=='error'" class="spinning"/>
      <AlertTriangle v-else/>
      <b>{{monitorStatus==='error'?'无法连接系统监控':'正在采集系统资源…'}}</b>
      <span>{{monitorError||'首帧数据即将出现'}}</span>
    </div>
    <template v-else>
      <nav class="mon-tabs" role="tablist" aria-label="监控分区">
        <button v-for="item in tabs" :key="item.id" type="button" role="tab" :aria-selected="tab===item.id" :class="{active:tab===item.id}" @click="tab=item.id">{{item.label}}</button>
      </nav>

      <!-- Overview -->
      <div v-if="tab==='overview'" class="mon-overview">
        <div class="mon-kpis">
          <button type="button" class="mon-kpi" @click="tab='cpu'">
            <div class="kpi-top"><span><Cpu/>CPU</span><b>{{fmtPct(cpu?.state==='ok'?cpu?.value?.usagePct:undefined)}}</b></div>
            <div class="kpi-chart"><MonitorChart :points="history.cpu" :max="100" color="#5cd9bb" label="CPU 使用率"/></div>
            <small v-if="cpu?.value">{{cpu.value.perCore.length}} 个逻辑核心</small>
            <small v-else class="kpi-state">{{sectionErrorText(cpu)}}</small>
          </button>
          <button type="button" class="mon-kpi" @click="tab='memory'">
            <div class="kpi-top"><span><MemoryStick/>内存</span><b>{{fmtPct(memoryPct)}}</b></div>
            <div class="kpi-chart"><MonitorChart :points="history.memory" :max="100" color="#87bcff" label="内存使用率"/></div>
            <small v-if="memory?.value">{{fmtGb(memory.value.used)}} / {{fmtGb(memory.value.total)}}</small>
            <small v-else class="kpi-state">{{sectionErrorText(memory)}}</small>
          </button>
          <button type="button" class="mon-kpi" @click="tab='gpu'">
            <div class="kpi-top"><span><Monitor/>GPU</span><b>{{fmtPct(primaryGpu?.usagePct??undefined)}}</b></div>
            <div class="kpi-chart"><MonitorChart :points="primaryGpu?gpuPoints(primaryGpu.id):[]" :max="100" color="#ffafbf" label="GPU 使用率"/></div>
            <small v-if="primaryGpu" class="ellipsis">{{primaryGpu.name}}</small>
            <small v-else class="kpi-state">{{sectionErrorText(gpus)}}</small>
          </button>
          <button type="button" class="mon-kpi" @click="tab='disk'">
            <div class="kpi-top"><span><HardDrive/>磁盘</span><b>{{fmtPct(primaryVolume?volumePct(primaryVolume.total,primaryVolume.used):undefined)}}</b></div>
            <div class="kpi-chart"><MonitorChart :points="history['disk:read']" color="#b49aff" label="磁盘读取速率"/></div>
            <small v-if="diskIo?.state==='ok'">读 {{fmtRate(diskIo.value?.readBps)}} · 写 {{fmtRate(diskIo.value?.writeBps)}}</small>
            <small v-else class="kpi-state">{{sectionErrorText(diskIo)}}</small>
          </button>
          <button type="button" class="mon-kpi" @click="tab='network'">
            <div class="kpi-top"><span><Network/>网络</span><b class="rate">{{fmtRate(network?.state==='ok'?network?.value?.rxBps:undefined)}}</b></div>
            <div class="kpi-chart"><MonitorChart :points="history['net:rx']" color="#7dd3fc" label="网络下行速率"/></div>
            <small v-if="network?.state==='ok'">↑ {{fmtRate(network.value?.txBps)}}</small>
            <small v-else class="kpi-state">{{sectionErrorText(network)}}</small>
          </button>
        </div>
        <div class="mon-summary-row">
          <button type="button" class="mon-temp-strip" @click="tab='temperature'">
            <span class="strip-title"><Thermometer/>温度</span>
            <span v-for="chip in tempChips" :key="chip.kind" class="temp-chip">{{chip.label}} <b>{{chip.value}}</b></span>
            <small v-if="sensorStatus&&!sensorStatus.running">需要温度组件</small>
          </button>
        </div>
        <div class="mon-overview-note">
          <span v-for="item in [
            {label:'CPU 状态',section:cpu},{label:'内存状态',section:memory},{label:'磁盘状态',section:disks},
            {label:'磁盘 IO',section:diskIo},{label:'网络状态',section:network},{label:'GPU 状态',section:gpus},{label:'温度状态',section:temperatures}
          ]" :key="item.label" class="state-pill" :class="item.section?.state">
            <i/>{{item.label}}：{{item.section?.state==='ok'?'正常':sectionErrorText(item.section)||'—'}}
          </span>
        </div>
      </div>

      <!-- CPU -->
      <div v-else-if="tab==='cpu'" class="mon-section">
        <div class="mon-section-head">
          <div><small>CPU 使用率</small><b class="big-value">{{fmtPct(cpu?.state==='ok'?cpu?.value?.usagePct:undefined)}}</b></div>
          <div class="mon-section-meta"><span>逻辑核心 {{cpu?.value?.perCore.length??'—'}}</span><span>最近 2 分钟</span></div>
        </div>
        <div v-if="cpu&&cpu.state!=='ok'" class="mon-notice" :class="cpu.state">{{sectionErrorText(cpu)}}</div>
        <div class="mon-chart-panel tall"><MonitorChart :points="history.cpu" :max="100" color="#5cd9bb" label="CPU 使用率趋势"/></div>
        <div v-if="cpu?.state==='ok'&&cpu.value" class="core-grid">
          <div v-for="(usage,index) in cpu.value.perCore" :key="index" class="core-row">
            <span>核心 {{index+1}}</span>
            <span class="core-bar"><i :style="{width:`${Math.min(100,Math.max(0,usage))}%`}"/></span>
            <b>{{fmtPct(usage)}}</b>
          </div>
        </div>
      </div>

      <!-- Memory -->
      <div v-else-if="tab==='memory'" class="mon-section">
        <div class="mon-section-head">
          <div><small>内存使用率</small><b class="big-value">{{fmtPct(memoryPct)}}</b></div>
          <div class="mon-section-meta"><span v-if="memory?.value">已用 {{fmtGb(memory.value.used)}} / {{fmtGb(memory.value.total)}}</span><span>最近 2 分钟</span></div>
        </div>
        <div v-if="memory&&memory.state!=='ok'" class="mon-notice" :class="memory.state">{{sectionErrorText(memory)}}</div>
        <div v-if="memory?.value" class="mon-bar-large"><i :style="{width:`${Math.min(100,memoryPct??0)}%`}"/></div>
        <div class="mon-stat-grid" v-if="memory?.value">
          <div><small>物理内存总量</small><b>{{fmtGb(memory.value.total)}}</b></div>
          <div><small>已使用</small><b>{{fmtGb(memory.value.used)}}</b></div>
          <div><small>可用</small><b>{{fmtGb(memory.value.available)}}</b></div>
        </div>
        <div class="mon-chart-panel tall"><MonitorChart :points="history.memory" :max="100" color="#87bcff" label="内存使用率趋势"/></div>
      </div>

      <!-- GPU -->
      <div v-else-if="tab==='gpu'" class="mon-section">
        <div class="mon-section-head">
          <div><small>GPU</small><b class="big-value">{{fmtPct(primaryGpu?.usagePct??undefined)}}</b></div>
          <div class="mon-section-meta"><span>{{gpuList.length}} 块显卡</span><span>{{gpuTempLabel}}</span></div>
        </div>
        <div v-if="gpus&&gpus.state!=='ok'" class="mon-notice" :class="gpus.state">{{sectionErrorText(gpus)}}</div>
        <div v-if="gpuList.length" class="gpu-grid">
          <article v-for="gpu in gpuList" :key="gpu.id" class="gpu-card">
            <header><div><b>{{gpu.name}}</b><small>{{gpu.vendor||'GPU'}} · {{gpu.source==='nvml'?'NVML':'PDH'}}</small></div><span class="gpu-temp">{{fmtTemp(gpuTemp(gpu))}}</span></header>
            <div class="gpu-usage-row"><span>使用率</span><b>{{fmtPct(gpu.usagePct??undefined)}}</b></div>
            <div class="mon-chart-panel"><MonitorChart :points="gpuPoints(gpu.id)" :max="100" color="#ffafbf" label="GPU 使用率趋势"/></div>
            <div class="gpu-vram" v-if="gpu.memoryTotal">
              <div class="gpu-usage-row"><span>显存</span><b>{{fmtBytes(gpu.memoryUsed)}} / {{fmtBytes(gpu.memoryTotal)}}</b></div>
              <div class="mon-bar"><i :style="{width:`${Math.min(100,100*(gpu.memoryUsed??0)/gpu.memoryTotal)}%`}"/></div>
            </div>
            <div class="gpu-vram" v-else-if="gpu.memoryUsed!=null">
              <div class="gpu-usage-row"><span>显存占用</span><b>{{fmtBytes(gpu.memoryUsed)}}</b></div>
            </div>
            <div v-else class="gpu-vram unavailable">显存信息不可用</div>
          </article>
        </div>
        <div v-else-if="gpus?.state==='warming'" class="mon-empty small"><LoaderCircle class="spinning"/><b>正在采集 GPU 数据…</b></div>
        <div v-else-if="gpus?.state==='ok'" class="mon-empty small"><Monitor/><b>未检测到支持监控的 GPU</b></div>
      </div>

      <!-- Disk -->
      <div v-else-if="tab==='disk'" class="mon-section">
        <div class="mon-section-head">
          <div><small>磁盘读写</small><b class="big-value">{{fmtRate(diskIo?.state==='ok'?diskIo?.value?.readBps:undefined)}}</b></div>
          <div class="mon-section-meta"><span>写 {{fmtRate(diskIo?.state==='ok'?diskIo?.value?.writeBps:undefined)}}</span><span>忙碌 {{fmtPct(diskIo?.state==='ok'?diskIo?.value?.busyPct:undefined)}}</span></div>
        </div>
        <div v-if="diskIo&&diskIo.state!=='ok'" class="mon-notice" :class="diskIo.state">{{sectionErrorText(diskIo)}}</div>
        <div class="mon-chart-pair">
          <div class="mon-chart-panel"><div class="panel-label">读取</div><MonitorChart :points="history['disk:read']" color="#b49aff" label="磁盘读取速率"/></div>
          <div class="mon-chart-panel"><div class="panel-label">写入</div><MonitorChart :points="history['disk:write']" color="#ffba82" label="磁盘写入速率"/></div>
        </div>
        <div class="mon-list-title">磁盘卷 <small>{{volumeList.length}} 个</small></div>
        <div v-if="disks&&disks.state!=='ok'" class="mon-notice" :class="disks.state">{{sectionErrorText(disks)}}</div>
        <div class="volume-list">
          <article v-for="volume in volumeList" :key="volume.id" class="volume-card">
            <header>
              <span class="volume-icon"><HardDrive/></span>
              <div class="volume-name"><b>{{volume.label||volume.mount}}</b><small>{{volume.mount}} · {{volume.fs||'未知文件系统'}}{{volume.removable?' · 可移动':''}}</small></div>
              <b class="volume-pct">{{fmtPct(volumePct(volume.total,volume.used))}}</b>
            </header>
            <div class="mon-bar"><i :style="{width:`${Math.min(100,volumePct(volume.total,volume.used))}%`}"/></div>
            <div class="volume-meta"><span>已用 {{fmtBytes(volume.used)}}</span><span>可用 {{fmtBytes(volume.free)}}</span><span>总计 {{fmtBytes(volume.total)}}</span></div>
          </article>
        </div>
      </div>

      <!-- Network -->
      <div v-else-if="tab==='network'" class="mon-section">
        <div class="mon-section-head">
          <div><small>实时下载</small><b class="big-value rate">{{fmtRate(network?.state==='ok'?network?.value?.rxBps:undefined)}}</b></div>
          <div class="mon-section-meta"><span class="meta-up"><Upload/> {{fmtRate(network?.state==='ok'?network?.value?.txBps:undefined)}}</span><span>{{adapterList.length}} 个活动接口</span></div>
        </div>
        <div v-if="network&&network.state!=='ok'" class="mon-notice" :class="network.state">{{sectionErrorText(network)}}</div>
        <div class="mon-chart-pair">
          <div class="mon-chart-panel"><div class="panel-label"><Download/> 下行</div><MonitorChart :points="history['net:rx']" color="#7dd3fc" label="网络下行速率"/></div>
          <div class="mon-chart-panel"><div class="panel-label"><Upload/> 上行</div><MonitorChart :points="history['net:tx']" color="#ef9be6" label="网络上行速率"/></div>
        </div>
        <div class="mon-list-title">网络接口 <small>{{adapterList.length}} 个</small></div>
        <div class="adapter-list">
          <article v-for="adapter in adapterList" :key="adapter.id" class="adapter-row">
            <div class="adapter-name"><b>{{adapter.name}}</b><small>{{adapter.description||adapter.id}}</small></div>
            <span class="adapter-tag" :class="{virtual:adapter.virtualAdapter}">{{adapter.virtualAdapter?'虚拟':'物理'}}</span>
            <div class="adapter-rates"><span>↓ {{fmtRate(adapter.rxBps)}}</span><span>↑ {{fmtRate(adapter.txBps)}}</span></div>
            <div class="adapter-link">{{adapter.linkMbps?`${adapter.linkMbps} Mbps`:'—'}}</div>
          </article>
          <p v-if="network?.state==='ok'&&!adapterList.length" class="mon-muted">没有活动的网络接口</p>
        </div>
      </div>

      <!-- Temperature -->
      <div v-else-if="tab==='temperature'" class="mon-section">
        <div class="sensor-card" :class="{ok:sensorStatus?.running,warn:!!sensorStatus?.installed&&!sensorStatus?.running}">
          <div class="sensor-info">
            <span class="sensor-icon"><Thermometer/></span>
            <div>
              <b>{{tempStatusText()}}</b>
              <small v-if="sensorStatus?.running&&sensorStatus?.pawnio">每 1 秒读取 LibreHardwareMonitor 传感器，CPU/主板/硬盘温度由管理员服务只读采集。</small>
              <small v-else-if="sensorStatus?.running">CPU/主板/硬盘温度需要 PawnIO 硬件访问驱动，点击右侧按钮补齐安装。</small>
              <small v-else>CPU、主板、内存和硬盘温度需要可选的温度组件。安装需管理员授权一次，将同时安装只读温度助手服务和 PawnIO 硬件访问驱动。</small>
            </div>
          </div>
          <button v-if="!sensorStatus?.running||!sensorStatus?.pawnio" type="button" class="sensor-install" :disabled="sensorBusy" @click="installSensor">
            <LoaderCircle v-if="sensorBusy" class="spinning"/><RefreshCw v-else/>{{installButtonText()}}
          </button>
        </div>
        <p v-if="sensorError" class="mon-notice unavailable" role="alert">{{sensorError}}</p>
        <p v-if="sensorNotice" class="mon-notice ok" role="status">{{sensorNotice}}</p>
        <div v-if="temperatures&&temperatures.state!=='ok'&&sensorStatus?.running" class="mon-notice" :class="temperatures.state">{{sectionErrorText(temperatures)}}</div>
        <p v-if="sensorStatus?.running&&!sensorStatus.pawnio" class="mon-notice warming" role="status">未检测到 PawnIO 驱动；GPU 温度仍可读取，CPU、主板和硬盘温度需安装驱动后生效，可能还需要重启系统。</p>
        <div v-if="tempGroups.length" class="temp-groups">
          <section v-for="group in tempGroups" :key="group.kind" class="temp-group">
            <header>{{group.label}}<small>{{group.readings.length}} 个传感器</small></header>
            <div v-for="item in group.readings" :key="item.id" class="temp-row">
              <div><b>{{item.label}}</b><small>{{item.hardware}}{{item.source==='nvml'?' · NVML':item.source==='helper'?' · 温度组件':''}}</small></div>
              <span class="temp-bar"><i :style="{width:`${Math.min(100,Math.max(0,(item.temperature-20)/80*100))}%`}"/></span>
              <b class="temp-value">{{fmtTemp(item.temperature)}}</b>
            </div>
          </section>
        </div>
        <div v-else-if="temperatures?.state==='ok'" class="mon-empty small"><Thermometer/><b>暂无可用的温度传感器</b></div>
        <div v-else-if="!sensorStatus?.running" class="mon-empty small"><Thermometer/><b>安装温度组件后可查看 CPU、主板、内存和硬盘温度</b><span>GPU 温度在支持 NVML 的 NVIDIA 显卡上可免安装读取</span></div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.monitor-page{
 --mon-line:var(--org-line,color-mix(in srgb,currentColor 11%,transparent));
 --mon-surface:color-mix(in srgb,currentColor 4%,transparent);
 --mon-accent:var(--org-accent,var(--accent));
 --mon-muted:var(--org-muted,color-mix(in srgb,currentColor 66%,transparent));
 --mon-tint:var(--org-tint,color-mix(in srgb,var(--accent) 15%,transparent));
 display:flex;flex-direction:column;gap:14px;min-height:0;color:inherit;font-size:13px;
}
.spinning{animation:mon-spin .9s linear infinite}
@keyframes mon-spin{to{transform:rotate(360deg)}}
.mon-head{display:flex;align-items:center;justify-content:space-between;gap:14px;flex-wrap:wrap}
.mon-head-title{display:flex;align-items:center;gap:10px;min-width:0}
.mon-head-title>div{display:grid;gap:2px;min-width:0}
.mon-head-title b{font-size:16px;font-weight:600}
.mon-head-title small{color:var(--mon-muted);font-size:11.5px;line-height:1.35}
.mon-status-dot{width:9px;height:9px;border-radius:50%;flex:none;background:#f4c56a;box-shadow:0 0 0 3px color-mix(in srgb,#f4c56a 22%,transparent)}
.mon-status-dot.live{background:#5cd9bb;box-shadow:0 0 0 3px color-mix(in srgb,#5cd9bb 22%,transparent)}
.mon-status-dot.error{background:#f48a9a;box-shadow:0 0 0 3px color-mix(in srgb,#f48a9a 22%,transparent)}
.mon-intervals{display:flex;align-items:center;gap:4px;padding:3px;border:1px solid var(--mon-line);border-radius:11px;background:var(--mon-surface);flex:none}
.mon-intervals span{padding:0 5px;color:var(--mon-muted);font-size:11px}
.mon-intervals button{padding:5px 9px;border-radius:8px;font-size:11.5px;color:var(--mon-muted);white-space:nowrap}
.mon-intervals button:hover{background:color-mix(in srgb,currentColor 7%,transparent);color:inherit}
.mon-intervals button[aria-pressed=true]{background:var(--mon-tint);color:var(--mon-accent);font-weight:600}
.mon-empty{display:grid;justify-items:center;gap:8px;padding:60px 20px;text-align:center;color:var(--mon-muted);border:1px dashed var(--mon-line);border-radius:16px;background:var(--mon-surface)}
.mon-empty.small{padding:28px 16px;gap:6px}
.mon-empty b{color:inherit;font-size:13.5px;display:flex;align-items:center;gap:7px}
.mon-empty span{font-size:11.5px;max-width:430px;line-height:1.5}
.mon-empty svg{width:20px;height:20px}
.mon-tabs{display:flex;gap:4px;padding:3px;border:1px solid var(--mon-line);border-radius:12px;background:var(--mon-surface);overflow:auto;scrollbar-width:none}
.mon-tabs::-webkit-scrollbar{display:none}
.mon-tabs button{padding:7px 12px;border-radius:9px;font-size:12.5px;color:var(--mon-muted);white-space:nowrap;flex:1;min-width:fit-content}
.mon-tabs button:hover{background:color-mix(in srgb,currentColor 7%,transparent);color:inherit}
.mon-tabs button.active{background:var(--mon-tint);color:var(--mon-accent);font-weight:600}
.mon-kpis{display:grid;grid-template-columns:repeat(auto-fit,minmax(158px,1fr));gap:10px}
.mon-kpi{display:flex;flex-direction:column;align-items:stretch;justify-content:flex-start;gap:5px;min-width:0;padding:11px 12px 10px;border:1px solid var(--mon-line);border-radius:14px;background:var(--mon-surface);text-align:left;transition:border-color .15s,background .15s,transform .15s}
.mon-kpi:hover{border-color:color-mix(in srgb,var(--mon-accent) 38%,var(--mon-line));background:color-mix(in srgb,var(--mon-accent) 6%,var(--mon-surface));transform:translateY(-1px)}
.kpi-top{display:flex;align-items:center;justify-content:space-between;gap:8px;min-width:0}
.kpi-top span{display:flex;align-items:center;gap:5px;color:var(--mon-muted);font-size:11.5px;white-space:nowrap}
.kpi-top svg{width:14px;height:14px;color:var(--mon-accent)}
.kpi-top b{font-size:19px;font-weight:600;font-variant-numeric:tabular-nums;letter-spacing:-.01em;white-space:nowrap}
.kpi-top b.rate{font-size:14px}
.kpi-chart{height:58px;min-width:0}
.mon-kpi small{display:block;color:var(--mon-muted);font-size:10.5px;margin:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;line-height:1.35}
.mon-kpi small.kpi-state{color:#ffbd7a}
.mon-summary-row{margin-top:10px}
.mon-temp-strip{display:flex;align-items:center;gap:12px;width:100%;padding:9px 12px;border:1px solid var(--mon-line);border-radius:12px;background:var(--mon-surface);flex-wrap:wrap;text-align:left}
.mon-temp-strip:hover{border-color:color-mix(in srgb,var(--mon-accent) 34%,var(--mon-line))}
.mon-temp-strip .strip-title{display:flex;align-items:center;gap:5px;color:var(--mon-muted);font-size:11.5px}
.mon-temp-strip svg{width:14px;height:14px;color:var(--mon-accent)}
.temp-chip{font-size:11.5px;color:var(--mon-muted);white-space:nowrap}
.temp-chip b{color:inherit;font-weight:600;font-variant-numeric:tabular-nums}
.mon-temp-strip small{margin-left:auto;color:#ffbd7a;font-size:11px}
.mon-overview-note{display:flex;flex-wrap:wrap;gap:6px;margin-top:12px}
.state-pill{display:inline-flex;align-items:center;gap:5px;padding:4px 8px;border:1px solid var(--mon-line);border-radius:999px;background:var(--mon-surface);color:var(--mon-muted);font-size:10.5px;white-space:nowrap}
.state-pill i{width:6px;height:6px;border-radius:50%;background:#5cd9bb}
.state-pill.warming i{background:#f4c56a}
.state-pill.stale i,.state-pill.unavailable i{background:#f48a9a}
.mon-section{display:flex;flex-direction:column;gap:12px;min-width:0}
.mon-section-head{display:flex;align-items:flex-end;justify-content:space-between;gap:14px;flex-wrap:wrap}
.mon-section-head>div:first-child{display:grid;gap:3px}
.mon-section-head small{color:var(--mon-muted);font-size:11.5px}
.big-value{font-size:28px;font-weight:600;font-variant-numeric:tabular-nums;letter-spacing:-.02em;line-height:1.15}
.big-value.rate{font-size:24px}
.mon-section-meta{display:flex;gap:12px;flex-wrap:wrap;color:var(--mon-muted);font-size:11.5px;align-items:center}
.mon-section-meta .meta-up{display:inline-flex;align-items:center;gap:4px}
.mon-section-meta svg{width:12px;height:12px}
.mon-notice{margin:0;padding:8px 11px;border-radius:10px;font-size:11.5px;line-height:1.5;border:1px solid var(--mon-line);background:var(--mon-surface);color:var(--mon-muted)}
.mon-notice.warming{border-color:color-mix(in srgb,#f4c56a 38%,transparent);background:color-mix(in srgb,#f4c56a 9%,transparent);color:#ffd98a}
.mon-notice.stale,.mon-notice.unavailable{border-color:color-mix(in srgb,#f48a9a 38%,transparent);background:color-mix(in srgb,#f48a9a 9%,transparent);color:#ffb3bf}
.mon-notice.ok{border-color:color-mix(in srgb,#5cd9bb 38%,transparent);background:color-mix(in srgb,#5cd9bb 9%,transparent);color:#8ce9d1}
.mon-chart-panel{position:relative;min-width:0;height:120px;padding:10px 12px;border:1px solid var(--mon-line);border-radius:14px;background:var(--mon-surface)}
.mon-chart-panel.tall{height:170px}
.panel-label{display:flex;align-items:center;gap:5px;color:var(--mon-muted);font-size:11px;margin-bottom:5px}
.panel-label svg{width:12px;height:12px}
.mon-chart-pair{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px}
.mon-stat-grid{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:10px}
.mon-stat-grid>div{padding:10px 12px;border:1px solid var(--mon-line);border-radius:12px;background:var(--mon-surface);display:grid;gap:4px;min-width:0}
.mon-stat-grid small{color:var(--mon-muted);font-size:11px}
.mon-stat-grid b{font-size:16px;font-weight:600;font-variant-numeric:tabular-nums;white-space:nowrap}
.mon-bar-large{height:8px;border-radius:99px;background:color-mix(in srgb,currentColor 12%,transparent);overflow:hidden}
.mon-bar-large i{display:block;height:100%;border-radius:99px;background:linear-gradient(90deg,#5cd9bb,#87bcff)}
.mon-bar{height:6px;border-radius:99px;background:color-mix(in srgb,currentColor 12%,transparent);overflow:hidden}
.mon-bar i{display:block;height:100%;border-radius:99px;background:var(--mon-accent)}
.core-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(210px,1fr));gap:7px 14px}
.core-row{display:grid;grid-template-columns:56px minmax(0,1fr) 46px;align-items:center;gap:8px;font-size:11.5px;color:var(--mon-muted)}
.core-row b{text-align:right;color:inherit;font-variant-numeric:tabular-nums}
.core-bar{height:5px;border-radius:99px;background:color-mix(in srgb,currentColor 12%,transparent);overflow:hidden}
.core-bar i{display:block;height:100%;border-radius:99px;background:#5cd9bb}
.gpu-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:12px}
.gpu-card{padding:12px 13px;border:1px solid var(--mon-line);border-radius:14px;background:var(--mon-surface);display:grid;gap:9px;min-width:0}
.gpu-card header{display:flex;align-items:flex-start;justify-content:space-between;gap:10px;height:auto;padding:0;background:none;border:0}
.volume-card header{display:flex;align-items:center;gap:9px;height:auto;padding:0;background:none;border:0}
.temp-group>header{height:auto;padding:0;background:none;border:0;display:flex;align-items:baseline;gap:0}
.gpu-card header>div{display:grid;gap:2px;min-width:0}
.gpu-card header b{font-size:13px;font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.gpu-card header small{color:var(--mon-muted);font-size:11px}
.gpu-temp{font-size:17px;font-weight:600;color:#ffafbf;font-variant-numeric:tabular-nums;white-space:nowrap}
.gpu-usage-row{display:flex;align-items:center;justify-content:space-between;gap:8px;font-size:11.5px;color:var(--mon-muted)}
.gpu-usage-row b{color:inherit;font-weight:600;font-variant-numeric:tabular-nums}
.gpu-vram.unavailable{font-size:11px;color:var(--mon-muted)}
.mon-list-title{font-size:12.5px;font-weight:600;margin-top:3px}
.mon-list-title small{margin-left:6px;color:var(--mon-muted);font-weight:400}
.volume-list,.adapter-list{display:grid;gap:8px}
.volume-card{padding:11px 13px;border:1px solid var(--mon-line);border-radius:13px;background:var(--mon-surface);display:grid;gap:8px}
.volume-card header{display:flex;align-items:center;gap:9px}
.volume-icon{display:grid;place-items:center;width:30px;height:30px;border-radius:9px;background:var(--mon-tint);color:var(--mon-accent);flex:none}
.volume-icon svg{width:16px;height:16px}
.volume-name{display:grid;gap:1px;min-width:0;flex:1}
.volume-name b{font-size:12.5px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.volume-name small{color:var(--mon-muted);font-size:10.5px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.volume-pct{font-size:15px;font-weight:600;font-variant-numeric:tabular-nums;white-space:nowrap}
.volume-meta{display:flex;gap:12px;flex-wrap:wrap;color:var(--mon-muted);font-size:10.5px}
.adapter-row{display:grid;grid-template-columns:minmax(0,1fr) auto minmax(120px,auto) 78px;align-items:center;gap:10px;padding:9px 12px;border:1px solid var(--mon-line);border-radius:12px;background:var(--mon-surface)}
.adapter-name{display:grid;gap:1px;min-width:0}
.adapter-name b{font-size:12px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.adapter-name small{color:var(--mon-muted);font-size:10.5px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.adapter-tag{padding:2px 7px;border-radius:999px;font-size:10px;background:color-mix(in srgb,#5cd9bb 16%,transparent);color:#5cd9bb;white-space:nowrap}
.adapter-tag.virtual{background:color-mix(in srgb,#f4c56a 16%,transparent);color:#d8b25e}
.adapter-rates{display:grid;gap:1px;font-size:10.5px;font-variant-numeric:tabular-nums;color:var(--mon-muted);white-space:nowrap}
.adapter-link{font-size:10.5px;color:var(--mon-muted);text-align:right;white-space:nowrap}
.sensor-card{display:flex;align-items:center;justify-content:space-between;gap:14px;flex-wrap:wrap;padding:12px 13px;border:1px solid var(--mon-line);border-radius:14px;background:var(--mon-surface)}
.sensor-card.ok{border-color:color-mix(in srgb,#5cd9bb 34%,transparent)}
.sensor-card.warn{border-color:color-mix(in srgb,#f4c56a 34%,transparent)}
.sensor-info{display:flex;align-items:flex-start;gap:10px;min-width:0;flex:1}
.sensor-icon{display:grid;place-items:center;width:32px;height:32px;border-radius:10px;background:var(--mon-tint);color:var(--mon-accent);flex:none}
.sensor-icon svg{width:17px;height:17px}
.sensor-info>div{display:grid;gap:2px;min-width:0}
.sensor-info b{font-size:12.5px}
.sensor-info small{color:var(--mon-muted);font-size:11px;line-height:1.45}
.sensor-install{display:inline-flex;align-items:center;gap:6px;padding:8px 12px;border:1px solid color-mix(in srgb,var(--mon-accent) 42%,transparent);border-radius:10px;background:var(--mon-tint);color:var(--mon-accent);font-size:12px;font-weight:600;white-space:nowrap;flex:none}
.sensor-install:disabled{opacity:.6;cursor:default}
.sensor-install svg{width:14px;height:14px}
.temp-groups{display:grid;gap:10px}
.temp-group{padding:10px 12px;border:1px solid var(--mon-line);border-radius:13px;background:var(--mon-surface);display:grid;gap:8px}
.temp-group>header{font-size:12px;font-weight:600}
.temp-group>header small{margin-left:6px;color:var(--mon-muted);font-weight:400}
.temp-row{display:grid;grid-template-columns:minmax(0,1fr) minmax(60px,140px) 54px;align-items:center;gap:10px}
.temp-row>div{display:grid;gap:1px;min-width:0}
.temp-row b{font-size:12px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.temp-row small{color:var(--mon-muted);font-size:10.5px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.temp-bar{height:5px;border-radius:99px;background:color-mix(in srgb,currentColor 12%,transparent);overflow:hidden}
.temp-bar i{display:block;height:100%;border-radius:99px;background:linear-gradient(90deg,#5cd9bb,#ffba82)}
.temp-value{text-align:right;font-variant-numeric:tabular-nums;white-space:nowrap}
.mon-muted{color:var(--mon-muted);font-size:11.5px;margin:2px 0}
@media(max-width:640px){
 .mon-chart-pair{grid-template-columns:1fr}
 .mon-stat-grid{grid-template-columns:1fr 1fr}
 .adapter-row{grid-template-columns:minmax(0,1fr) auto}
 .adapter-rates{grid-column:1/2}.adapter-link{text-align:left}
}
</style>
