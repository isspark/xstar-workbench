<script setup lang="ts">
import {computed, onUnmounted, ref, watch} from 'vue'
import {Check, Clock3, Pause, Play, RotateCcw, Settings2, SkipForward} from 'lucide-vue-next'
import {
  PHASE_NAMES,
  PHASE_ORDER,
  POMODORO_LIMITS,
  usePomodoro,
  type PomodoroPhase,
  type PomodoroSettings,
} from './usePomodoro'

const RING_C = 2 * Math.PI * 108

type NumericKey = keyof typeof POMODORO_LIMITS
type SwitchKey = 'autoStartBreak' | 'autoStartWork'
type ToastItem = {id: number; title: string; body: string}

const numericFields: {key: NumericKey; label: string; unit: string; min: number; max: number}[] = [
  {key: 'workMin', label: '专注时长', unit: '分钟', min: 1, max: 180},
  {key: 'shortMin', label: '短休息', unit: '分钟', min: 1, max: 180},
  {key: 'longMin', label: '长休息', unit: '分钟', min: 1, max: 180},
  {key: 'longEvery', label: '长休息间隔', unit: '轮', min: 2, max: 12},
]
const switchFields: {key: SwitchKey; label: string}[] = [
  {key: 'autoStartBreak', label: '专注结束后自动开始休息'},
  {key: 'autoStartWork', label: '休息结束后自动开始专注'},
]

const {snapshot, settings, busy, completion, toggle, skip, reset, saveSettings, clampSetting} = usePomodoro()

const ready = computed(() => snapshot.value !== null)
const phase = computed<PomodoroPhase>(() => snapshot.value?.phase ?? 'work')
const running = computed(() => snapshot.value?.status === 'running')
const phaseLabel = computed(() => PHASE_NAMES[phase.value])
const actionLabel = computed(() => running.value ? '暂停' : snapshot.value?.status === 'paused' ? '继续' : '开始')
const statusLabel = computed(() => {
  const status = snapshot.value?.status
  if (status === 'running') return phase.value === 'work' ? '专注中' : '休息中'
  if (status === 'paused') return '已暂停'
  return '准备开始'
})

function formatTime(ms: number) {
  const total = Math.max(0, Math.ceil(ms / 1000))
  const minutes = Math.floor(total / 60)
  const seconds = total % 60
  return String(minutes).padStart(2, '0') + ':' + String(seconds).padStart(2, '0')
}

const timeText = computed(() => formatTime(snapshot.value?.remainingMs ?? settings.value.workMin * 60000))
const progress = computed(() => {
  const snap = snapshot.value
  if (!snap || !snap.totalMs) return 1
  return Math.min(1, Math.max(0, snap.remainingMs / snap.totalMs))
})
const ringOffset = computed(() => RING_C * (1 - progress.value))

const every = computed(() => Math.max(2, settings.value.longEvery))
const done = computed(() => Math.min(snapshot.value?.cycleDone ?? 0, every.value))
const roundText = computed(() => {
  if (phase.value === 'work') return `第 ${Math.min(done.value + 1, every.value)} / ${every.value} 轮`
  if (phase.value === 'longBreak') return `已完成 ${every.value} / ${every.value} 轮`
  return `已完成 ${done.value} / ${every.value} 轮`
})
const nextHint = computed(() => phase.value === 'work' && every.value - done.value === 1 ? '本轮结束后长休息' : `每 ${every.value} 轮后长休息`)

/* ---------- 页面内提示 ---------- */
const toasts = ref<ToastItem[]>([])
const toastTimers = new Map<number, number>()
let toastSeq = 0

function dismissToast(id: number) {
  const timer = toastTimers.get(id)
  if (timer !== undefined) {
    window.clearTimeout(timer)
    toastTimers.delete(id)
  }
  toasts.value = toasts.value.filter(item => item.id !== id)
}
function pushToast(title: string, body: string) {
  const id = ++toastSeq
  toasts.value = [...toasts.value, {id, title, body}].slice(-3)
  toastTimers.set(id, window.setTimeout(() => dismissToast(id), 4500))
}
watch(() => completion.value, event => {
  if (event) pushToast(event.title, event.body)
})
onUnmounted(() => {
  toastTimers.forEach(timer => window.clearTimeout(timer))
  toastTimers.clear()
})

async function reportAction(task: () => Promise<unknown>, title: string, body: string) {
  try {
    await task()
    pushToast(title, body)
  } catch (error) {
    pushToast('操作失败', String(error))
  }
}

async function onToggle() {
  try {
    await toggle()
  } catch (error) {
    pushToast('操作失败', String(error))
  }
}
function onSkip() {
  const from = phase.value
  void reportAction(skip, '已跳过', from === 'work' ? '跳过专注不计入完成轮数' : '已进入下一阶段')
}
function onReset() {
  const label = phaseLabel.value
  void reportAction(reset, '已重置', `${label}阶段已回到起点`)
}

/* ---------- 设置 ---------- */
async function updateSetting<K extends keyof PomodoroSettings>(key: K, value: PomodoroSettings[K]) {
  try {
    await saveSettings({[key]: value} as Partial<PomodoroSettings>)
  } catch (error) {
    pushToast('设置未保存', String(error))
  }
}

function step(key: NumericKey, delta: number) {
  const next = clampSetting(key, Number(settings.value[key]) + delta)
  if (next !== settings.value[key]) void updateSetting(key, next)
}

function onInput(key: NumericKey, event: Event) {
  const input = event.target as HTMLInputElement
  const raw = input.value.trim()
  if (raw === '') {
    input.value = String(settings.value[key])
    return
  }
  const value = clampSetting(key, Number(raw))
  input.value = String(value)
  if (value !== settings.value[key]) void updateSetting(key, value)
}

function blurInput(event: Event) {
  (event.target as HTMLInputElement).blur()
}
</script>

<template>
  <div class="pomodoro-app pomodoro-page" :data-phase="phase" :data-status="snapshot?.status ?? 'idle'">
    <div class="pomodoro-head">
      <div>
        <div class="pomodoro-eyebrow">官方插件 · pomodoro</div>
        <h1 class="pomodoro-title">番茄时钟</h1>
      </div>
      <span class="pomodoro-status">
        <i aria-hidden="true"></i>
        <span>{{statusLabel}}</span>
      </span>
    </div>

    <div class="pomodoro-layout">
      <div class="pomodoro-timer-card">
        <div class="pomodoro-phase-pills" aria-label="阶段">
          <span v-for="item in PHASE_ORDER" :key="item" :class="{active: item === phase}">{{PHASE_NAMES[item]}}</span>
        </div>

        <div class="pomodoro-ring-wrap">
          <svg viewBox="0 0 260 260" aria-hidden="true">
            <circle class="pomodoro-ring-bg" cx="130" cy="130" r="108"/>
            <circle
              class="pomodoro-ring-progress"
              cx="130"
              cy="130"
              r="108"
              :stroke-dasharray="RING_C + ' ' + RING_C"
              :stroke-dashoffset="ringOffset"
            />
          </svg>
          <div class="pomodoro-ring-center">
            <div class="pomodoro-ring-phase">{{phaseLabel}}</div>
            <div class="pomodoro-ring-time">{{timeText}}</div>
            <div class="pomodoro-ring-round">{{roundText}}</div>
          </div>
        </div>

        <div class="pomodoro-controls">
          <button type="button" class="pomodoro-btn primary" :disabled="!ready || busy" @click="onToggle">
            <component :is="running ? Pause : Play" class="pomodoro-icon" aria-hidden="true"/>
            <span>{{actionLabel}}</span>
          </button>
          <button type="button" class="pomodoro-btn" :disabled="!ready || busy" @click="onSkip">
            <SkipForward class="pomodoro-icon" aria-hidden="true"/>
            跳过
          </button>
          <button type="button" class="pomodoro-btn ghost" :disabled="!ready || busy" @click="onReset">
            <RotateCcw class="pomodoro-icon" aria-hidden="true"/>
            重置
          </button>
        </div>

        <div class="pomodoro-timer-foot">
          <span>已完成 <b>{{snapshot?.completed ?? 0}}</b> 个专注</span>
          <i class="pomodoro-sep" aria-hidden="true"></i>
          <span>{{nextHint}}</span>
        </div>
      </div>

      <div class="pomodoro-side">
        <div class="pomodoro-panel-card">
          <h2 class="pomodoro-card-title">
            <Settings2 class="pomodoro-icon" aria-hidden="true"/>
            计时设置
          </h2>
          <p class="pomodoro-card-desc">修改时长只影响下一阶段，正在进行的计时不会跳变。</p>

          <div class="pomodoro-settings-list">
            <div v-for="field in numericFields" :key="field.key" class="pomodoro-setting-row">
              <label :for="'pomodoro-' + field.key">{{field.label}}</label>
              <div class="pomodoro-stepper">
                <button type="button" :aria-label="'减少' + field.label" @click="step(field.key, -1)">−</button>
                <input
                  :id="'pomodoro-' + field.key"
                  :value="settings[field.key]"
                  type="number"
                  inputmode="numeric"
                  :min="field.min"
                  :max="field.max"
                  step="1"
                  :aria-label="field.label + '，单位' + field.unit"
                  @change="onInput(field.key, $event)"
                  @keydown.enter="blurInput"
                >
                <button type="button" :aria-label="'增加' + field.label" @click="step(field.key, 1)">+</button>
                <span class="pomodoro-unit">{{field.unit}}</span>
              </div>
            </div>
          </div>

          <div class="pomodoro-switch-list">
            <div v-for="item in switchFields" :key="item.key" class="pomodoro-switch-row">
              <span :id="'pomodoro-' + item.key">{{item.label}}</span>
              <button
                type="button"
                class="pomodoro-switch"
                role="switch"
                :aria-checked="settings[item.key]"
                :aria-labelledby="'pomodoro-' + item.key"
                @click="updateSetting(item.key, !settings[item.key])"
              ><i></i></button>
            </div>
          </div>

          <p class="pomodoro-hint"><b>规则：</b>跳过专注不计入完成轮数；跳过休息直接进入下一阶段；重置只让当前阶段回到起点。</p>
        </div>

        <div class="pomodoro-panel-card">
          <h2 class="pomodoro-card-title">
            <Clock3 class="pomodoro-icon" aria-hidden="true"/>
            当前会话
          </h2>
          <div class="pomodoro-recap-grid">
            <div class="pomodoro-recap-tile">
              <span>已完成专注</span>
              <div><b>{{snapshot?.completed ?? 0}}</b><small>个</small></div>
            </div>
            <div class="pomodoro-recap-tile">
              <span>本轮进度</span>
              <div><b>{{done}} / {{every}}</b><small>轮</small></div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div class="pomodoro-toasts" aria-live="polite">
      <div v-for="item in toasts" :key="item.id" class="pomodoro-toast" role="status" title="点击关闭" @click="dismissToast(item.id)">
        <span class="pomodoro-toast-icon" aria-hidden="true"><Check class="pomodoro-icon"/></span>
        <div><b>{{item.title}}</b><p>{{item.body}}</p></div>
      </div>
    </div>
  </div>
</template>
