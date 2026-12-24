<script setup lang="ts">
import {computed,useId} from 'vue'
import type {HistoryPoint} from './monitor'

const props=defineProps<{
 points?:HistoryPoint[]
 max?:number
 color?:string
 windowMs?:number
 compact?:boolean
 label?:string
}>()

const id=useId()
const WIDTH=300,HEIGHT=props.compact?96:120
const gradient=`mc-${id}`
const domain=computed(()=>{
 const points=(props.points??[]).filter(point=>Number.isFinite(point.v))
 if(!points.length)return null
 const end=points[points.length-1].ts
 const span=props.windowMs??120000
 const start=end-span
 const values=points.map(point=>Math.max(0,point.v))
 const peak=Math.max(...values)
 const fixedMax=props.max
 const top=fixedMax??(peak<=0?1:peak*1.2)
 return {points,start,end,top:Math.max(top,0.0001)}
})
const geometry=computed(()=>{
 const value=domain.value
 if(!value)return {line:'',area:''}
 const pts=value.points.map(point=>{
  const x=((point.ts-value.start)/(value.end-value.start||1))*WIDTH
  const y=HEIGHT-(Math.min(point.v,value.top)/value.top)*(HEIGHT-6)-3
  return `${Math.max(0,Math.min(WIDTH,x)).toFixed(2)},${y.toFixed(2)}`
 })
 if(pts.length===1){
  const [x,y]=pts[0].split(',')
  return {line:`M${x} ${y} L${WIDTH} ${y}`,area:`M${x} ${y} L${WIDTH} ${y} V${HEIGHT} H${x} Z`}
 }
 const line=`M${pts.join(' L')}`
 const first=pts[0].split(',')[0],last=pts[pts.length-1].split(',')[0]
 return {line,area:`${line} L${last} ${HEIGHT} L${first} ${HEIGHT} Z`}
})
</script>

<template>
  <div class="monitor-chart" :class="{compact}" :style="{color:color||'var(--accent)'}">
    <svg :viewBox="`0 0 ${WIDTH} ${HEIGHT}`" preserveAspectRatio="none" role="img" :aria-label="label||'趋势图'">
      <defs>
        <linearGradient :id="gradient" x2="0" y2="1">
          <stop stop-color="currentColor" stop-opacity=".34"/>
          <stop offset="1" stop-color="currentColor" stop-opacity="0"/>
        </linearGradient>
      </defs>
      <template v-if="domain">
        <line x1="0" :y1="HEIGHT-1" :x2="WIDTH" :y2="HEIGHT-1" class="axis"/>
        <path :d="geometry.area" :fill="`url(#${gradient})`"/>
        <path :d="geometry.line" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" vector-effect="non-scaling-stroke"/>
      </template>
      <line v-else x1="0" :y1="HEIGHT-6" :x2="WIDTH" :y2="HEIGHT-6" class="empty-line"/>
    </svg>
  </div>
</template>

<style scoped>
.monitor-chart{width:100%;height:100%;min-width:0;min-height:0}
.monitor-chart svg{display:block;width:100%;height:100%;overflow:visible}
.monitor-chart .axis{stroke:currentColor;stroke-opacity:.12;stroke-width:1}
.monitor-chart .empty-line{stroke:currentColor;stroke-opacity:.32;stroke-width:1.4;stroke-dasharray:4 4}
</style>
