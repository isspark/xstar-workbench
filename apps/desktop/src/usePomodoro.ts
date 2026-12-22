import {computed, ref, shallowRef} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen, type UnlistenFn} from '@tauri-apps/api/event'

export type PomodoroPhase = 'work' | 'shortBreak' | 'longBreak'
export type PomodoroStatus = 'idle' | 'running' | 'paused'

export type PomodoroSettings = {
  workMin: number
  shortMin: number
  longMin: number
  longEvery: number
  autoStartBreak: boolean
  autoStartWork: boolean
}

export type PomodoroSnapshot = {
  phase: PomodoroPhase
  status: PomodoroStatus
  remainingMs: number
  totalMs: number
  cycleDone: number
  completed: number
  settings: PomodoroSettings
  nowMs: number
}

export type PomodoroCompletion = {
  finished: PomodoroPhase
  next: PomodoroPhase
  autoStarted: boolean
  title: string
  body: string
}

export const DEFAULT_SETTINGS: Readonly<PomodoroSettings> = Object.freeze({
  workMin: 25,
  shortMin: 5,
  longMin: 15,
  longEvery: 4,
  autoStartBreak: false,
  autoStartWork: false,
})

export const POMODORO_LIMITS: Record<keyof Pick<PomodoroSettings, 'workMin' | 'shortMin' | 'longMin' | 'longEvery'>, [number, number]> = {
  workMin: [1, 180],
  shortMin: [1, 180],
  longMin: [1, 180],
  longEvery: [2, 12],
}

export const PHASE_NAMES: Record<PomodoroPhase, string> = {
  work: '专注',
  shortBreak: '短休息',
  longBreak: '长休息',
}

export const PHASE_ORDER: PomodoroPhase[] = ['work', 'shortBreak', 'longBreak']

type Action = 'start' | 'pause' | 'resume' | 'skip' | 'reset'
type CompletionEvent = PomodoroCompletion & {seq: number}

const snapshot = shallowRef<PomodoroSnapshot | null>(null)
const draftSettings = ref<PomodoroSettings | null>(null)
const busy = ref(false)
const completion = shallowRef<CompletionEvent | null>(null)
const listeners: UnlistenFn[] = []
let connected = false
let completionSeq = 0
let queue: Promise<unknown> = Promise.resolve()

const settings = computed<PomodoroSettings>(() => draftSettings.value ?? snapshot.value?.settings ?? {...DEFAULT_SETTINGS})

function enqueue<T>(task: () => Promise<T>): Promise<T> {
  const next = queue.then(task, task)
  queue = next.catch(() => {})
  return next
}

async function refresh() {
  if (!connected) return null
  const next = await invoke<PomodoroSnapshot>('get_pomodoro_state')
  snapshot.value = next
  return next
}

function clear() {
  snapshot.value = null
  draftSettings.value = null
}

async function connect() {
  if (connected) return
  connected = true
  try {
    listeners.push(
      await listen<PomodoroSnapshot>('pomodoro-changed', event => {
        snapshot.value = event.payload
      }),
      await listen<PomodoroCompletion>('pomodoro-completed', event => {
        completion.value = {...event.payload, seq: ++completionSeq}
      }),
    )
  } catch (error) {
    connected = false
    throw error
  }
}

function disconnect() {
  connected = false
  listeners.splice(0).forEach(off => off())
}

async function perform(action: Action): Promise<PomodoroSnapshot> {
  if (busy.value) throw new Error('番茄时钟正在处理上一个操作，请稍候')
  busy.value = true
  try {
    const next = await enqueue(() => invoke<PomodoroSnapshot>('pomodoro_action', {action}))
    snapshot.value = next
    return next
  } finally {
    busy.value = false
  }
}

async function toggle() {
  const current = snapshot.value
  if (!current) throw new Error('番茄时钟尚未就绪')
  if (current.status === 'running') return perform('pause')
  if (current.status === 'paused') return perform('resume')
  return perform('start')
}

async function skip() {
  return perform('skip')
}

async function reset() {
  return perform('reset')
}

async function saveSettings(patch: Partial<PomodoroSettings>) {
  const base = draftSettings.value ?? snapshot.value?.settings
  if (!base) throw new Error('番茄时钟尚未就绪')
  const target: PomodoroSettings = {...base, ...patch}
  draftSettings.value = target
  try {
    const next = await enqueue(() => invoke<PomodoroSnapshot>('pomodoro_set_settings', {settings: target}))
    snapshot.value = next
    if (draftSettings.value === target) draftSettings.value = null
    return next
  } catch (error) {
    if (draftSettings.value === target) draftSettings.value = null
    throw error
  }
}

function clampSetting(key: keyof typeof POMODORO_LIMITS, value: number) {
  const [min, max] = POMODORO_LIMITS[key]
  const rounded = Math.round(Number(value))
  if (!Number.isFinite(rounded)) return settings.value[key]
  return Math.min(max, Math.max(min, rounded))
}

export function usePomodoro() {
  return {
    snapshot,
    settings,
    busy,
    completion,
    refresh,
    clear,
    connect,
    disconnect,
    toggle,
    skip,
    reset,
    saveSettings,
    clampSetting,
  }
}
