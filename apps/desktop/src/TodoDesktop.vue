<script setup lang="ts">
import {onMounted, onUnmounted, ref} from 'vue'
import {
  ArrowUpRight, CalendarDays, Check, Columns3, Flag, GripVertical, LayoutGrid,
  Plus, Settings2, SquareCheck,
} from 'lucide-vue-next'
import TodoModals from './TodoModals.vue'
import {
  CARD_MIN_SIZE, clampAllWidgets, columnTasks, dueInfo, dueTextShort,
  isTaskDone, priorityLabel, projectById, sortWidgetTasks, statusOf, useTodo,
  type TodoTask, type TodoWidget,
} from './todo'

declare function toast(message: string): void

const props = defineProps<{quiet: boolean}>()
const emit = defineEmits<{openPage: [index: string]}>()

const todo = useTodo()
const {
  data, loaded, loadTodo, saveTodo, bringCardToFront, toggleTask, openTaskEditor,
  moveTask, openCardManager, addCardFromDesktop, prepareOpenCard,
  widgetById,
} = todo

const loadError = ref('')
const draggingId = ref<string | null>(null)
const resizingId = ref<string | null>(null)

onMounted(() => {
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
type DragState = {cardId: string; el: HTMLElement; pointerId: number; px: number; py: number; x: number; y: number}
type ResizeState = {cardId: string; el: HTMLElement; pointerId: number; px: number; py: number; w: number; h: number}
let cardDrag: DragState | null = null
let cardResize: ResizeState | null = null

function cardStyle(card: TodoWidget) {
  return {
    left: `${Math.round(Number(card.x) || 0)}px`,
    top: `${Math.round(Number(card.y) || 0)}px`,
    width: `${Math.round(Number(card.w) || 0)}px`,
    height: `${Math.round(Number(card.h) || 0)}px`,
    zIndex: 10 + (Number(card.z) || 1),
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
  cardDrag = {
    cardId: card.id, el, pointerId: event.pointerId,
    px: event.clientX, py: event.clientY,
    x: Number(card.x) || 0, y: Number(card.y) || 0,
  }
  draggingId.value = card.id
  document.body.classList.add('card-dragging')
  window.addEventListener('pointermove', onCardPointerMove)
  window.addEventListener('pointerup', endCardDrag)
  window.addEventListener('pointercancel', endCardDrag)
}
function onCardPointerMove(event: PointerEvent) {
  if (!cardDrag || event.pointerId !== cardDrag.pointerId) return
  const card = widgetById(cardDrag.cardId)
  if (!card) return
  const maxX = Math.max(8, window.innerWidth - (Number(card.w) || 0) - 8)
  const maxY = Math.max(8, window.innerHeight - (Number(card.h) || 0) - 8)
  const clamp = (v: number, min: number, max: number) => Math.min(Math.max(v, min), Math.max(min, max))
  card.x = Math.round(clamp(cardDrag.x + event.clientX - cardDrag.px, 8, maxX))
  card.y = Math.round(clamp(cardDrag.y + event.clientY - cardDrag.py, 8, maxY))
}
function endCardDrag(event: PointerEvent) {
  if (!cardDrag || event.pointerId !== cardDrag.pointerId) return
  cardDrag.el.classList.remove('is-dragging')
  cardDrag = null
  draggingId.value = null
  document.body.classList.remove('card-dragging')
  window.removeEventListener('pointermove', onCardPointerMove)
  window.removeEventListener('pointerup', endCardDrag)
  window.removeEventListener('pointercancel', endCardDrag)
  void saveTodo()
}
function startCardResize(event: PointerEvent, card: TodoWidget, el: HTMLElement) {
  event.preventDefault()
  event.stopPropagation()
  cardResize = {
    cardId: card.id, el, pointerId: event.pointerId,
    px: event.clientX, py: event.clientY,
    w: Number(card.w) || 0, h: Number(card.h) || 0,
  }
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
  const min = CARD_MIN_SIZE[card.type] || CARD_MIN_SIZE.list
  const maxW = Math.max(min.w, window.innerWidth - (Number(card.x) || 0) - 8)
  const maxH = Math.max(min.h, window.innerHeight - (Number(card.y) || 0) - 8)
  const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), Math.max(lo, hi))
  card.w = Math.round(clamp(cardResize.w + event.clientX - cardResize.px, min.w, maxW))
  card.h = Math.round(clamp(cardResize.h + event.clientY - cardResize.py, min.h, maxH))
}
function endCardResize(event: PointerEvent) {
  if (!cardResize || event.pointerId !== cardResize.pointerId) return
  cardResize.el.classList.remove('is-resizing')
  cardResize = null
  resizingId.value = null
  document.body.classList.remove('card-resizing')
  window.removeEventListener('pointermove', onCardResizeMove)
  window.removeEventListener('pointerup', endCardResize)
  window.removeEventListener('pointercancel', endCardResize)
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
function taskOverdue(task: TodoTask) {
  return !!(task.dueDate && dueInfo(task, false)?.cls === 'overdue')
}
function openCard(card: TodoWidget) {
  const route = prepareOpenCard(card.id)
  if (route) emit('openPage', route)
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
      <div class="todo-desk-bar">
        <button v-if="loaded" type="button" class="todo-desk-add" title="在桌面添加一张待办卡片" @click="addCardFromDesktop">
          <Plus/><span>添加待办卡片</span>
        </button>
      </div>
      <template v-if="loaded">
        <div v-if="!data.widgets.length" class="desk-empty-hint">
          <LayoutGrid/>
          <div><b>还没有待办卡片</b><small>点击右上角「添加待办卡片」创建列表或项目泳道卡片</small></div>
        </div>
        <section
          v-for="card in data.widgets" :key="card.id"
          class="todo-widget glass desk-card"
          :class="[
            `widget-type-${card.type}`,
            {'is-dragging': draggingId === card.id, 'is-resizing': resizingId === card.id},
          ]"
          :style="cardStyle(card)"
          :data-widget-card="card.id"
          :aria-label="card.type === 'board' ? `${projectById(card.projectId)?.name || '项目'}泳道卡片` : '桌面待办列表卡片'"
          @pointerdown="onCardPointerDown($event, card)"
        >
          <template v-if="card.type === 'list'">
            <header class="widget-head" title="按住标题栏拖动卡片">
              <div class="widget-title">
                <span class="icon-badge"><SquareCheck/></span>
                <div>
                  <h3>待办事项</h3>
                  <p>
                    <template v-if="scopedProject(card)">{{ scopedProject(card)?.name }} · </template>{{ listOpenTasks(card).length }} 项未完成<template v-if="listOverdueCount(card)"> · <b>{{ listOverdueCount(card) }} 项逾期</b></template>
                  </p>
                </div>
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
                      <span v-if="taskDue(task)" class="w-tag" :class="{'w-overdue': taskOverdue(task)}">{{ taskDue(task) }}</span>
                    </div>
                  </div>
                </div>
              </template>
              <div v-else class="widget-empty">
                {{ scopedProject(card) ? `「${scopedProject(card)?.name}」暂无未完成任务` : '暂无待办，点击右上角 + 添加' }}
              </div>
            </div>
            <button type="button" class="card-resize" :data-card-resize="card.id" title="拖动调整卡片大小" aria-label="拖动调整卡片大小"/>
          </template>

          <template v-else>
            <header class="widget-head" title="按住标题栏拖动卡片">
              <div class="widget-title">
                <span class="icon-badge board" :style="{'--c': projectById(card.projectId)?.color || '#818cf8'}"><Columns3/></span>
                <div>
                  <h3>{{ projectById(card.projectId)?.name }}</h3>
                  <p>项目泳道 · {{ data.todos.filter(t => t.projectId === card.projectId && !isTaskDone(t)).length }} 项未完成 · {{ data.todos.filter(t => t.projectId === card.projectId).length }} 项</p>
                </div>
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
            <button type="button" class="card-resize" :data-card-resize="card.id" title="拖动调整卡片大小" aria-label="拖动调整卡片大小"/>
          </template>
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
