<script setup lang="ts">
import {computed, onMounted, onUnmounted, reactive, ref} from 'vue'
import {
  ArrowUpRight, CalendarDays, Check, ChevronLeft, ChevronRight, Columns3, Flag, GripVertical, LayoutGrid,
  Plus, Settings2, SquareCheck,
} from 'lucide-vue-next'
import TodoModals from './TodoModals.vue'
import {isCardVisible,isPrimaryCardScope} from './cardScope'
import {
  CARD_DEFAULT_SIZE, CARD_MIN_SIZE, clampAllWidgets, columnTasks, describeWidget, dueInfo, dueTextShort, fmtDate,
  isSharedWidgetLayout, isTaskDone, loadSharedWidgetLayout, persistSharedWidgetDisplay,
  priorityLabel, projectById, setWidgetDisplayRect, sortWidgetTasks, statusOf, toISO, todayISO,
  useTodo, widgetDisplayRect,
  type TodoCalendarRange, type TodoTask, type TodoWidget,
} from './todo'

declare function toast(message: string): void

const props = defineProps<{quiet: boolean}>()
const emit = defineEmits<{
  openPage: [index: string]
  cardMenu: [payload: {id: string; title: string; x: number; y: number}]
}>()

const todo = useTodo()
const {
  data, loaded, loadTodo, saveTodo, flushTodoSaves, bringCardToFront, toggleTask, openTaskEditor,
  moveTask, openCardManager, prepareOpenCard,
  widgetById, setCardRange,
} = todo

const shownWidgets = computed(() => data.widgets.filter(card => isCardVisible(`todo:${card.id}`)))
const loadError = ref('')
const draggingId = ref<string | null>(null)
const resizingId = ref<string | null>(null)

onMounted(() => {
  loadSharedWidgetLayout()
  void loadTodo(true).catch(error => {
    loadError.value = String(error)
    toast(`待办加载失败：${String(error)}`)
  })
  window.addEventListener('resize', onWindowResize)
})

let resizeTimer = 0
function onWindowResize() {
  clearTimeout(resizeTimer)
  resizeTimer = window.setTimeout(() => {
    if (clampAllWidgets()) void saveTodo()
  }, 120)
}

/* ============================================================
 * 桌面卡片：自由拖动 / 调整大小 / 置顶
 * ============================================================ */
type SnapRect = {x: number; y: number; w: number; h: number}
type CardAlignApi = {
  begin(el: Element): void
  end(el?: Element): void
  move(el: Element, rect: SnapRect, options?: {margin?: number; threshold?: number}): {rect: SnapRect}
  resize(el: Element, rect: SnapRect, min: {w: number; h: number}, options?: {margin?: number; threshold?: number}): {rect: SnapRect}
}
const cardAlign = (window as unknown as {xstarCardAlign: CardAlignApi}).xstarCardAlign

type DragState = {
  cardId: string; el: HTMLElement; pointerId: number; px: number; py: number;
  x: number; y: number; w: number; h: number; grabX: number; grabY: number;
}
type ResizeState = {
  cardId: string; el: HTMLElement; pointerId: number; px: number; py: number;
  w: number; h: number; minW: number; minH: number;
}
let cardDrag: DragState | null = null
let cardResize: ResizeState | null = null

function snapRect(card: TodoWidget): SnapRect {
  return widgetDisplayRect(card)
}
function cardZoom(card: TodoWidget, rect: SnapRect) {
  const base = CARD_DEFAULT_SIZE[card.type] || CARD_DEFAULT_SIZE.list
  const min = CARD_MIN_SIZE[card.type] || CARD_MIN_SIZE.list
  const area = Math.sqrt((Math.max(1, rect.w) / base.w) * (Math.max(1, rect.h) / base.h))
  const limit = Math.min(rect.w / min.w, rect.h / min.h)
  return Math.round(Math.min(2.5, Math.max(0.75, Math.min(area, limit))) * 100) / 100
}
function cardStyle(card: TodoWidget) {
  const rect = widgetDisplayRect(card)
  return {
    left: `${rect.x}px`,
    top: `${rect.y}px`,
    width: `${rect.w}px`,
    height: `${rect.h}px`,
    zIndex: 10 + (Number(card.z) || 1),
    '--card-zoom': String(cardZoom(card, rect)),
  }
}
function onCardPointerDown(event: PointerEvent, card: TodoWidget) {
  if (event.button !== 0 || !event.isPrimary) return
  const el = event.currentTarget
  if (!(el instanceof HTMLElement)) return
  bringCardToFront(card.id)
  const target = event.target instanceof Element ? event.target : null
  if (!target) return
  if (target.closest('[data-card-resize]')) {
    startCardResize(event, card, el)
    return
  }
  if (target.closest('.widget-head') && !target.closest('button,a,input,select,textarea')) {
    startCardDrag(event, card, el)
  }
}
function startCardDrag(event: PointerEvent, card: TodoWidget, el: HTMLElement) {
  event.preventDefault()
  const rect = snapRect(card)
  cardDrag = {
    cardId: card.id, el, pointerId: event.pointerId,
    px: event.clientX, py: event.clientY,
    grabX: event.clientX - rect.x, grabY: event.clientY - rect.y,
    ...rect,
  }
  cardAlign.begin(el)
  try { el.setPointerCapture(event.pointerId) } catch { /* ignore */ }
  draggingId.value = card.id
  document.body.classList.add('card-dragging')
  window.addEventListener('pointermove', onCardPointerMove)
  window.addEventListener('pointerup', endCardDrag)
  window.addEventListener('pointercancel', cancelCardDrag)
}
function onCardPointerMove(event: PointerEvent) {
  if (!cardDrag || event.pointerId !== cardDrag.pointerId) return
  const card = widgetById(cardDrag.cardId)
  if (!card) return
  const next = cardAlign.move(cardDrag.el, {
    x: cardDrag.x + event.clientX - cardDrag.px,
    y: cardDrag.y + event.clientY - cardDrag.py,
    w: cardDrag.w, h: cardDrag.h,
  })
  setWidgetDisplayRect(card, {x: next.rect.x, y: next.rect.y})
}
function releaseCardDragHandle(drag: DragState) {
  try {
    if (drag.el.hasPointerCapture(drag.pointerId)) drag.el.releasePointerCapture(drag.pointerId)
  } catch { /* ignore */ }
  drag.el.classList.remove('is-dragging')
  cardAlign.end(drag.el)
  draggingId.value = null
  document.body.classList.remove('card-dragging')
  window.removeEventListener('pointermove', onCardPointerMove)
  window.removeEventListener('pointerup', endCardDrag)
  window.removeEventListener('pointercancel', cancelCardDrag)
}
function cancelCardDrag(event: PointerEvent) {
  if (!cardDrag || event.pointerId !== cardDrag.pointerId) return
  const drag = cardDrag
  const card = widgetById(drag.cardId)
  cardDrag = null
  releaseCardDragHandle(drag)
  if (card) setWidgetDisplayRect(card, {x: drag.x, y: drag.y})
}
function endCardDrag(event: PointerEvent) {
  if (!cardDrag || event.pointerId !== cardDrag.pointerId) return
  const drag = cardDrag
  const card = widgetById(drag.cardId)
  cardDrag = null
  releaseCardDragHandle(drag)
  if (isSharedWidgetLayout()) {
    persistSharedWidgetDisplay()
    return
  }
  const transfer = (window as unknown as {xstarTransferCard?: (payload: unknown) => Promise<{moved: boolean}>}).xstarTransferCard
  if (card && transfer) {
    void (async () => {
      // A pending z-order save from pointerdown still holds the old position;
      // let it land before the backend moves the widget to another desktop.
      await flushTodoSaves()
      try {
        const result = await transfer({
          cardId: `todo:${card.id}`, frameCard: null,
          grabX: drag.grabX, grabY: drag.grabY,
          width: Number(card.w) || drag.w, height: Number(card.h) || drag.h,
          sourceScale: window.devicePixelRatio || 1,
        })
        if (!result?.moved) await saveTodo()
      } catch {
        await saveTodo()
      }
    })()
  } else {
    void flushTodoSaves().then(() => saveTodo())
  }
}
function startCardResize(event: PointerEvent, card: TodoWidget, el: HTMLElement) {
  event.preventDefault()
  event.stopPropagation()
  const min = CARD_MIN_SIZE[card.type] || CARD_MIN_SIZE.list
  const rect = snapRect(card)
  cardResize = {
    cardId: card.id, el, pointerId: event.pointerId,
    px: event.clientX, py: event.clientY,
    w: rect.w, h: rect.h, minW: min.w, minH: min.h,
  }
  cardAlign.begin(el)
  resizingId.value = card.id
  document.body.classList.add('card-resizing')
  window.addEventListener('pointermove', onCardResizeMove)
  window.addEventListener('pointerup', endCardResize)
  window.addEventListener('pointercancel', endCardResize)
}
function onCardResizeMove(event: PointerEvent) {
  if (!cardResize || event.pointerId !== cardResize.pointerId) return
  const card = widgetById(cardResize.cardId)
  if (!card) return
  const current = widgetDisplayRect(card)
  const next = cardAlign.resize(cardResize.el, {
    x: current.x, y: current.y,
    w: cardResize.w + event.clientX - cardResize.px,
    h: cardResize.h + event.clientY - cardResize.py,
  }, {w: cardResize.minW, h: cardResize.minH})
  setWidgetDisplayRect(card, {w: next.rect.w, h: next.rect.h})
}
function endCardResize(event: PointerEvent) {
  if (!cardResize || event.pointerId !== cardResize.pointerId) return
  cardResize.el.classList.remove('is-resizing')
  cardAlign.end(cardResize.el)
  cardResize = null
  resizingId.value = null
  document.body.classList.remove('card-resizing')
  window.removeEventListener('pointermove', onCardResizeMove)
  window.removeEventListener('pointerup', endCardResize)
  window.removeEventListener('pointercancel', endCardResize)
  if (isSharedWidgetLayout()) {
    persistSharedWidgetDisplay()
    return
  }
  void saveTodo()
}

/* ============================================================
 * 桌面卡片内任务拖动（泳道卡片）
 * ============================================================ */
let taskDrag: {taskId: string} | null = null
function onTaskDragStart(event: DragEvent, taskId: string) {
  const el = event.currentTarget as HTMLElement | null
  if (!el) return
  taskDrag = {taskId}
  el.classList.add('dragging')
  if (event.dataTransfer) {
    event.dataTransfer.effectAllowed = 'move'
    try { event.dataTransfer.setData('text/plain', taskId) } catch { /* ignore */ }
  }
}
function clearDragDecor(keep: Element | null = null) {
  document.querySelectorAll('.todo-widget .drop-marker').forEach(marker => {
    if (!keep || !keep.contains(marker)) marker.remove()
  })
  document.querySelectorAll('.todo-widget .status-col.drag-over').forEach(el => {
    if (el !== keep) el.classList.remove('drag-over')
  })
}
function clearTaskDrag() {
  taskDrag = null
  document.querySelectorAll('.todo-widget .drop-marker').forEach(marker => marker.remove())
  document.querySelectorAll('.todo-widget .status-col.drag-over').forEach(el => el.classList.remove('drag-over'))
  document.querySelectorAll('.todo-widget .task-card.dragging').forEach(el => el.classList.remove('dragging'))
}
function onColumnDragOver(event: DragEvent, projectId: string, statusId: string) {
  if (!taskDrag) return
  const column = event.currentTarget
  if (!(column instanceof Element)) return
  event.preventDefault()
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
  clearDragDecor(column)
  column.classList.add('drag-over')
  const body = column.querySelector('.col-body')
  if (!body) return
  let marker = body.querySelector<HTMLElement>('.drop-marker')
  if (!marker) {
    marker = document.createElement('div')
    marker.className = 'drop-marker'
  }
  const cards = [...body.querySelectorAll<HTMLElement>('.task-card:not(.dragging)')]
  const after = cards.find(card => {
    const rect = card.getBoundingClientRect()
    return event.clientY < rect.top + rect.height / 2
  })
  if (after) body.insertBefore(marker, after)
  else body.appendChild(marker)
  void projectId
  void statusId
}
function onColumnDrop(event: DragEvent, projectId: string, statusId: string) {
  if (!taskDrag) return
  const column = event.currentTarget
  if (!(column instanceof Element)) return
  event.preventDefault()
  const marker = column.querySelector('.drop-marker')
  let beforeId: string | null = null
  if (marker) {
    const next = marker.nextElementSibling as HTMLElement | null
    if (next?.dataset?.taskId) beforeId = next.dataset.taskId
  }
  const taskId = taskDrag.taskId
  clearTaskDrag()
  moveTask(taskId, projectId, statusId, beforeId)
}

/* ============================================================
 * 卡片内容辅助
 * ============================================================ */
function scopedProject(card: TodoWidget) {
  return card.projectId !== 'all' ? projectById(card.projectId) : undefined
}
function listOpenTasks(card: TodoWidget) {
  const project = scopedProject(card)
  return data.todos
    .filter(t => (!project || t.projectId === project.id) && !isTaskDone(t))
    .sort(sortWidgetTasks)
}
function listOverdueCount(card: TodoWidget) {
  return listOpenTasks(card).filter(t => t.dueDate && (dueInfo(t, false)?.cls === 'overdue')).length
}
function listAddProjectId(card: TodoWidget) {
  return scopedProject(card)?.id || 'inbox'
}
function boardTasks(projectId: string, statusId: string) {
  return columnTasks(projectId, statusId)
}
function taskDue(task: TodoTask) {
  return dueTextShort(task, false)
}
function taskStart(task: TodoTask) {
  return task.startDate ? fmtDate(task.startDate) : ''
}
function taskOverdue(task: TodoTask) {
  return !!(task.dueDate && dueInfo(task, false)?.cls === 'overdue')
}
function openCard(card: TodoWidget) {
  const route = prepareOpenCard(card.id)
  if (route) emit('openPage', route)
}

/* ============================================================
 * 日历卡片
 * ============================================================ */
const weekdayLabels = ['一', '二', '三', '四', '五', '六', '日']
const calendarAnchors = reactive<Record<string, Date>>({})
type CalendarDayView = {
  iso: string; dayNum: number; weekday: string; other: boolean; today: boolean; weekend: boolean;
  tasks: TodoTask[]; more: number;
}
type CalendarView = {range: TodoCalendarRange; label: string; days: CalendarDayView[]}
function calendarRange(card: TodoWidget): TodoCalendarRange {
  return card.type === 'calendar' && card.range === 'week' ? 'week' : 'month'
}
function calendarAnchor(card: TodoWidget) {
  return calendarAnchors[card.id] instanceof Date ? calendarAnchors[card.id] : new Date()
}
function calendarScopeName(card: TodoWidget) {
  return card.projectId !== 'all' ? (projectById(card.projectId)?.name || '全部项目') : '全部项目'
}
function buildCalendarView(card: TodoWidget): CalendarView {
  const range = calendarRange(card)
  const anchor = calendarAnchor(card)
  const year = anchor.getFullYear(), month = anchor.getMonth(), date = anchor.getDate()
  const today = todayISO()
  const dates: Date[] = []
  let label = ''
  if (range === 'month') {
    const first = new Date(year, month, 1)
    const offset = (first.getDay() + 6) % 7
    const daysInMonth = new Date(year, month + 1, 0).getDate()
    const cells = Math.ceil((offset + daysInMonth) / 7) * 7
    for (let i = 0; i < cells; i++) dates.push(new Date(year, month, 1 - offset + i))
    label = `${year}年${month + 1}月`
  } else {
    const base = new Date(year, month, date)
    const offset = (base.getDay() + 6) % 7
    const start = new Date(year, month, date - offset)
    for (let i = 0; i < 7; i++) dates.push(new Date(start.getFullYear(), start.getMonth(), start.getDate() + i))
    const end = dates[6]
    label = start.getFullYear() !== end.getFullYear()
      ? `${start.getFullYear()}年${start.getMonth() + 1}月${start.getDate()}日 - ${end.getFullYear()}年${end.getMonth() + 1}月${end.getDate()}日`
      : start.getMonth() !== end.getMonth()
        ? `${start.getMonth() + 1}月${start.getDate()}日 - ${end.getMonth() + 1}月${end.getDate()}日`
        : `${start.getMonth() + 1}月${start.getDate()}日 - ${end.getDate()}日`
  }
  const byDate = new Map<string, TodoTask[]>()
  for (const task of data.todos) {
    if (!task.dueDate) continue
    if (card.projectId !== 'all' && task.projectId !== card.projectId) continue
    if (!byDate.has(task.dueDate)) byDate.set(task.dueDate, [])
    byDate.get(task.dueDate)!.push(task)
  }
  for (const list of byDate.values()) {
    list.sort((a, b) => {
      const ad = isTaskDone(a) ? 1 : 0, bd = isTaskDone(b) ? 1 : 0
      if (ad !== bd) return ad - bd
      return sortWidgetTasks(a, b)
    })
  }
  const maxTasks = range === 'week' ? 6 : 3
  return {
    range,
    label,
    days: dates.map((day, index) => {
      const iso = toISO(day)
      const tasks = byDate.get(iso) || []
      return {
        iso,
        dayNum: day.getDate(),
        weekday: weekdayLabels[index % 7],
        other: range === 'month' && day.getMonth() !== month,
        today: iso === today,
        weekend: (day.getDay() + 6) % 7 >= 5,
        tasks: tasks.slice(0, maxTasks),
        more: Math.max(0, tasks.length - maxTasks),
      }
    }),
  }
}
const calendarViews = computed<Record<string, CalendarView>>(() => {
  const views: Record<string, CalendarView> = {}
  for (const card of data.widgets) if (card.type === 'calendar') views[card.id] = buildCalendarView(card)
  return views
})
function moveCalendar(card: TodoWidget, step: number) {
  const anchor = calendarAnchor(card)
  calendarAnchors[card.id] = calendarRange(card) === 'week'
    ? new Date(anchor.getFullYear(), anchor.getMonth(), anchor.getDate() + step * 7)
    : new Date(anchor.getFullYear(), anchor.getMonth() + step, 1)
}
function resetCalendar(card: TodoWidget) {
  calendarAnchors[card.id] = new Date()
}
function changeCalendarRange(card: TodoWidget, range: TodoCalendarRange) {
  setCardRange(range, card.id)
}
function openDayTask(card: TodoWidget, iso: string) {
  const projectId = card.projectId !== 'all' && projectById(card.projectId) ? card.projectId : 'inbox'
  openTaskEditor(null, {dueDate: iso, projectId})
}

onUnmounted(() => {
  window.removeEventListener('resize', onWindowResize)
  clearTimeout(resizeTimer)
  endCardDragCleanup()
})
function endCardDragCleanup() {
  if (cardDrag) {
    cardDrag.el.classList.remove('is-dragging')
    cardDrag = null
  }
  if (cardResize) {
    cardResize.el.classList.remove('is-resizing')
    cardResize = null
  }
  cardAlign.end()
  window.removeEventListener('pointermove', onCardPointerMove)
  window.removeEventListener('pointerup', endCardDrag)
  window.removeEventListener('pointercancel', endCardDrag)
  window.removeEventListener('pointermove', onCardResizeMove)
  window.removeEventListener('pointerup', endCardResize)
  window.removeEventListener('pointercancel', endCardResize)
  document.body.classList.remove('card-dragging', 'card-resizing')
  clearTaskDrag()
}
</script>

<template>
  <div class="todo-app todo-desktop-root">
    <div class="todo-desktop-layer" :class="{quiet: props.quiet}">
      <template v-if="loaded">
        <div v-if="!data.widgets.length && isPrimaryCardScope()" class="desk-empty-hint">
          <LayoutGrid/>
          <div><b>还没有待办卡片</b><small>在开始窗口顶部的「待办管理」→「桌面卡片」中添加列表或项目泳道卡片</small></div>
        </div>
        <section
          v-for="card in shownWidgets" :key="card.id"
          class="todo-widget glass desk-card desk-card-scale"
          :class="[
            `widget-type-${card.type}`,
            {'is-dragging': draggingId === card.id, 'is-resizing': resizingId === card.id},
          ]"
          :style="cardStyle(card)"
          :data-widget-card="card.id"
          :aria-label="card.type === 'board' ? `${projectById(card.projectId)?.name || '项目'}泳道卡片` : card.type === 'calendar' ? '桌面待办日历卡片' : '桌面待办列表卡片'"
          @pointerdown="onCardPointerDown($event, card)"
          @contextmenu.prevent.stop="emit('cardMenu', {id: card.id, title: describeWidget(card).title, x: $event.clientX, y: $event.clientY})"
        >
          <div class="card-fill">
          <template v-if="card.type === 'list'">
            <header class="widget-head" title="按住标题栏拖动卡片，靠近其他卡片时自动对齐">
              <div class="widget-title">
                <span class="icon-badge"><SquareCheck/></span>
                <h3>待办事项</h3>
                <p>
                  <template v-if="scopedProject(card)">{{ scopedProject(card)?.name }} · </template>{{ listOpenTasks(card).length }} 项未完成<template v-if="listOverdueCount(card)"> · <b>{{ listOverdueCount(card) }} 项逾期</b></template>
                </p>
              </div>
              <div class="widget-actions">
                <button type="button" class="icon-btn" title="打开完整待办" aria-label="打开完整待办" @click="openCard(card)"><ArrowUpRight/></button>
                <button type="button" class="icon-btn" title="添加待办（弹框填写表单）" aria-label="添加待办" @click="openTaskEditor(null, {projectId: listAddProjectId(card)})"><Plus/></button>
                <button type="button" class="icon-btn" title="卡片设置" aria-label="卡片设置" @click="openCardManager(card.id)"><Settings2/></button>
              </div>
            </header>
            <div class="widget-list">
              <template v-if="listOpenTasks(card).length">
                <div v-for="task in listOpenTasks(card)" :key="task.id" class="widget-row" @click="openTaskEditor(task.id)">
                  <button type="button" class="task-check" title="标记为已完成" aria-label="标记为已完成" @click.stop="toggleTask(task.id)"><Check/></button>
                  <div class="task-text">
                    <div class="w-title">{{ task.title }}</div>
                    <div class="w-meta">
                      <span v-if="card.projectId === 'all'" class="w-tag"><i :style="{'--c': projectById(task.projectId)?.color || '#94a3b8'}"/>{{ projectById(task.projectId)?.name }}</span>
                      <span class="w-tag"><i :style="{'--c': statusOf(task)?.color || '#94a3b8'}"/>{{ statusOf(task)?.name }}</span>
                      <span v-if="taskStart(task)" class="w-tag">{{ taskStart(task) }} 开始</span>
                      <span v-if="taskDue(task)" class="w-tag" :class="{'w-overdue': taskOverdue(task)}">{{ taskDue(task) }}</span>
                    </div>
                  </div>
                </div>
              </template>
              <div v-else class="widget-empty">
                {{ scopedProject(card) ? `「${scopedProject(card)?.name}」暂无未完成任务` : '暂无待办，点击右上角 + 添加' }}
              </div>
            </div>
            <button type="button" class="card-grip" :data-card-resize="card.id" title="拖动调整卡片大小" aria-label="拖动调整卡片大小"/>
          </template>

          <template v-else-if="card.type === 'board'">
            <header class="widget-head" title="按住标题栏拖动卡片，靠近其他卡片时自动对齐">
              <div class="widget-title">
                <span class="icon-badge board"><Columns3/></span>
                <h3>{{ projectById(card.projectId)?.name }}</h3>
                <p>{{ data.todos.filter(t => t.projectId === card.projectId && !isTaskDone(t)).length }} 项未完成 · {{ data.todos.filter(t => t.projectId === card.projectId).length }} 项</p>
              </div>
              <div class="widget-actions">
                <button type="button" class="icon-btn" title="打开完整泳道图" aria-label="打开完整泳道图" @click="openCard(card)"><ArrowUpRight/></button>
                <button type="button" class="icon-btn" title="新建任务（弹框填写表单）" aria-label="新建任务" @click="openTaskEditor(null, {projectId: card.projectId})"><Plus/></button>
                <button type="button" class="icon-btn" title="卡片设置" aria-label="卡片设置" @click="openCardManager(card.id)"><Settings2/></button>
              </div>
            </header>
            <div class="lane-cols">
              <div
                v-for="status in projectById(card.projectId)?.statuses || []" :key="status.id"
                class="status-col" :class="{'is-done': status.isDone}"
                :style="{'--status-color': status.color}"
                :data-project="card.projectId" :data-status="status.id"
                @dragover="onColumnDragOver($event, card.projectId, status.id)"
                @drop="onColumnDrop($event, card.projectId, status.id)"
              >
                <header class="col-head">
                  <div class="col-title">
                    <span class="status-dot" :style="{'--c': status.color}"/>
                    <span class="col-name">{{ status.name }}</span>
                    <span v-if="status.isDone" class="done-tag">完成</span>
                    <b>{{ boardTasks(card.projectId, status.id).length }}</b>
                  </div>
                  <button type="button" class="icon-btn" :title="`在「${status.name}」新建任务`" :aria-label="`在${status.name}新建任务`" @click="openTaskEditor(null, {projectId: card.projectId, statusId: status.id})"><Plus/></button>
                </header>
                <div class="col-body">
                  <article
                    v-for="task in boardTasks(card.projectId, status.id)" :key="task.id"
                    class="task-card" :class="{done: status.isDone}"
                    :data-task-id="task.id" draggable="true"
                    @dragstart="onTaskDragStart($event, task.id)" @dragend="clearTaskDrag"
                    @click="openTaskEditor(task.id)"
                  >
                    <div class="task-main">
                      <button type="button" class="task-check" :class="{checked: status.isDone}" :title="status.isDone ? '标记为未完成' : '标记为已完成'" :aria-label="status.isDone ? '标记为未完成' : '标记为已完成'" @click.stop="toggleTask(task.id)"><Check/></button>
                      <div class="task-text">
                        <div class="task-title">{{ task.title }}</div>
                        <div class="task-meta">
                          <span v-if="taskStart(task)" class="chip start"><CalendarDays/>{{ taskStart(task) }} 开始</span>
                          <span v-if="dueInfo(task, status.isDone)" class="chip due" :class="dueInfo(task, status.isDone)?.cls"><CalendarDays/>{{ dueInfo(task, status.isDone)?.label }}</span>
                          <span v-if="task.priority !== 'none'" class="chip prio" :class="task.priority"><Flag/>{{ priorityLabel(task.priority) }}</span>
                        </div>
                      </div>
                    </div>
                    <span class="task-grip" aria-hidden="true"><GripVertical/></span>
                  </article>
                  <div v-if="!boardTasks(card.projectId, status.id).length" class="col-empty">{{ status.isDone ? '暂无' : '暂无任务' }}</div>
                </div>
              </div>
            </div>
            <button type="button" class="card-grip" :data-card-resize="card.id" title="拖动调整卡片大小" aria-label="拖动调整卡片大小"/>
          </template>

          <template v-else>
            <header class="widget-head" title="按住标题栏拖动卡片，靠近其他卡片时自动对齐">
              <div class="widget-title">
                <span class="icon-badge board"><CalendarDays/></span>
                <h3>待办日历</h3>
                <p>{{ calendarScopeName(card) }} · {{ calendarViews[card.id]?.range === 'week' ? '周视图' : '月视图' }}</p>
              </div>
              <div class="widget-actions">
                <button type="button" class="icon-btn" title="打开完整日历" aria-label="打开完整日历" @click="openCard(card)"><ArrowUpRight/></button>
                <button type="button" class="icon-btn" title="卡片设置" aria-label="卡片设置" @click="openCardManager(card.id)"><Settings2/></button>
              </div>
            </header>
            <div class="widget-cal-toolbar">
              <div class="widget-cal-nav">
                <button type="button" class="icon-btn" title="上一页" aria-label="上一页" @click="moveCalendar(card, -1)"><ChevronLeft/></button>
                <b class="widget-cal-label">{{ calendarViews[card.id]?.label }}</b>
                <button type="button" class="icon-btn" title="下一页" aria-label="下一页" @click="moveCalendar(card, 1)"><ChevronRight/></button>
                <button type="button" class="widget-cal-today" @click="resetCalendar(card)">今天</button>
              </div>
              <div class="widget-cal-range" role="group" aria-label="日历显示范围">
                <button type="button" :class="{active: calendarRange(card) === 'month'}" :aria-pressed="calendarRange(card) === 'month'" @click="changeCalendarRange(card, 'month')">月</button>
                <button type="button" :class="{active: calendarRange(card) === 'week'}" :aria-pressed="calendarRange(card) === 'week'" @click="changeCalendarRange(card, 'week')">周</button>
              </div>
            </div>
            <div class="widget-cal" :class="`is-${calendarRange(card)}`">
              <div class="widget-cal-weekdays">
                <span v-for="(label, index) in weekdayLabels" :key="label">{{ calendarRange(card) === 'week' ? `周${label}` : label }}</span>
              </div>
              <div class="widget-cal-grid" :class="`is-${calendarRange(card)}`">
                <div
                  v-for="day in calendarViews[card.id]?.days || []" :key="day.iso"
                  class="widget-cal-day" :class="{today: day.today, other: day.other, weekend: day.weekend}"
                  :data-date="day.iso" :title="`双击在 ${fmtDate(day.iso)} 新建任务`"
                  @dblclick="openDayTask(card, day.iso)"
                >
                  <div class="widget-cal-day-head">
                    <span class="widget-cal-daynum">{{ day.dayNum }}</span>
                    <small v-if="calendarRange(card) === 'week'" class="widget-cal-weekday">{{ day.weekday }}</small>
                  </div>
                  <div class="widget-cal-tasks">
                    <button
                      v-for="task in day.tasks" :key="task.id" type="button"
                      class="widget-cal-task" :class="{done: isTaskDone(task)}"
                      :style="{'--pc': projectById(task.projectId)?.color || '#94a3b8'}"
                      :title="`${task.title} · ${projectById(task.projectId)?.name || ''} · ${statusOf(task)?.name || ''}`"
                      @click.stop="openTaskEditor(task.id)" @dblclick.stop
                    ><i aria-hidden="true"/><span>{{ task.title }}</span></button>
                    <span v-if="day.more" class="widget-cal-more">+{{ day.more }}</span>
                  </div>
                </div>
              </div>
            </div>
            <button type="button" class="card-grip" :data-card-resize="card.id" title="拖动调整卡片大小" aria-label="拖动调整卡片大小"/>
          </template>
          </div>
        </section>
      </template>
      <div v-else-if="loadError" class="desk-empty-hint">
        <LayoutGrid/>
        <div><b>待办加载失败</b><small>{{ loadError }}</small></div>
      </div>
    </div>
    <TodoModals/>
  </div>
</template>
