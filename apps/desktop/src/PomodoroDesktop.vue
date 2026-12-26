<script setup lang="ts">
import {computed} from 'vue'
import {Ellipsis, Pause, Play, SkipForward, Timer} from 'lucide-vue-next'
import {PHASE_NAMES, usePomodoro, type PomodoroPhase} from './usePomodoro'

declare function toast(message: string): void

const props = defineProps<{quiet: boolean}>()
const emit = defineEmits<{openPage: []}>()

const {snapshot, settings, busy, toggle, skip} = usePomodoro()

const ready = computed(() => snapshot.value !== null)
const phase = computed<PomodoroPhase>(() => snapshot.value?.phase ?? 'work')
const running = computed(() => snapshot.value?.status === 'running')
const phaseLabel = computed(() => PHASE_NAMES[phase.value])
const actionLabel = computed(() => running.value ? '暂停' : snapshot.value?.status === 'paused' ? '继续' : '开始')

function formatTime(ms: number) {
  const total = Math.max(0, Math.ceil(ms / 1000))
  const minutes = Math.floor(total / 60)
  const seconds = total % 60
  return String(minutes).padStart(2, '0') + ':' + String(seconds).padStart(2, '0')
}

const timeText = computed(() => formatTime(snapshot.value?.remainingMs ?? settings.value.workMin * 60000))
const progressPercent = computed(() => {
  const snap = snapshot.value
  if (!snap || !snap.totalMs) return 100
  return Math.min(100, Math.max(0, (snap.remainingMs / snap.totalMs) * 100))
})

const every = computed(() => Math.max(2, settings.value.longEvery))
const done = computed(() => Math.min(snapshot.value?.cycleDone ?? 0, every.value))
const roundLabel = computed(() => {
  if (phase.value === 'work') return `第 ${Math.min(done.value + 1, every.value)} / ${every.value} 轮`
  if (phase.value === 'longBreak') return `已完成 ${every.value} / ${every.value} 轮`
  return `已完成 ${done.value} / ${every.value} 轮`
})
const dots = computed(() => Array.from({length: every.value}, (_, index) => ({
  done: index < done.value,
  current: phase.value === 'work' && index === done.value,
})))

async function run(task: () => Promise<unknown>) {
  try {
    await task()
  } catch (error) {
    toast(String(error))
  }
}
</script>

<template>
  <section
    class="pomodoro-app pomodoro-card desk-card-scale"
    :class="{quiet: props.quiet}"
    data-card="pomodoro"
    data-title="番茄时钟"
    :data-phase="phase"
    aria-label="番茄时钟桌面卡片"
  >
    <div class="card-fill">
    <h3>
      <Timer aria-hidden="true"/>
      <span>番茄时钟</span>
      <button type="button" aria-label="打开番茄时钟" title="打开番茄时钟" @click="emit('openPage')"><Ellipsis/></button>
    </h3>
    <div class="pomodoro-card-body">
      <div class="pomodoro-card-meta">
        <span class="pomodoro-phase-dot" aria-hidden="true"></span>
        <b>{{phaseLabel}}</b>
        <span class="pomodoro-card-round">{{roundLabel}}</span>
      </div>
      <div class="pomodoro-card-time">{{timeText}}</div>
      <div class="pomodoro-track" aria-hidden="true"><i :style="{width: progressPercent + '%'}"/></div>
      <div class="pomodoro-card-foot">
        <div class="pomodoro-dots" aria-hidden="true">
          <i v-for="(dot, index) in dots" :key="index" :class="{done: dot.done, current: dot.current}"/>
        </div>
        <div class="pomodoro-card-actions">
          <button
            type="button"
            class="pomodoro-icon-btn"
            :disabled="!ready || busy"
            aria-label="跳过当前阶段"
            title="跳过"
            @click="run(skip)"
          ><SkipForward aria-hidden="true"/></button>
          <button
            type="button"
            class="pomodoro-icon-btn primary"
            :disabled="!ready || busy"
            :aria-label="actionLabel"
            :title="actionLabel"
            @click="run(toggle)"
          ><component :is="running ? Pause : Play" aria-hidden="true"/></button>
        </div>
      </div>
    </div>
    <button type="button" class="card-grip" aria-label="调整番茄时钟卡片大小" title="拖动调整卡片大小"/>
    </div>
  </section>
</template>
