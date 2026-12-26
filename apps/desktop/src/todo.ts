import {computed, reactive, ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen} from '@tauri-apps/api/event'
import {isCardVisible, isSharedSecondaryScope} from './cardScope'
import {getMonitorScope, scopedStorageGet, scopedStorageSet} from './monitorScope'

declare function toast(message: string): void

/* ============================================================
 * 类型
 * ============================================================ */
export type TodoPriority = 'none' | 'low' | 'medium' | 'high'
export type TodoView = 'board' | 'list' | 'calendar'

export interface TodoStatus {
  id: string
  name: string
  color: string
  isDone: boolean
}
export interface TodoProject {
  id: string
  name: string
  color: string
  statuses: TodoStatus[]
  createdAt?: string
}
export interface TodoTask {
  id: string
  title: string
  notes: string
  projectId: string
  statusId: string
  priority: TodoPriority
  startDate: string | null
  dueDate: string | null
  position: number
  previousStatusId: string | null
  createdAt: string
  updatedAt: string
}
export type TodoWidgetType = 'list' | 'board' | 'calendar'
export type TodoCalendarRange = 'month' | 'week'
export interface TodoWidget {
  id: string
  type: TodoWidgetType
  projectId: string
  range?: TodoCalendarRange
  x?: number
  y?: number
  w?: number
  h?: number
  z?: number
}
export interface TodoData {
  projects: TodoProject[]
  todos: TodoTask[]
  widgets: TodoWidget[]
}
export interface TodoImportData {
  projects: TodoProject[]
  todos: TodoTask[]
  widgets: TodoWidget[] | null
}
export interface TodoSyncState {
  projects: TodoProject[]
  todos: TodoTask[]
}
export interface TodoSyncConfig {
  repo: string
  branch: string
  path: string
  configured: boolean
  has_token: boolean
  last_sync_at: number
  last_sha?: string
}
export interface TodoSyncOutcome {
  action: 'uploaded' | 'downloaded' | 'up_to_date' | 'conflict'
  data?: TodoSyncState
  sha?: string
  remote_exported_at?: string
}
export interface TodoSyncConflict {
  remoteExportedAt?: string
}

export interface TaskDraft {
  title: string
  notes: string
  projectId: string
  statusId: string
  priority: TodoPriority
  startDate: string
  dueDate: string
}
export type TodoModal =
  | {type: 'task'; taskId: string | null; draft: TaskDraft}
  | {type: 'projects'}
  | {type: 'cards'}
  | {type: 'sync'}
  | {type: 'import'; data: TodoImportData}
export interface TodoConfirm {
  title: string
  message: string
  confirmLabel: string
  icon: 'trash' | 'reset'
  danger: boolean
  onConfirm: () => void
}

/* ============================================================
 * 常量与基础工具
 * ============================================================ */
export const PALETTE = ['#38bdf8', '#818cf8', '#a78bfa', '#f472b6', '#fb7185', '#fbbf24', '#34d399', '#2dd4bf', '#94a3b8']
export const PRIORITIES: Record<TodoPriority, {label: string}> = {
  none: {label: '无'},
  low: {label: '低'},
  medium: {label: '中'},
  high: {label: '高'},
}
export const PRIORITY_RANK: Record<TodoPriority, number> = {none: 0, low: 1, medium: 2, high: 3}
export const CARD_MIN_SIZE = {list: {w: 290, h: 190}, board: {w: 360, h: 230}, calendar: {w: 300, h: 240}}
export const CARD_DEFAULT_SIZE = {list: {w: 344, h: 340}, board: {w: 460, h: 340}, calendar: {w: 430, h: 390}}

const IS_PANEL = typeof window !== 'undefined' && new URLSearchParams(window.location.search).has('panel')
const PREFS_KEY = 'xstar-todo-prefs'
const CLIENT_ID = `todo-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`

const pad = (n: number) => String(n).padStart(2, '0')
export const toISO = (date: Date) => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
export const todayISO = () => toISO(new Date())
export const offsetISO = (days: number) => {
  const d = new Date()
  d.setHours(12, 0, 0, 0)
  d.setDate(d.getDate() + days)
  return toISO(d)
}
export const parseISO = (iso: string | null | undefined): Date | null => {
  if (!iso) return null
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(iso))
  if (!match) return null
  const d = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]), 12)
  return toISO(d) === iso ? d : null
}
export const isValidISO = (iso: string | null | undefined) => !!parseISO(iso)
export const dayDiff = (iso: string | null | undefined): number | null => {
  const a = parseISO(iso), b = parseISO(todayISO())
  return a && b ? Math.round((a.getTime() - b.getTime()) / 86400000) : null
}
export const fmtDate = (iso: string | null | undefined) => {
  const d = parseISO(iso)
  return d ? `${d.getMonth() + 1}月${d.getDate()}日` : ''
}
export const fmtFullDate = (iso: string | null | undefined) => {
  const d = parseISO(iso)
  return d ? `${d.getFullYear()}年${d.getMonth() + 1}月${d.getDate()}日` : ''
}
export const nowISO = () => new Date().toISOString()
let uidSeq = 0
export const uid = (prefix: string) => `${prefix}-${Date.now().toString(36)}-${(++uidSeq).toString(36)}${Math.random().toString(36).slice(2, 5)}`
export const safeColor = (value: unknown) => /^#[0-9a-fA-F]{6}$/.test(String(value || '')) ? String(value) : '#94a3b8'
export const startOfMonth = (date: Date) => new Date(date.getFullYear(), date.getMonth(), 1)
const clampNumber = (value: number, min: number, max: number) => Math.min(Math.max(value, min), Math.max(min, max))
const isRecord = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value)

/* Old versions bundled sample projects/tasks. Strip only those known records so
 * upgraded profiles start clean without touching user-created data. */
const LEGACY_SAMPLE_PROJECTS = new Set(['p-xstar', 'p-life'])
const LEGACY_SAMPLE_TASKS = new Set(Array.from({length: 19}, (_, i) => `t-${i + 1}`))
function stripLegacySampleData(raw: Record<string, unknown>): {value: Record<string, unknown>; changed: boolean} {
  if (!Array.isArray(raw.projects) || !Array.isArray(raw.todos)) return {value: raw, changed: false}
  const hasProject = raw.projects.some(p => isRecord(p) && LEGACY_SAMPLE_PROJECTS.has(String(p.id || '')))
  const hasTask = raw.todos.some(t => isRecord(t) && LEGACY_SAMPLE_TASKS.has(String(t.id || '')))
  if (!hasProject && !hasTask) return {value: raw, changed: false}
  const todos = raw.todos.filter(t => !(isRecord(t) && LEGACY_SAMPLE_TASKS.has(String(t.id || ''))))
  const referenced = new Set(todos.map(t => isRecord(t) ? String(t.projectId || '') : ''))
  const projects = raw.projects.filter(p => {
    if (!isRecord(p)) return true
    const id = String(p.id || '')
    return !(LEGACY_SAMPLE_PROJECTS.has(id) && !referenced.has(id))
  })
  const remainingIds = new Set(projects.map(p => isRecord(p) ? String(p.id || '') : ''))
  const removedIds = new Set([...LEGACY_SAMPLE_PROJECTS].filter(id => !remainingIds.has(id)))
  const widgets = Array.isArray(raw.widgets) ? raw.widgets.map(w => {
    if (!isRecord(w) || !removedIds.has(String(w.projectId || ''))) return w
    return {...w, projectId: w.type === 'board' ? 'inbox' : 'all'}
  }) : raw.widgets
  return {value: {...raw, projects, todos, widgets}, changed: true}
}

/* ============================================================
 * 示例数据（每个项目拥有独立状态）
 * ============================================================ */
const DEFAULT_STATUS_DEFS = [
  {name: '待办', color: '#60a5fa', isDone: false},
  {name: '进行中', color: '#f59e0b', isDone: false},
  {name: '已完成', color: '#34d399', isDone: true},
]
const defaultStatuses = (): TodoStatus[] => DEFAULT_STATUS_DEFS.map(def => ({id: uid('s'), ...def}))
const defaultInbox = (): TodoProject => ({
  id: 'inbox',
  name: '收件箱',
  color: '#38bdf8',
  statuses: defaultStatuses(),
})

export function emptyTodoData(): TodoData {
  const projects = [defaultInbox()]
  return {projects, todos: [], widgets: defaultWidgets(projects)}
}

export function defaultWidgets(projects: TodoProject[]): TodoWidget[] {
  const widgets: TodoWidget[] = [{id: 'w-list', type: 'list', projectId: 'all'}]
  const project = projects.find(p => p.id === 'p-xstar') || projects.find(p => p.id !== 'inbox') || projects[0]
  if (project) widgets.push({id: 'w-board', type: 'board', projectId: project.id})
  return widgets
}

/* ============================================================
 * 桌面卡片布局
 * ============================================================ */
export function widgetMaxZ(widgets?: TodoWidget[]) {
  return (widgets || data.widgets).reduce((max, w) => Math.max(max, Number(w.z) || 0), 0)
}
export function findWidgetSpot(type: TodoWidget['type'], others: TodoWidget[]) {
  const vw = window.innerWidth, vh = window.innerHeight
  const min = CARD_MIN_SIZE[type] || CARD_MIN_SIZE.list
  const def = CARD_DEFAULT_SIZE[type] || CARD_DEFAULT_SIZE.list
  const marginX = 24, top = 84, bottom = 92, gap = 14
  const availW = Math.max(min.w, vw - marginX * 2)
  const availH = Math.max(min.h, vh - top - bottom)
  const w = Math.min(def.w, availW)
  const h = Math.min(def.h, availH)
  const maxX = Math.max(8, vw - w - marginX)
  const minX = Math.min(marginX, maxX)
  const maxY = Math.max(8, vh - h - bottom)
  const minY = Math.min(top, maxY)
  const placed = others.filter(o => ['x', 'y', 'w', 'h'].every(k => Number.isFinite(Number(o[k as keyof TodoWidget]))))
  const overlaps = (x: number, y: number) => placed.some(o => {
    const ox = Number(o.x), oy = Number(o.y), ow = Number(o.w), oh = Number(o.h)
    return x < ox + ow + gap && x + w + gap > ox && y < oy + oh + gap && y + h + gap > oy
  })
  const xs: number[] = []
  const step = Math.max(120, w + gap)
  for (let x = Math.round(maxX); x >= minX - 0.5; x -= step) xs.push(Math.max(minX, Math.round(x)))
  if (!xs.includes(minX)) xs.push(minX)
  for (const x of xs) {
    for (let y = Math.round(minY); y <= maxY + 0.5; y += 28) {
      const yy = Math.min(Math.round(y), Math.round(maxY))
      if (!overlaps(x, yy)) return {x, y: yy, w: Math.round(w), h: Math.round(h)}
    }
  }
  const last = placed[placed.length - 1]
  const fallbackX = last ? clampNumber(Number(last.x) + 24, 8, Math.max(8, vw - w - 8)) : maxX
  const fallbackY = last ? clampNumber(Number(last.y) + 24, 8, Math.max(8, vh - h - 8)) : minY
  return {x: Math.round(fallbackX), y: Math.round(fallbackY), w: Math.round(w), h: Math.round(h)}
}
export function clampWidgetRect(card: TodoWidget) {
  const min = CARD_MIN_SIZE[card.type] || CARD_MIN_SIZE.list
  const def = CARD_DEFAULT_SIZE[card.type] || CARD_DEFAULT_SIZE.list
  const vw = window.innerWidth, vh = window.innerHeight
  const w = clampNumber(Number(card.w) || def.w, min.w, Math.max(min.w, vw - 16))
  const h = clampNumber(Number(card.h) || def.h, min.h, Math.max(min.h, vh - 16))
  const x = clampNumber(Number(card.x) || 0, 8, Math.max(8, vw - w - 8))
  const y = clampNumber(Number(card.y) || 0, 8, Math.max(8, vh - h - 8))
  const next = {x: Math.round(x), y: Math.round(y), w: Math.round(w), h: Math.round(h)}
  const changed = next.x !== card.x || next.y !== card.y || next.w !== card.w || next.h !== card.h
  Object.assign(card, next)
  return changed
}

/* Shared mode on a secondary monitor keeps per-monitor widget overrides in
 * scoped storage. The shared todo document stays untouched so clamping or
 * dragging on a smaller screen never corrupts the primary desktop layout. */
const SHARED_LAYOUT_KEY = 'xstar-todo-widget-layout'
type WidgetRect = {x: number; y: number; w: number; h: number}
const sharedWidgetLayout = reactive<Record<string, WidgetRect>>({})
let sharedLayoutScope: string | null = null

function sharedLayoutActive() {
  return !IS_PANEL && isSharedSecondaryScope()
}

export function loadSharedWidgetLayout() {
  if (IS_PANEL) return
  const scope = getMonitorScope()
  if (sharedLayoutScope === scope) return
  sharedLayoutScope = scope
  for (const id of Object.keys(sharedWidgetLayout)) delete sharedWidgetLayout[id]
  if (!scope) return
  try {
    const raw = scopedStorageGet(SHARED_LAYOUT_KEY)
    if (!raw) return
    const parsed: unknown = JSON.parse(raw)
    if (!isRecord(parsed)) return
    for (const [id, value] of Object.entries(parsed)) {
      if (!isRecord(value)) continue
      const x = Number(value.x), y = Number(value.y), w = Number(value.w), h = Number(value.h)
      if ([x, y, w, h].every(Number.isFinite) && w > 0 && h > 0) sharedWidgetLayout[id] = {x, y, w, h}
    }
  } catch { /* ignore malformed local layout */ }
}

function persistSharedWidgetLayout() {
  if (IS_PANEL || !getMonitorScope()) return
  try { scopedStorageSet(SHARED_LAYOUT_KEY, JSON.stringify(sharedWidgetLayout)) } catch { /* ignore */ }
}

export function widgetDisplayRect(card: TodoWidget): WidgetRect {
  const min = CARD_MIN_SIZE[card.type] || CARD_MIN_SIZE.list
  const def = CARD_DEFAULT_SIZE[card.type] || CARD_DEFAULT_SIZE.list
  let x = Number(card.x), y = Number(card.y), w = Number(card.w), h = Number(card.h)
  if (![x, y, w, h].every(Number.isFinite)) {
    w = def.w; h = def.h; x = 24; y = 84
  }
  if (sharedLayoutActive()) {
    const override = sharedWidgetLayout[card.id]
    if (override) {
      x = override.x; y = override.y; w = override.w; h = override.h
    } else {
      const vw = window.innerWidth, vh = window.innerHeight
      w = clampNumber(w || def.w, min.w, Math.max(min.w, vw - 16))
      h = clampNumber(h || def.h, min.h, Math.max(min.h, vh - 16))
      x = clampNumber(x, 8, Math.max(8, vw - w - 8))
      y = clampNumber(y, 8, Math.max(8, vh - h - 8))
    }
  }
  return {x: Math.round(x), y: Math.round(y), w: Math.round(w), h: Math.round(h)}
}

export function setWidgetDisplayRect(card: TodoWidget, next: Partial<WidgetRect>, persist = false) {
  if (sharedLayoutActive()) {
    const base = widgetDisplayRect(card)
    sharedWidgetLayout[card.id] = {
      x: Math.round(next.x ?? base.x), y: Math.round(next.y ?? base.y),
      w: Math.round(next.w ?? base.w), h: Math.round(next.h ?? base.h),
    }
    if (persist) persistSharedWidgetLayout()
    return
  }
  if (next.x !== undefined) card.x = next.x
  if (next.y !== undefined) card.y = next.y
  if (next.w !== undefined) card.w = next.w
  if (next.h !== undefined) card.h = next.h
}

export function persistSharedWidgetDisplay() {
  if (sharedLayoutActive()) persistSharedWidgetLayout()
}

export function isSharedWidgetLayout() {
  return sharedLayoutActive()
}

function normalizeWidgets(projects: TodoProject[], rawWidgets: unknown, assignLayout: boolean): {widgets: TodoWidget[]; layoutChanged: boolean} {
  const source = Array.isArray(rawWidgets) ? rawWidgets : defaultWidgets(projects)
  const fallbackBoard = projects.some(p => p.id === 'inbox') ? 'inbox' : (projects[0]?.id || 'inbox')
  const seen = new Set<string>()
  const widgets: TodoWidget[] = []
  for (const item of source) {
    if (!isRecord(item)) continue
    const id = String(item.id || '')
    const type = item.type === 'board' ? 'board' : item.type === 'calendar' ? 'calendar' : item.type === 'list' ? 'list' : null
    if (!id || !type || seen.has(id)) continue
    seen.add(id)
    let projectId = String(item.projectId ?? 'all')
    if (type === 'board') {
      if (!projects.some(p => p.id === projectId)) projectId = fallbackBoard
    } else if (projectId !== 'all' && !projects.some(p => p.id === projectId)) {
      projectId = 'all'
    }
    const card: TodoWidget = {id, type, projectId}
    if (type === 'calendar') card.range = item.range === 'week' ? 'week' : 'month'
    if (['x', 'y', 'w', 'h'].every(key => Number.isFinite(Number(item[key])))) {
      card.x = Number(item.x); card.y = Number(item.y); card.w = Number(item.w); card.h = Number(item.h)
      if (Number.isFinite(Number(item.z))) card.z = Number(item.z)
    }
    widgets.push(card)
  }
  let layoutChanged = false
  if (assignLayout) {
    const placed: TodoWidget[] = []
    let maxZ = 0
    const sharedSecondary = sharedLayoutActive()
    for (const card of widgets) {
      // Widgets owned by another desktop keep their saved coordinates intact;
      // this window's smaller/larger work area must not clamp them.
      if (!isCardVisible(`todo:${card.id}`)) continue
      const hasRect = ['x', 'y', 'w', 'h'].every(key => Number.isFinite(Number(card[key as keyof TodoWidget])))
      if (!hasRect) {
        Object.assign(card, findWidgetSpot(card.type, placed))
        if (!sharedSecondary) layoutChanged = true
      } else if (!sharedSecondary && clampWidgetRect(card)) {
        layoutChanged = true
      }
      if (!Number.isFinite(Number(card.z))) {
        card.z = maxZ + 1
        layoutChanged = true
      }
      maxZ = Math.max(maxZ, Number(card.z) || 0)
      placed.push(card)
    }
  }
  return {widgets, layoutChanged}
}

export function clampAllWidgets(): boolean {
  if (IS_PANEL || sharedLayoutActive()) return false
  let changed = false
  for (const card of data.widgets) {
    if (!isCardVisible(`todo:${card.id}`)) continue
    if (['x', 'y', 'w', 'h'].every(key => Number.isFinite(Number(card[key as keyof TodoWidget])))) {
      if (clampWidgetRect(card)) changed = true
    }
  }
  return changed
}

export function sanitizeWidgets(assignLayout = !IS_PANEL): boolean {
  const result = normalizeWidgets(data.projects, data.widgets, assignLayout)
  data.widgets = result.widgets
  return result.layoutChanged
}

/* ============================================================
 * 状态与持久化
 * ============================================================ */
const data = reactive<TodoData>({projects: [], todos: [], widgets: []})
const loaded = ref(false)
const modal = ref<TodoModal | null>(null)
const confirm = ref<TodoConfirm | null>(null)
const manageProjectId = ref('inbox')
const manageCardId = ref<string | null>(null)
const defaultSyncConfig = (): TodoSyncConfig => ({
  repo: '', branch: 'main', path: 'xstar-todos.json', configured: false, has_token: false, last_sync_at: 0,
})
export const todoSync = reactive({
  config: defaultSyncConfig(),
  busy: false,
  saving: false,
  testing: false,
})
export const todoSyncConflict = ref<TodoSyncConflict | null>(null)

function loadPrefs(): {view?: TodoView; filter?: string} {
  try {
    const prefs = JSON.parse(localStorage.getItem(PREFS_KEY) || 'null')
    return isRecord(prefs) ? prefs as {view?: TodoView; filter?: string} : {}
  } catch {
    return {}
  }
}
const initialPrefs = loadPrefs()
export const todoUi = reactive({
  view: (['board', 'list', 'calendar'].includes(String(initialPrefs.view)) ? initialPrefs.view : 'board') as TodoView,
  filter: initialPrefs.filter || 'all',
  search: '',
  calMonth: startOfMonth(new Date()),
})
export const todoLoading = loaded

function persistPrefs() {
  try {
    localStorage.setItem(PREFS_KEY, JSON.stringify({view: todoUi.view, filter: todoUi.filter}))
  } catch { /* 偏好保存失败不影响使用 */ }
}
export function setTodoView(view: TodoView) {
  if (!['board', 'list', 'calendar'].includes(view)) return
  todoUi.view = view
  persistPrefs()
}
export function setTodoFilter(id: string) {
  todoUi.filter = id === 'all' || data.projects.some(p => p.id === id) ? id : 'all'
  persistPrefs()
}
export function ensureUiValid() {
  if (todoUi.filter !== 'all' && !data.projects.some(p => p.id === todoUi.filter)) {
    todoUi.filter = 'all'
    persistPrefs()
  }
  if (!data.projects.some(p => p.id === manageProjectId.value)) manageProjectId.value = 'inbox'
  if (manageCardId.value && !data.widgets.some(w => w.id === manageCardId.value)) manageCardId.value = data.widgets[0]?.id || null
}
export function applyTodoRoute(index?: string) {
  todoUi.search = ''
  if (!index) return
  try {
    const parsed: unknown = JSON.parse(index)
    if (!isRecord(parsed)) return
    const view = typeof parsed.view === 'string' ? parsed.view : ''
    if (['board', 'list', 'calendar'].includes(view)) todoUi.view = view as TodoView
    if (typeof parsed.filter === 'string' && parsed.filter) todoUi.filter = parsed.filter
    persistPrefs()
  } catch { /* ignore malformed route */ }
}

function snapshot(): TodoData {
  return JSON.parse(JSON.stringify({projects: data.projects, todos: data.todos, widgets: data.widgets})) as TodoData
}

function applyData(next: TodoData) {
  data.projects = next.projects
  data.todos = next.todos
  data.widgets = next.widgets
}

let listenerReady = false
let loadTask: Promise<void> | null = null
let saveChain: Promise<unknown> = Promise.resolve()

async function startTodoSync() {
  if (listenerReady) return
  listenerReady = true
  await listen<{state: unknown; origin?: string | null}>('todo-changed', event => {
    const payload = event.payload
    if (!payload || payload.origin === CLIENT_ID) return
    const next = normalizeLoaded(payload.state)
    applyData(next.data)
    ensureUiValid()
    if (!IS_PANEL && next.layoutChanged) void saveTodo()
  })
}

export function saveTodo(): Promise<void> {
  const state = snapshot()
  const run = saveChain.catch(() => {}).then(() => invoke('save_todo_state', {state, origin: CLIENT_ID}))
  saveChain = run.catch(() => {})
  return run.then(() => {}, error => {
    toast(`保存失败：${String(error)}`)
  })
}

export function flushTodoSaves(): Promise<void> {
  return saveChain.then(() => {}, () => {})
}

export function loadTodo(force = false): Promise<void> {
  if (loaded.value && !force) return Promise.resolve()
  if (loadTask) return loadTask
  const task = (async () => {
    modal.value = null
    confirm.value = null
    await startTodoSync()
    const raw = await invoke<unknown>('get_todo_state')
    if (raw == null) {
      const fresh = emptyTodoData()
      const layout = normalizeWidgets(fresh.projects, fresh.widgets, !IS_PANEL)
      applyData({projects: fresh.projects, todos: fresh.todos, widgets: layout.widgets})
      ensureUiValid()
      await invoke('save_todo_state', {state: snapshot(), origin: CLIENT_ID})
      loaded.value = true
    } else {
      const next = normalizeLoaded(raw)
      applyData(next.data)
      ensureUiValid()
      loaded.value = true
      if (next.layoutChanged) await saveTodo()
    }
  })().finally(() => {
    loadTask = null
  })
  loadTask = task
  return task
}

function normalizeLoaded(input: unknown): {data: TodoData; layoutChanged: boolean} {
  if (!isRecord(input) || !Array.isArray(input.projects) || !Array.isArray(input.todos)) {
    const fresh = emptyTodoData()
    const layout = normalizeWidgets(fresh.projects, fresh.widgets, !IS_PANEL)
    return {data: {projects: fresh.projects, todos: fresh.todos, widgets: layout.widgets}, layoutChanged: layout.layoutChanged}
  }
  const cleaned = stripLegacySampleData(input)
  const raw = cleaned.value
  const projects: TodoProject[] = []
  const seenProjects = new Set<string>()
  for (const p of raw.projects as unknown[]) {
    if (!isRecord(p)) continue
    const id = String(p.id || ''), name = String(p.name || '').trim()
    if (!id || seenProjects.has(id) || !name || name.length > 24 || !Array.isArray(p.statuses)) continue
    const statuses: TodoStatus[] = []
    const seenStatuses = new Set<string>()
    for (const s of p.statuses) {
      if (!isRecord(s)) continue
      const sid = String(s.id || ''), sname = String(s.name || '').trim()
      if (!sid || seenStatuses.has(sid) || !sname || sname.length > 16) continue
      seenStatuses.add(sid)
      statuses.push({id: sid, name: sname, color: safeColor(s.color), isDone: !!s.isDone})
    }
    if (!statuses.some(s => s.isDone) || !statuses.some(s => !s.isDone)) continue
    seenProjects.add(id)
    const project: TodoProject = {id, name, color: safeColor(p.color), statuses}
    if (typeof p.createdAt === 'string') project.createdAt = p.createdAt
    projects.push(project)
  }
  if (!projects.some(p => p.id === 'inbox')) projects.unshift(defaultInbox())
  if (!projects.length) {
    const fresh = emptyTodoData()
    const layout = normalizeWidgets(fresh.projects, fresh.widgets, !IS_PANEL)
    return {data: {projects: fresh.projects, todos: fresh.todos, widgets: layout.widgets}, layoutChanged: layout.layoutChanged || cleaned.changed}
  }
  const projectMap = new Map(projects.map(p => [p.id, p]))
  const todos: TodoTask[] = []
  const seenTasks = new Set<string>()
  for (const t of raw.todos as unknown[]) {
    if (!isRecord(t)) continue
    const id = String(t.id || '')
    const title = String(t.title || '').trim()
    if (!id || seenTasks.has(id) || !title || title.length > 120) continue
    const project = projectMap.get(String(t.projectId || ''))
    const status = project?.statuses.find(s => s.id === String(t.statusId || ''))
    if (!project || !status) continue
    const due = t.dueDate == null || t.dueDate === '' ? null : String(t.dueDate)
    if (due && !isValidISO(due)) continue
    const start = t.startDate == null || t.startDate === '' ? null : (isValidISO(String(t.startDate)) ? String(t.startDate) : null)
    const priority = (typeof t.priority === 'string' && t.priority in PRIORITIES ? t.priority : 'none') as TodoPriority
    const previous = typeof t.previousStatusId === 'string' && project.statuses.some(s => s.id === t.previousStatusId && !s.isDone)
      ? t.previousStatusId
      : (status.isDone ? (project.statuses.find(s => !s.isDone)?.id ?? null) : null)
    seenTasks.add(id)
    todos.push({
      id,
      title,
      notes: String(t.notes ?? '').slice(0, 1000),
      projectId: project.id,
      statusId: status.id,
      priority,
      startDate: start,
      dueDate: due,
      position: Number.isFinite(Number(t.position)) ? Number(t.position) : 0,
      previousStatusId: previous,
      createdAt: typeof t.createdAt === 'string' ? t.createdAt : nowISO(),
      updatedAt: typeof t.updatedAt === 'string' ? t.updatedAt : nowISO(),
    })
  }
  const layout = normalizeWidgets(projects, raw.widgets, !IS_PANEL)
  return {data: {projects, todos, widgets: layout.widgets}, layoutChanged: layout.layoutChanged || cleaned.changed}
}

/* ============================================================
 * 查询辅助
 * ============================================================ */
export const projectById = (id: string | null | undefined) => data.projects.find(p => p.id === id)
export const statusOf = (task: TodoTask | null | undefined) => {
  const project = projectById(task?.projectId)
  return project?.statuses.find(s => s.id === task?.statusId)
}
export const firstOpenStatus = (project: TodoProject | undefined) => project?.statuses.find(s => !s.isDone) || project?.statuses[0]
export const doneStatus = (project: TodoProject | undefined) => project?.statuses.find(s => s.isDone)
export const isTaskDone = (task: TodoTask) => !!statusOf(task)?.isDone
export const widgetById = (id: string | null | undefined) => data.widgets.find(w => w.id === id)
export const findTask = (id: string | null | undefined) => data.todos.find(t => t.id === id)
export const matchesSearch = (task: TodoTask) => {
  const q = todoUi.search.trim().toLowerCase()
  if (!q) return true
  return `${task.title || ''}\n${task.notes || ''}`.toLowerCase().includes(q)
}
export const columnTasks = (projectId: string, statusId: string) => data.todos
  .filter(t => t.projectId === projectId && t.statusId === statusId)
  .sort((a, b) => (Number(a.position) || 0) - (Number(b.position) || 0) || String(a.createdAt).localeCompare(String(b.createdAt)))
export const maxPosition = (projectId: string, statusId: string) => data.todos
  .filter(t => t.projectId === projectId && t.statusId === statusId)
  .reduce((max, t) => Math.max(max, Number(t.position) || 0), -1) + 1
export const computeStats = () => {
  const open = data.todos.filter(t => !isTaskDone(t))
  const overdue = open.filter(t => t.dueDate && dayDiff(t.dueDate)! < 0)
  return {total: data.todos.length, open: open.length, overdue: overdue.length, done: data.todos.length - open.length}
}
export const sortWidgetTasks = (a: TodoTask, b: TodoTask) => {
  const da = a.dueDate ? dayDiff(a.dueDate)! : Infinity
  const db = b.dueDate ? dayDiff(b.dueDate)! : Infinity
  if (da !== db) return da - db
  const pa = PRIORITY_RANK[a.priority] ?? 0, pb = PRIORITY_RANK[b.priority] ?? 0
  if (pa !== pb) return pb - pa
  return (Number(a.position) || 0) - (Number(b.position) || 0)
}
export function dueInfo(task: TodoTask, done: boolean): {label: string; cls: string} | null {
  if (!task.dueDate) return null
  const diff = dayDiff(task.dueDate)
  if (diff == null) return null
  const label = done
    ? fmtDate(task.dueDate)
    : diff < 0 ? `逾期 ${-diff} 天` : diff === 0 ? '今天' : diff === 1 ? '明天' : fmtDate(task.dueDate)
  const cls = !done && diff < 0 ? 'overdue' : !done && diff <= 1 ? 'soon' : ''
  return {label, cls}
}
export function dueTextShort(task: TodoTask, done: boolean): string {
  if (!task.dueDate) return ''
  const info = dueInfo(task, done)
  return info?.label || ''
}
export function priorityLabel(key: unknown) {
  return PRIORITIES[(typeof key === 'string' && key in PRIORITIES ? key : 'none') as TodoPriority]?.label || '无'
}
export function describeWidget(card: TodoWidget) {
  if (card.type === 'board') {
    const project = projectById(card.projectId)
    return {
      icon: 'board' as const,
      title: project ? project.name : '项目泳道',
      subtitle: project ? `项目泳道 · ${project.statuses.length} 条状态` : '项目泳道',
    }
  }
  const project = card.projectId !== 'all' ? projectById(card.projectId) : null
  if (card.type === 'calendar') {
    return {
      icon: 'calendar' as const,
      title: '待办日历',
      subtitle: `${project ? `项目范围 · ${project.name}` : '全部项目'} · ${card.range === 'week' ? '周视图' : '月视图'}`,
    }
  }
  return {
    icon: 'list' as const,
    title: '待办列表',
    subtitle: project ? `项目范围 · ${project.name}` : '全部项目',
  }
}
export const manageProject = computed(() => projectById(manageProjectId.value))
export const manageCard = computed(() => widgetById(manageCardId.value))

/* ============================================================
 * 弹窗 / 确认框
 * ============================================================ */
export function closeModal() {
  modal.value = null
}
export function askConfirm(options: Partial<TodoConfirm> & {title: string; message: string; onConfirm: () => void}) {
  confirm.value = {
    title: options.title,
    message: options.message,
    confirmLabel: options.confirmLabel || '确定',
    icon: options.icon || 'trash',
    danger: options.danger ?? true,
    onConfirm: options.onConfirm,
  }
}
export function resolveConfirm(run: boolean) {
  const current = confirm.value
  confirm.value = null
  if (run && current) current.onConfirm()
}

/* ============================================================
 * 任务操作
 * ============================================================ */
export function openTaskEditor(taskId: string | null = null, prefill: {projectId?: string; statusId?: string; startDate?: string; dueDate?: string} = {}) {
  const task = taskId ? findTask(taskId) : null
  if (taskId && !task) return
  let projectId = task?.projectId || prefill.projectId || (todoUi.filter !== 'all' ? todoUi.filter : 'inbox')
  if (!projectById(projectId)) projectId = 'inbox'
  const project = projectById(projectId) || data.projects[0]
  if (!project) {
    toast('请先创建一个项目')
    return
  }
  let statusId = task?.statusId || prefill.statusId
  if (!statusId || !project.statuses.some(s => s.id === statusId)) statusId = firstOpenStatus(project)?.id || project.statuses[0]?.id || ''
  modal.value = {
    type: 'task',
    taskId: task?.id || null,
    draft: {
      title: task?.title || '',
      notes: task?.notes || '',
      projectId: project.id,
      statusId,
      priority: (task?.priority && task.priority in PRIORITIES ? task.priority : 'none') as TodoPriority,
      startDate: task?.startDate || prefill.startDate || '',
      dueDate: task?.dueDate || prefill.dueDate || '',
    },
  }
}
export function syncDraftStatus(draft: TaskDraft) {
  const project = projectById(draft.projectId)
  if (!project) return
  let wasDone = false
  for (const p of data.projects) {
    const s = p.statuses.find(item => item.id === draft.statusId)
    if (s) { wasDone = s.isDone; break }
  }
  const target = project.statuses.find(s => s.isDone === wasDone) || firstOpenStatus(project) || project.statuses[0]
  if (target) draft.statusId = target.id
}
export function saveTask(taskId: string | null, draft: TaskDraft): boolean {
  const title = draft.title.trim()
  if (!title) {
    toast('请输入任务标题')
    return false
  }
  if (title.length > 120) {
    toast('标题不能超过 120 个字符')
    return false
  }
  const project = projectById(draft.projectId)
  const status = project?.statuses.find(s => s.id === draft.statusId)
  if (!project || !status) {
    toast('请选择有效的项目和状态')
    return false
  }
  const startRaw = draft.startDate.trim()
  const dueRaw = draft.dueDate.trim()
  if (startRaw && !isValidISO(startRaw)) {
    toast('开始日期格式不正确')
    return false
  }
  if (dueRaw && !isValidISO(dueRaw)) {
    toast('截止日期格式不正确')
    return false
  }
  if (startRaw && dueRaw && startRaw > dueRaw) {
    toast('开始日期不能晚于截止日期')
    return false
  }
  const priority: TodoPriority = draft.priority in PRIORITIES ? draft.priority : 'none'
  const notes = draft.notes.trim().slice(0, 1000)
  if (taskId) {
    const task = findTask(taskId)
    if (!task) {
      toast('任务不存在，可能已经被删除')
      closeModal()
      return false
    }
    const oldProject = projectById(task.projectId)
    const oldStatus = oldProject?.statuses.find(s => s.id === task.statusId)
    const moved = task.projectId !== project.id || task.statusId !== status.id
    const nextPosition = moved ? maxPosition(project.id, status.id) : task.position
    if (status.isDone) {
      if (!oldStatus?.isDone && oldProject?.id === project.id) {
        task.previousStatusId = oldStatus?.id ?? project.statuses.find(s => !s.isDone)?.id ?? null
      } else if (!project.statuses.some(s => s.id === task.previousStatusId && !s.isDone)) {
        task.previousStatusId = project.statuses.find(s => !s.isDone)?.id ?? null
      }
    } else {
      task.previousStatusId = null
    }
    task.title = title
    task.notes = notes
    task.projectId = project.id
    task.statusId = status.id
    task.priority = priority
    task.startDate = startRaw || null
    task.dueDate = dueRaw || null
    if (moved) task.position = nextPosition
    task.updatedAt = nowISO()
    closeModal()
    void saveTodo()
    toast('任务已更新')
  } else {
    data.todos.push({
      id: uid('t'),
      title,
      notes,
      projectId: project.id,
      statusId: status.id,
      priority,
      startDate: startRaw || null,
      dueDate: dueRaw || null,
      position: maxPosition(project.id, status.id),
      previousStatusId: status.isDone ? (project.statuses.find(s => !s.isDone)?.id ?? null) : null,
      createdAt: nowISO(),
      updatedAt: nowISO(),
    })
    closeModal()
    void saveTodo()
    toast(`已添加到「${project.name} · ${status.name}」`)
  }
  return true
}
export function toggleTask(taskId: string) {
  const task = findTask(taskId)
  if (!task) return
  const project = projectById(task.projectId)
  if (!project) return
  const status = statusOf(task)
  const done = doneStatus(project)
  const open = firstOpenStatus(project)
  if (!done || !open || done.id === open.id) {
    toast('请先在「项目与状态」中保留普通状态和完成状态')
    return
  }
  if (status?.isDone) {
    const previous = project.statuses.find(s => s.id === task.previousStatusId && !s.isDone) || open
    task.statusId = previous.id
    task.previousStatusId = null
    task.position = maxPosition(task.projectId, task.statusId)
    toast(`已恢复为「${previous.name}」`)
  } else {
    task.previousStatusId = task.statusId
    task.statusId = done.id
    task.position = maxPosition(task.projectId, done.id)
    toast('已完成')
  }
  task.updatedAt = nowISO()
  void saveTodo()
}
export function deleteTask(taskId: string) {
  const task = findTask(taskId)
  if (!task) return
  askConfirm({
    title: '删除任务',
    message: `删除任务「${task.title}」？删除后无法恢复。`,
    confirmLabel: '删除任务',
    onConfirm: () => {
      data.todos = data.todos.filter(t => t.id !== taskId)
      closeModal()
      void saveTodo()
      toast('任务已删除')
    },
  })
}
export function moveTask(taskId: string, targetProjectId: string, targetStatusId: string, beforeId?: string | null): boolean {
  const task = findTask(taskId)
  const target = projectById(targetProjectId)
  const targetStatus = target?.statuses.find(s => s.id === targetStatusId)
  if (!task || !target || !targetStatus) return false
  if (task.projectId === target.id && task.statusId === targetStatus.id) {
    // 同列排序也走这里
  }
  const oldStatus = statusOf(task)
  const oldDone = !!oldStatus?.isDone
  if (targetStatus.isDone) {
    if (!oldDone && task.projectId === target.id) {
      task.previousStatusId = oldStatus?.id ?? target.statuses.find(s => !s.isDone)?.id ?? null
    } else if (!target.statuses.some(s => s.id === task.previousStatusId && !s.isDone)) {
      task.previousStatusId = target.statuses.find(s => !s.isDone)?.id ?? null
    }
  } else {
    task.previousStatusId = null
  }
  task.projectId = target.id
  task.statusId = targetStatus.id
  task.updatedAt = nowISO()
  const column = columnTasks(target.id, targetStatus.id).filter(t => t.id !== task.id)
  let index = beforeId ? column.findIndex(t => t.id === beforeId) : -1
  if (index < 0) index = column.length
  column.splice(index, 0, task)
  column.forEach((t, i) => { t.position = i })
  void saveTodo()
  return true
}
export function setTaskDue(taskId: string, date: string | null) {
  const task = findTask(taskId)
  if (!task) return
  if (date && !isValidISO(date)) return
  if (date && task.dueDate === date) return
  if (!date && !task.dueDate) return
  task.dueDate = date
  task.updatedAt = nowISO()
  void saveTodo()
  toast(date ? `已改期到 ${fmtDate(date)}` : '已清除截止日期')
}
export function quickAdd(title: string, projectId: string): boolean {
  const value = title.trim()
  if (!value) {
    toast('请输入待办内容')
    return false
  }
  if (value.length > 120) {
    toast('标题不能超过 120 个字符')
    return false
  }
  const project = projectById(projectId) || projectById('inbox')
  const status = firstOpenStatus(project)
  if (!project || !status) {
    toast('项目缺少可用状态')
    return false
  }
  data.todos.push({
    id: uid('t'),
    title: value,
    notes: '',
    projectId: project.id,
    statusId: status.id,
    priority: 'none',
    startDate: null,
    dueDate: null,
    position: maxPosition(project.id, status.id),
    previousStatusId: null,
    createdAt: nowISO(),
    updatedAt: nowISO(),
  })
  void saveTodo()
  return true
}

/* ============================================================
 * 项目与状态管理
 * ============================================================ */
export function openProjectManager(projectId: string | null = null) {
  let nextId = projectId || manageProjectId.value || 'inbox'
  if (!projectById(nextId)) nextId = todoUi.filter !== 'all' && projectById(todoUi.filter) ? todoUi.filter : (data.projects[0]?.id || 'inbox')
  manageProjectId.value = nextId
  if (!projectById(manageProjectId.value)) manageProjectId.value = data.projects[0]?.id || ''
  modal.value = {type: 'projects'}
}
export function selectManageProject(id: string) {
  if (projectById(id)) manageProjectId.value = id
}
export function addProject(name: string): boolean {
  const value = name.trim()
  if (!value) {
    toast('请输入项目名称')
    return false
  }
  if (value.length > 24) {
    toast('项目名称不能超过 24 个字符')
    return false
  }
  if (data.projects.some(p => p.name.trim().toLowerCase() === value.toLowerCase())) {
    toast('已存在同名项目')
    return false
  }
  const project: TodoProject = {
    id: uid('p'),
    name: value,
    color: PALETTE[data.projects.length % PALETTE.length],
    statuses: defaultStatuses(),
    createdAt: nowISO(),
  }
  data.projects.push(project)
  manageProjectId.value = project.id
  void saveTodo()
  toast(`已创建项目「${value}」，包含 ${project.statuses.length} 个默认状态`)
  return true
}
export function renameProject(name: string): boolean {
  const project = projectById(manageProjectId.value)
  if (!project) return false
  const value = name.trim()
  if (!value || value.length > 24) {
    toast('项目名称不能为空且不超过 24 个字符')
    return false
  }
  if (data.projects.some(p => p.id !== project.id && p.name.trim().toLowerCase() === value.toLowerCase())) {
    toast('已存在同名项目')
    return false
  }
  if (value === project.name) return true
  project.name = value
  void saveTodo()
  return true
}
export function setProjectColor(hex: string) {
  const project = projectById(manageProjectId.value)
  if (!project) return
  project.color = safeColor(hex)
  void saveTodo()
}
export function addStatus() {
  const project = projectById(manageProjectId.value)
  if (!project) return
  let base = '新状态', index = 1, name = base
  const names = new Set(project.statuses.map(s => s.name.trim().toLowerCase()))
  while (names.has(name.toLowerCase())) name = `${base} ${++index}`
  project.statuses.push({
    id: uid('s'),
    name,
    color: PALETTE[(project.statuses.length * 2 + 1) % PALETTE.length],
    isDone: false,
  })
  void saveTodo()
}
export function moveStatus(statusId: string, dir: number) {
  const project = projectById(manageProjectId.value)
  if (!project) return
  const index = project.statuses.findIndex(s => s.id === statusId)
  const next = index + dir
  if (index < 0 || next < 0 || next >= project.statuses.length) return
  const [status] = project.statuses.splice(index, 1)
  project.statuses.splice(next, 0, status)
  void saveTodo()
}
export function renameStatus(statusId: string, name: string): boolean {
  const project = projectById(manageProjectId.value)
  const status = project?.statuses.find(s => s.id === statusId)
  if (!project || !status) return false
  const value = name.trim()
  if (!value || value.length > 16) {
    toast('状态名称不能为空且不超过 16 个字符')
    return false
  }
  if (project.statuses.some(s => s.id !== status.id && s.name.trim().toLowerCase() === value.toLowerCase())) {
    toast('同一项目下状态名称不能重复')
    return false
  }
  if (value === status.name) return true
  status.name = value
  void saveTodo()
  return true
}
export function setStatusColor(statusId: string, hex: string) {
  const project = projectById(manageProjectId.value)
  const status = project?.statuses.find(s => s.id === statusId)
  if (!status) return
  status.color = safeColor(hex)
  void saveTodo()
}
export function setDoneStatus(statusId: string): boolean {
  const project = projectById(manageProjectId.value)
  if (!project) return false
  const target = project.statuses.find(s => s.id === statusId)
  if (!target) return false
  if (!target.isDone && !project.statuses.some(s => !s.isDone && s.id !== statusId)) {
    toast('每个项目至少保留一个普通状态')
    return false
  }
  if (target.isDone) return true
  project.statuses.forEach(s => { s.isDone = s.id === statusId })
  data.todos.forEach(task => {
    if (task.projectId === project.id && task.previousStatusId && !project.statuses.some(s => s.id === task.previousStatusId && !s.isDone)) {
      task.previousStatusId = project.statuses.find(s => !s.isDone)?.id || null
    }
  })
  void saveTodo()
  return true
}
export function deleteStatus(statusId: string) {
  const project = projectById(manageProjectId.value)
  if (!project) return
  const status = project.statuses.find(s => s.id === statusId)
  if (!status) return
  const remaining = project.statuses.filter(s => s.id !== statusId)
  if (!remaining.some(s => s.isDone)) {
    toast('每个项目至少保留一个完成状态')
    return
  }
  if (!remaining.some(s => !s.isDone)) {
    toast('每个项目至少保留一个普通状态')
    return
  }
  const fallback = remaining.find(s => s.isDone === status.isDone) || remaining[0]
  const affected = data.todos.filter(t => t.projectId === project.id && t.statusId === statusId)
  const runDelete = () => {
    affected.forEach(task => {
      task.statusId = fallback.id
      if (fallback.isDone) {
        if (!status.isDone) task.previousStatusId = remaining.find(s => !s.isDone)?.id || null
        else if (!remaining.some(s => s.id === task.previousStatusId && !s.isDone)) task.previousStatusId = remaining.find(s => !s.isDone)?.id || null
      } else {
        task.previousStatusId = null
      }
      task.updatedAt = nowISO()
    })
    project.statuses = remaining
    void saveTodo()
    toast(`已删除状态「${status.name}」`)
  }
  if (affected.length) {
    askConfirm({
      title: '删除状态',
      message: `状态「${status.name}」下有 ${affected.length} 个任务，删除后会迁移到「${fallback.name}」。继续吗？`,
      confirmLabel: '删除状态',
      onConfirm: runDelete,
    })
  } else {
    runDelete()
  }
}
export function deleteProject(projectId: string) {
  const project = projectById(projectId)
  if (!project) return
  if (project.id === 'inbox') {
    toast('收件箱是默认项目，不能删除')
    return
  }
  const inbox = projectById('inbox')
  const inboxOpen = firstOpenStatus(inbox)
  const inboxDone = doneStatus(inbox)
  if (!inboxOpen || !inboxDone || inboxOpen.id === inboxDone.id) {
    toast('默认收件箱状态异常，无法迁移任务')
    return
  }
  const affected = data.todos.filter(t => t.projectId === project.id)
  const message = affected.length
    ? `删除项目「${project.name}」？其中 ${affected.length} 个任务会迁移到「收件箱」。`
    : `删除项目「${project.name}」？此操作不可撤销。`
  askConfirm({
    title: '删除项目',
    message,
    confirmLabel: '删除项目',
    onConfirm: () => {
      let nextOpen = maxPosition('inbox', inboxOpen.id)
      let nextDone = maxPosition('inbox', inboxDone.id)
      affected.forEach(task => {
        const status = statusOf(task)
        task.projectId = 'inbox'
        if (status?.isDone) {
          task.statusId = inboxDone.id
          task.previousStatusId = inboxOpen.id
          task.position = nextDone++
        } else {
          task.statusId = inboxOpen.id
          task.previousStatusId = null
          task.position = nextOpen++
        }
        task.updatedAt = nowISO()
      })
      data.projects = data.projects.filter(p => p.id !== project.id)
      data.widgets.forEach(card => {
        if (card.type === 'board' && card.projectId === project.id) card.projectId = 'inbox'
        else if (card.projectId === project.id) card.projectId = 'all'
      })
      if (todoUi.filter === project.id) todoUi.filter = 'all'
      manageProjectId.value = 'inbox'
      manageCardId.value = data.widgets[0]?.id || null
      void saveTodo()
      persistPrefs()
      toast(`已删除项目「${project.name}」`)
    },
  })
}
/* ============================================================
 * 桌面卡片管理
 * ============================================================ */
export function openCardManager(cardId: string | null = null) {
  let selectedId = cardId || manageCardId.value || data.widgets[0]?.id || null
  if (selectedId && !widgetById(selectedId)) selectedId = data.widgets[0]?.id || null
  manageCardId.value = selectedId
  modal.value = {type: 'cards'}
}
export function selectManageCard(cardId: string) {
  if (widgetById(cardId)) manageCardId.value = cardId
}
export function addWidget(type: TodoWidget['type'] = 'list', projectId?: string): TodoWidget {
  const kind: TodoWidget['type'] = type === 'board' ? 'board' : type === 'calendar' ? 'calendar' : 'list'
  const spot = IS_PANEL ? {} : findWidgetSpot(kind, data.widgets)
  let resolvedProject = 'all'
  if (kind === 'board') {
    const fallback = data.projects.some(p => p.id === 'inbox') ? 'inbox' : (data.projects[0]?.id || 'inbox')
    resolvedProject = projectId && data.projects.some(p => p.id === projectId) ? projectId : fallback
  } else if (projectId && (projectId === 'all' || data.projects.some(p => p.id === projectId))) {
    resolvedProject = projectId
  }
  const card: TodoWidget = {
    id: uid('w'),
    type: kind,
    projectId: resolvedProject,
    ...spot,
    ...(IS_PANEL ? {} : {z: widgetMaxZ() + 1}),
  }
  if (kind === 'calendar') card.range = 'month'
  data.widgets.push(card)
  manageCardId.value = card.id
  void saveTodo()
  return card
}
export function addCardFromPage() {
  addWidget()
  toast('已添加桌面卡片')
}
export function resetCardLayout(cardId: string) {
  const card = widgetById(cardId)
  if (!card) return
  if (IS_PANEL) {
    delete card.x; delete card.y; delete card.w; delete card.h; delete card.z
  } else {
    const others = data.widgets.filter(w => w.id !== cardId)
    const spot = findWidgetSpot(card.type, others)
    Object.assign(card, spot, {z: widgetMaxZ() + 1})
  }
  void saveTodo()
  toast('已重置卡片位置和大小')
}
export function setCardType(type: TodoWidget['type']) {
  const card = widgetById(manageCardId.value)
  if (!card || !['list', 'board', 'calendar'].includes(type) || card.type === type) return
  card.type = type
  if (type === 'list') {
    card.projectId = 'all'
  } else if (type === 'board') {
    card.projectId = todoUi.filter !== 'all' && projectById(todoUi.filter) ? todoUi.filter : (data.projects.some(p => p.id === 'inbox') ? 'inbox' : data.projects[0]?.id || 'inbox')
  } else if (card.projectId !== 'all' && !projectById(card.projectId)) {
    card.projectId = 'all'
  }
  if (type === 'calendar') card.range = card.range === 'week' ? 'week' : 'month'
  else delete card.range
  const min = CARD_MIN_SIZE[type]
  if (!Number.isFinite(Number(card.w)) || Number(card.w) < min.w) card.w = min.w
  if (!Number.isFinite(Number(card.h)) || Number(card.h) < min.h) card.h = min.h
  if (!IS_PANEL) {
    if (type === 'board' && Number(card.w) < CARD_DEFAULT_SIZE.board.w) {
      const available = window.innerWidth - Number(card.x || 0) - 8
      card.w = Math.max(min.w, Math.min(CARD_DEFAULT_SIZE.board.w, available))
    }
    clampWidgetRect(card)
  }
  void saveTodo()
}
export function setCardProject(projectId: string) {
  const card = widgetById(manageCardId.value)
  if (!card) return
  if (card.type === 'board') {
    card.projectId = projectById(projectId) ? projectId : (data.projects.some(p => p.id === 'inbox') ? 'inbox' : (data.projects[0]?.id || 'inbox'))
  } else {
    card.projectId = projectId === 'all' || projectById(projectId) ? projectId : 'all'
  }
  void saveTodo()
}
export function setCardRange(range: TodoCalendarRange, cardId?: string) {
  const card = cardId ? widgetById(cardId) : manageCard.value
  if (!card || card.type !== 'calendar') return
  card.range = range === 'week' ? 'week' : 'month'
  void saveTodo()
}
export function removeWidget(cardId: string): boolean {
  const card = widgetById(cardId)
  if (!card) return false
  data.widgets = data.widgets.filter(w => w.id !== cardId)
  if (manageCardId.value === cardId) manageCardId.value = data.widgets[0]?.id || null
  void saveTodo()
  return true
}
export function deleteCard(cardId: string) {
  const card = widgetById(cardId)
  if (!card) return
  const info = describeWidget(card)
  askConfirm({
    title: '删除卡片',
    message: `从桌面移除「${info.title}」卡片？不会删除任何任务数据。`,
    confirmLabel: '删除卡片',
    onConfirm: () => {
      if (removeWidget(cardId)) toast('已移除桌面卡片')
    },
  })
}
export function bringCardToFront(cardId: string) {
  const card = widgetById(cardId)
  if (!card) return
  const top = widgetMaxZ()
  if ((Number(card.z) || 0) >= top) return
  card.z = top + 1
  void saveTodo()
}
export function prepareOpenCard(cardId: string): string | null {
  const card = widgetById(cardId)
  if (!card) return null
  todoUi.search = ''
  if (card.type === 'board') {
    todoUi.view = 'board'
    todoUi.filter = projectById(card.projectId) ? card.projectId : 'all'
  } else if (card.type === 'calendar') {
    todoUi.view = 'calendar'
    todoUi.filter = card.projectId !== 'all' && projectById(card.projectId) ? card.projectId : 'all'
  } else {
    todoUi.view = 'list'
    todoUi.filter = card.projectId !== 'all' && projectById(card.projectId) ? card.projectId : 'all'
  }
  persistPrefs()
  return JSON.stringify({view: todoUi.view, filter: todoUi.filter})
}

/* ============================================================
 * 导入 / 导出
 * ============================================================ */
export async function exportTodos() {
  const payload = {
    format: 'xstar.todo',
    version: 1,
    exportedAt: nowISO(),
    projects: JSON.parse(JSON.stringify(data.projects)) as TodoProject[],
    todos: JSON.parse(JSON.stringify(data.todos)) as TodoTask[],
    widgets: JSON.parse(JSON.stringify(data.widgets)) as TodoWidget[],
  }
  try {
    const path = await invoke<string | null>('export_todo_file', {
      data: JSON.stringify(payload, null, 2),
      filename: `xstar-todos-${todayISO().replaceAll('-', '')}.json`,
    })
    if (path) toast(`已导出 ${data.projects.length} 个项目、${data.todos.length} 个任务`)
  } catch (error) {
    toast(`导出失败：${String(error)}`)
  }
}
export async function importTodos() {
  let text: string | null
  try {
    text = await invoke<string | null>('import_todo_file')
  } catch (error) {
    toast(`导入失败：${String(error)}`)
    return
  }
  if (text == null) return
  let parsed: unknown
  try {
    parsed = JSON.parse(text)
  } catch {
    toast('导入失败：文件不是有效的 JSON')
    return
  }
  const result = validateImport(parsed)
  if (!result.ok) {
    toast(`导入失败：${result.error}`)
    return
  }
  modal.value = {type: 'import', data: result.data}
}
export function validateImport(input: unknown): {ok: true; data: TodoImportData} | {ok: false; error: string} {
  if (!isRecord(input)) return {ok: false, error: '文件内容格式不正确'}
  if (input.format !== 'xstar.todo') return {ok: false, error: '不是 XStar 待办导出文件'}
  if (input.version !== 1) return {ok: false, error: '不支持的导出文件版本'}
  if (!Array.isArray(input.projects) || !Array.isArray(input.todos)) return {ok: false, error: '缺少项目或任务列表'}
  if (input.projects.length > 100) return {ok: false, error: '项目数量超过限制（100）'}
  if (input.todos.length > 2000) return {ok: false, error: '任务数量超过限制（2000）'}
  const projects: TodoProject[] = []
  const projectIds = new Set<string>()
  const statusIds = new Set<string>()
  for (const raw of input.projects) {
    if (!isRecord(raw)) return {ok: false, error: '项目数据无效'}
    const id = String(raw.id || ''), name = String(raw.name || '').trim()
    if (!id || projectIds.has(id)) return {ok: false, error: '项目 ID 缺失或重复'}
    if (!name || name.length > 24) return {ok: false, error: '项目名称无效或超过 24 个字符'}
    if (!Array.isArray(raw.statuses) || !raw.statuses.length || raw.statuses.length > 20) return {ok: false, error: `项目「${name}」的状态无效`}
    const statuses: TodoStatus[] = []
    const localStatusIds = new Set<string>()
    for (const rawStatus of raw.statuses) {
      if (!isRecord(rawStatus)) return {ok: false, error: '状态数据无效'}
      const sid = String(rawStatus.id || ''), sname = String(rawStatus.name || '').trim()
      if (!sid || localStatusIds.has(sid) || statusIds.has(sid)) return {ok: false, error: `项目「${name}」的状态 ID 缺失或重复`}
      if (!sname || sname.length > 16) return {ok: false, error: '状态名称无效或超过 16 个字符'}
      localStatusIds.add(sid)
      statusIds.add(sid)
      statuses.push({id: sid, name: sname, color: safeColor(rawStatus.color), isDone: !!rawStatus.isDone})
    }
    if (!statuses.some(s => s.isDone) || !statuses.some(s => !s.isDone)) {
      return {ok: false, error: `项目「${name}」需要至少一个普通状态和一个完成状态`}
    }
    const project: TodoProject = {id, name, color: safeColor(raw.color), statuses}
    if (typeof raw.createdAt === 'string') project.createdAt = raw.createdAt
    projects.push(project)
    projectIds.add(id)
  }
  const projectMap = new Map(projects.map(p => [p.id, p]))
  const todos: TodoTask[] = []
  const taskIds = new Set<string>()
  for (const t of input.todos) {
    if (!isRecord(t)) return {ok: false, error: '任务数据无效'}
    const id = String(t.id || ''), title = String(t.title || '').trim()
    if (!id || taskIds.has(id)) return {ok: false, error: '任务 ID 缺失或重复'}
    if (!title || title.length > 120) return {ok: false, error: '任务标题为空或超过 120 个字符'}
    const project = projectMap.get(String(t.projectId || ''))
    if (!project) return {ok: false, error: `任务「${title}」引用了不存在的项目`}
    const status = project.statuses.find(s => s.id === String(t.statusId || ''))
    if (!status) return {ok: false, error: `任务「${title}」引用了不属于该项目状态`}
    const start = t.startDate == null || t.startDate === '' ? null : String(t.startDate)
    if (start && !isValidISO(start)) return {ok: false, error: `任务「${title}」的开始日期无效`}
    const due = t.dueDate == null || t.dueDate === '' ? null : String(t.dueDate)
    if (due && !isValidISO(due)) return {ok: false, error: `任务「${title}」的截止日期无效`}
    if (start && due && start > due) return {ok: false, error: `任务「${title}」的开始日期晚于截止日期`}
    const priority = (typeof t.priority === 'string' && t.priority in PRIORITIES ? t.priority : 'none') as TodoPriority
    const previousStatusId = status.isDone
      ? (typeof t.previousStatusId === 'string' && project.statuses.some(s => s.id === t.previousStatusId && !s.isDone)
        ? t.previousStatusId
        : (project.statuses.find(s => !s.isDone)?.id ?? null))
      : null
    todos.push({
      id,
      title,
      notes: String(t.notes ?? '').slice(0, 1000),
      projectId: project.id,
      statusId: status.id,
      priority,
      startDate: start,
      dueDate: due,
      position: Number.isFinite(Number(t.position)) ? Number(t.position) : 0,
      previousStatusId,
      createdAt: typeof t.createdAt === 'string' ? t.createdAt : nowISO(),
      updatedAt: typeof t.updatedAt === 'string' ? t.updatedAt : nowISO(),
    })
    taskIds.add(id)
  }
  let widgets: TodoWidget[] | null = null
  if (input.widgets !== undefined) {
    if (!Array.isArray(input.widgets)) return {ok: false, error: '桌面卡片数据无效'}
    if (input.widgets.length > 50) return {ok: false, error: '桌面卡片数量超过限制（50）'}
    widgets = []
    const widgetIds = new Set<string>()
    const fallbackBoard = projectMap.has('inbox') ? 'inbox' : (projects[0]?.id || 'inbox')
    for (const w of input.widgets) {
      if (!isRecord(w)) return {ok: false, error: '桌面卡片数据无效'}
      const wid = String(w.id || '')
      const type = w.type === 'board' ? 'board' : w.type === 'calendar' ? 'calendar' : w.type === 'list' ? 'list' : null
      if (!wid || widgetIds.has(wid)) return {ok: false, error: '桌面卡片 ID 缺失或重复'}
      if (!type) return {ok: false, error: '桌面卡片类型无效'}
      if (w.range !== undefined && w.range !== 'month' && w.range !== 'week') return {ok: false, error: '桌面卡片日历视图无效'}
      widgetIds.add(wid)
      let projectId = String(w.projectId ?? 'all')
      if (type === 'board') {
        if (!projectMap.has(projectId)) projectId = fallbackBoard
      } else if (projectId !== 'all' && !projectMap.has(projectId)) {
        projectId = 'all'
      }
      const entry: TodoWidget = {id: wid, type, projectId}
      if (type === 'calendar') entry.range = w.range === 'week' ? 'week' : 'month'
      if (['x', 'y', 'w', 'h'].every(key => Number.isFinite(Number(w[key])))) {
        entry.x = Number(w.x)
        entry.y = Number(w.y)
        entry.w = Number(w.w)
        entry.h = Number(w.h)
        if (Number.isFinite(Number(w.z))) entry.z = Number(w.z)
      }
      widgets.push(entry)
    }
  }
  return {ok: true, data: {projects, todos, widgets}}
}
export function applyImport(mode: 'replace' | 'append') {
  if (modal.value?.type !== 'import') return
  const payload = modal.value.data
  if (mode === 'replace') {
    const projects = payload.projects.map(p => ({...p, statuses: p.statuses.map(s => ({...s}))}))
    if (!projects.some(p => p.id === 'inbox')) projects.unshift(defaultInbox())
    const widgets = payload.widgets
      ? payload.widgets.map(w => ({...w}))
      : [{id: uid('w'), type: 'list' as const, projectId: 'all'}]
    const layout = normalizeWidgets(projects, widgets, !IS_PANEL)
    applyData({projects, todos: payload.todos.map(t => ({...t})), widgets: layout.widgets})
    todoUi.filter = 'all'
    manageProjectId.value = 'inbox'
    manageCardId.value = layout.widgets[0]?.id || null
    if (!IS_PANEL && layout.layoutChanged) {
      // layout 已在 normalizeWidgets 中赋值，直接保存即可
    }
  } else {
    const nameSet = new Set(data.projects.map(p => p.name.trim().toLowerCase()))
    const projectMap = new Map<string, string>()
    const statusMap = new Map<string, string>()
    const addedProjects = payload.projects.map(p => {
      let attempt = 0
      let name = p.name
      while (nameSet.has(name.toLowerCase())) {
        const suffix = attempt === 0 ? '（导入）' : `（导入${attempt + 1}）`
        name = `${p.name.slice(0, Math.max(1, 24 - suffix.length))}${suffix}`
        attempt++
      }
      nameSet.add(name.toLowerCase())
      const pid = uid('p')
      projectMap.set(p.id, pid)
      const statuses = p.statuses.map(s => {
        const sid = uid('s')
        statusMap.set(s.id, sid)
        return {...s, id: sid}
      })
      return {...p, id: pid, name, statuses}
    })
    const addedTodos = payload.todos.map(t => ({
      ...t,
      id: uid('t'),
      projectId: projectMap.get(t.projectId) || 'inbox',
      statusId: statusMap.get(t.statusId) || '',
      previousStatusId: t.previousStatusId && statusMap.has(t.previousStatusId) ? statusMap.get(t.previousStatusId) ?? null : null,
    }))
    data.projects.push(...addedProjects)
    data.todos.push(...addedTodos)
    if (payload.widgets?.length) {
      const fallback = data.projects.some(p => p.id === 'inbox') ? 'inbox' : (data.projects[0]?.id || 'inbox')
      const addedWidgets: TodoWidget[] = payload.widgets.map(w => {
        let projectId = w.projectId
        if (w.type === 'board') {
          projectId = projectMap.get(projectId) || fallback
        } else if (projectId !== 'all') {
          projectId = projectMap.get(projectId) || 'all'
        }
        return {id: uid('w'), type: w.type, projectId, ...(w.type === 'calendar' ? {range: w.range === 'week' ? 'week' as const : 'month' as const} : {})}
      })
      data.widgets.push(...addedWidgets)
    }
  }
  const info = `${payload.projects.length} 个项目、${payload.todos.length} 个任务`
  todoUi.search = ''
  ensureUiValid()
  closeModal()
  persistPrefs()
  void saveTodo()
  toast(`已${mode === 'replace' ? '替换' : '追加'}导入 ${info}`)
}

/* ============================================================
 * GitHub 同步
 * ============================================================ */
function syncPayload(): TodoSyncState {
  const snap = snapshot()
  return {projects: snap.projects, todos: snap.todos}
}
function applySyncConfig(config: TodoSyncConfig) {
  todoSync.config = {...defaultSyncConfig(), ...config}
}
export async function loadSyncConfig(): Promise<TodoSyncConfig> {
  const config = await invoke<TodoSyncConfig>('todo_sync_get_config')
  applySyncConfig(config)
  return config
}
export async function openSyncSettings() {
  try {
    await loadSyncConfig()
  } catch (error) {
    toast(`读取同步设置失败：${String(error)}`)
  }
  todoSyncConflict.value = null
  modal.value = {type: 'sync'}
}
export async function saveSyncSettings(token: string, repo: string, branch: string, path: string): Promise<TodoSyncConfig> {
  if (todoSync.saving) throw new Error('正在保存同步设置')
  todoSync.saving = true
  try {
    const config = await invoke<TodoSyncConfig>('todo_sync_save_config', {
      token: token.trim() || null, repo, branch, path,
    })
    applySyncConfig(config)
    todoSyncConflict.value = null
    return config
  } finally {
    todoSync.saving = false
  }
}
export async function testSyncConnection(token: string, repo: string, branch: string, path: string): Promise<string> {
  return invoke<string>('todo_sync_test_connection', {
    token: token.trim() || null, repo, branch, path,
  })
}
function applyRemoteSyncData(remote: TodoSyncState) {
  const next = normalizeLoaded({
    projects: remote.projects,
    todos: remote.todos,
    widgets: JSON.parse(JSON.stringify(data.widgets)),
  })
  applyData(next.data)
  ensureUiValid()
  persistPrefs()
}
async function finishSyncDownload(outcome: TodoSyncOutcome) {
  if (!outcome.data) throw new Error('云端同步数据为空')
  applyRemoteSyncData(outcome.data)
  await saveTodo()
  const config = await invoke<TodoSyncConfig>('todo_sync_mark_synced', {
    state: syncPayload(),
    sha: outcome.sha || '',
  })
  applySyncConfig(config)
}
export async function syncTodoNow(): Promise<TodoSyncOutcome['action'] | 'error' | 'busy'> {
  if (todoSync.busy) return 'busy'
  todoSync.busy = true
  try {
    const outcome = await invoke<TodoSyncOutcome>('todo_sync_run', {state: syncPayload()})
    if (outcome.action === 'downloaded') {
      await finishSyncDownload(outcome)
      toast('已从 GitHub 下载最新待办')
    } else if (outcome.action === 'uploaded') {
      await loadSyncConfig()
      toast('已将本地待办上传到 GitHub')
    } else if (outcome.action === 'up_to_date') {
      await loadSyncConfig()
      toast('待办数据已是最新')
    } else if (outcome.action === 'conflict') {
      await loadSyncConfig()
      todoSyncConflict.value = {remoteExportedAt: outcome.remote_exported_at}
      modal.value = {type: 'sync'}
      toast('云端与本地都有修改，请选择同步方向')
    }
    return outcome.action
  } catch (error) {
    toast(`同步失败：${String(error)}`)
    return 'error'
  } finally {
    todoSync.busy = false
  }
}
export async function uploadTodoLocal(): Promise<boolean> {
  if (todoSync.busy) return false
  todoSync.busy = true
  try {
    await invoke<TodoSyncOutcome>('todo_sync_upload', {state: syncPayload()})
    todoSyncConflict.value = null
    await loadSyncConfig()
    toast('已用本地待办覆盖云端文件')
    return true
  } catch (error) {
    toast(`上传失败：${String(error)}`)
    return false
  } finally {
    todoSync.busy = false
  }
}
export async function downloadTodoRemote(): Promise<boolean> {
  if (todoSync.busy) return false
  todoSync.busy = true
  try {
    const outcome = await invoke<TodoSyncOutcome>('todo_sync_download')
    await finishSyncDownload(outcome)
    todoSyncConflict.value = null
    toast('已用云端待办覆盖本地数据')
    return true
  } catch (error) {
    toast(`下载失败：${String(error)}`)
    return false
  } finally {
    todoSync.busy = false
  }
}

/* ============================================================
 * 统一的组合式入口
 * ============================================================ */
export function useTodo() {
  return {
    data,
    ui: todoUi,
    loaded,
    modal,
    confirm,
    manageProjectId,
    manageCardId,
    manageProject,
    manageCard,
    loadTodo,
    saveTodo,
    flushTodoSaves,
    // 查询
    projectById,
    statusOf,
    firstOpenStatus,
    doneStatus,
    isTaskDone,
    findTask,
    widgetById,
    columnTasks,
    maxPosition,
    computeStats,
    sortWidgetTasks,
    dueInfo,
    dueTextShort,
    priorityLabel,
    describeWidget,
    matchesSearch,
    // 视图/筛选
    setTodoView,
    setTodoFilter,
    applyTodoRoute,
    ensureUiValid,
    // 弹窗
    closeModal,
    askConfirm,
    resolveConfirm,
    // 任务
    openTaskEditor,
    syncDraftStatus,
    saveTask,
    toggleTask,
    deleteTask,
    moveTask,
    setTaskDue,
    quickAdd,
    // 项目
    openProjectManager,
    selectManageProject,
    addProject,
    renameProject,
    setProjectColor,
    addStatus,
    moveStatus,
    renameStatus,
    setStatusColor,
    setDoneStatus,
    deleteStatus,
    deleteProject,
    // 卡片与布局
    openCardManager,
    selectManageCard,
    addWidget,
    addCardFromPage,
    resetCardLayout,
    setCardType,
    setCardProject,
    setCardRange,
    removeWidget,
    deleteCard,
    bringCardToFront,
    prepareOpenCard,
    sanitizeWidgets,
    clampAllWidgets,
    findWidgetSpot,
    widgetMaxZ,
    // 导入导出
    exportTodos,
    importTodos,
    applyImport,
    // GitHub 同步
    sync: todoSync,
    syncConflict: todoSyncConflict,
    loadSyncConfig,
    openSyncSettings,
    saveSyncSettings,
    testSyncConnection,
    syncTodoNow,
    uploadTodoLocal,
    downloadTodoRemote,
  }
}
