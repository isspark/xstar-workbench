<script setup lang="ts">
import { computed, useId } from 'vue'
type MetricSeries = { key: string; label: string; title?: string; value?: number; data: number[] }
const props = defineProps<{ series: MetricSeries[] }>()
const id = useId()
const rows = computed(() => props.series.map((series, i) => {
  const data = series.data ?? []
  const points = data.map((v,j) => `${129*j/Math.max(1,data.length-1)},${34-v*.32}`)
  return {...series, value: series.value == null ? '—' : `${Math.round(series.value)}%`,
    line:points.length>1 ? `M${points.join(' L')}` : '', gradient:`g-${id}-${i}`}
}))
</script>
<template>
  <div v-for="row in rows" :key="row.key" class="metric">
    <span :title="row.title||row.label">{{ row.label }}</span><b>{{ row.value }}</b>
    <svg class="chart" viewBox="0 0 129 36" preserveAspectRatio="none" aria-hidden="true">
      <defs><linearGradient :id="row.gradient" x2="0" y2="1"><stop stop-color="currentColor" stop-opacity=".36"/><stop offset="1" stop-color="currentColor" stop-opacity="0"/></linearGradient></defs>
      <template v-if="row.line">
        <path :d="row.line+' V36 H0 Z'" :fill="`url(#${row.gradient})`"/>
        <path :d="row.line" fill="none" stroke="currentColor" stroke-width="1.6"/>
      </template>
      <path v-else d="M0 24 H129" stroke="currentColor" opacity=".45" stroke-dasharray="4 4"/>
    </svg>
  </div>
</template>
