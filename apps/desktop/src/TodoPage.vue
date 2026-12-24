<script setup lang="ts">
import {computed, nextTick, onMounted, onUnmounted, ref, watch} from 'vue'
import {
  CalendarDays, Check, ChevronLeft, ChevronRight, Columns3, Download, Flag, GripVertical,
  Inbox, Info, LayoutGrid, ListTodo, Pencil, Plus, RefreshCw, Search, Settings2, SquareCheck, Upload,
} from 'lucide-vue-next'
import TodoModals from './TodoModals.vue'
import TodoSelect from './TodoSelect.vue'
import {
  PRIORITY_RANK, dayDiff, fmtDate, fmtFullDate, matchesSearch, startOfMonth, toISO, todayISO, useTodo,
  type TodoStatus, type TodoTask,
} from './todo'

declare function toast(message: string): void

const todo = useTodo()
const {
  data, ui, loaded, loadTodo, computeStats, projectById, statusOf, isTaskDone,
  columnTasks, dueInfo, priorityLabel: prioLabel, openTaskEditor, toggleTask, openCardManager,
  openProjectManager, importTodos, exportTodos, quickAdd, setTodoView, setTodoFilter, moveTask,
  setTaskDue, manageProjectId, sync: todoSync, loadSyncConfig, openSyncSettings, syncTodoNow,
} = todo

const viewRoot = ref<HTMLElement | null>(null)
const quickInput = ref<HTMLInputElement | null>(null)
const quickTitle = ref('')
const quickProjectId = ref('inbox')
const quickProjectOptions = computed(() => data.projects.map(p => ({value: p.id, label: p.name, color: p.color})))
const weekdays = ['周一', '周二', '周三', '周四', '周五', '周六', '周日']

const stats = computed(() => computeStats())
const statsLine = computed(() => {
  const s = stats.value
  return `共 ${s.total} 项 · ${s.open} 项未完成 · ${s.done} 项已完成${s.overdue ? ` · ${s.overdue} 项逾期` : ''}`
})
const filteredProjects = computed(() => data.projects.filter(p => ui.filter === 'all' || p.id === ui.filter))
const searchText = computed(() => ui.search.trim())

onMounted(() => {
  document.addEventListener('dragend', cleanupDrag)
  void loadTodo(true).catch(error => toast(`待办加载失败：${String(error)}`))
  void loadSyncConfig().catch(() => { /* 同步设置未配置时保持默认状态 */ })
})
onUnmounted(() => {
  document.removeEventListener('dragend', cleanupDrag)
  cleanupDrag()
})
watch([() => ui.search, () => ui.filter, () => ui.view], () => {
  void nextTick(() => { if (viewRoot.value) viewRoot.value.scrollTop = 0 })
})
watch([() => ui.filter, () => data.projects.map(p => p.id).join('|')], () => {
  if (ui.filter !== 'all' && projectById(ui.filter)) quickProjectId.value = ui.filter
  else if (!projectById(quickProjectId.value)) quickProjectId.value = projectById('inbox')?.id || data.projects[0]?.id || 'inbox'
}, {immediate: true})

function taskDone(task: TodoTask) {
  return isTaskDone(task)
}
function taskStatusName(task: TodoTask) {
  return statusOf(task)?.name || ''
}
function taskStatusColor(task: TodoTask) {
  return statusOf(task)?.color || '#94a3b8'
}
function taskPriorityLabel(task: TodoTask) {
  return prioLabel(task.priority)
}
function taskDue(task: TodoTask, done: boolean) {
  return dueInfo(task, done)
}
function openProjectSettings() {
  openProjectManager(ui.filter !== 'all' ? ui.filter : (manageProjectId.value || 'inbox'))
}
function onSyncClick() {
  if (!todoSync.config.configured) {
    void openSyncSettings()
    toast('请先完成 GitHub 同步设置')
    return
  }
  void syncTodoNow()
}
function onQuickAdd() {
  if (!quickAdd(quickTitle.value, quickProjectId.value)) return
  quickTitle.value = ''
  void nextTick(() => quickInput.value?.focus())
}
function onQuickProjectChange(value: string) {
  quickProjectId.value = value
}
function taskStart(task: TodoTask) {
  return task.startDate ? fmtDate(task.startDate) : ''
}

/* ============================================================
 * 视图数据
 * ============================================================ */
function visibleColumnTasks(projectId: string, statusId: string) {
  return columnTasks(projectId, statusId).filter(t => matchesSearch(t))
}
function columnEmptyText(status: TodoStatus) {
  return searchText.value ? '无匹配任务' : status.isDone ? '暂无已完成任务' : '拖入任务或点击 + 新建'
}

const listGroups = computed(() => filteredProjects.value.map(project => {
  const tasks = data.todos.filter(t => t.projectId === project.id && matchesSearch(t))
  const sorted = [...tasks].sort((a, b) => {
    const ad = taskDone(a) ? 1 : 0, bd = taskDone(b) ? 1 : 0
    if (ad !== bd) return ad - bd
    if (!ad) {
      const da = a.dueDate ? dayDiff(a.dueDate)! : Infinity
      const db = b.dueDate ? dayDiff(b.dueDate)! : Infinity
      if (da !== db) return da - db
      const pa = PRIORITY_RANK[a.priority] ?? 0, pb = PRIORITY_RANK[b.priority] ?? 0
      if (pa !== pb) return pb - pa
    }
    return (Number(a.position) || 0) - (Number(b.position) || 0)
  })
  return {project, tasks: sorted}
}))
const visibleListGroups = computed(() => searchText.value ? listGroups.value.filter(g => g.tasks.length) : listGroups.value)
const noSearchResult = computed(() => !!searchText.value && listGroups.value.every(g => !g.tasks.length))

const calendar = computed(() => {
  const month = ui.calMonth
  const year = month.getFullYear(), m = month.getMonth()
  const today = todayISO()
  const offset = (new Date(year, m, 1).getDay() + 6) % 7
  const daysInMonth = new Date(year, m + 1, 0).getDate()
  const cells = Math.ceil((offset + daysInMonth) / 7) * 7
  const baseTasks = data.todos.filter(t => (ui.filter === 'all' || t.projectId === ui.filter) && matchesSearch(t))
  const byDate = new Map<string, TodoTask[]>()
  for (const task of baseTasks) {
    if (!task.dueDate) continue
    if (!byDate.has(task.dueDate)) byDate.set(task.dueDate, [])
    byDate.get(task.dueDate)!.push(task)
  }
  const sortDay = (list: TodoTask[]) => list.sort((a, b) => {
    const ad = taskDone(a) ? 1 : 0, bd = taskDone(b) ? 1 : 0
    if (ad !== bd) return ad - bd
    return (Number(a.position) || 0) - (Number(b.position) || 0)
  })
  byDate.forEach(sortDay)
  const days = []
  for (let i = 0; i < cells; i++) {
    const date = new Date(year, m, 1 - offset + i)
    const iso = toISO(date)
    const tasks = byDate.get(iso) || []
    days.push({
      iso, dayNum: date.getDate(), other: date.getMonth() !== m, today: iso === today,
      weekend: i % 7 >= 5, tasks: tasks.slice(0, 4), more: Math.max(0, tasks.length - 4),
    })
  }
  const undated = baseTasks.filter(t => !t.dueDate).sort((a, b) => {
    const ad = taskDone(a) ? 1 : 0, bd = taskDone(b) ? 1 : 0
    if (ad !== bd) return ad - bd
    return (Number(a.position) || 0) - (Number(b.position) || 0)
  })
  return {year, month: m, label: `${year}年${m + 1}月`, days, undated}
})
function prevMonth() {
  ui.calMonth = new Date(ui.calMonth.getFullYear(), ui.calMonth.getMonth() - 1, 1)
}
function nextMonth() {
  ui.calMonth = new Date(ui.calMonth.getFullYear(), ui.calMonth.getMonth() + 1, 1)
}
function goToday() {
  ui.calMonth = startOfMonth(new Date())
}
function openDayTask(iso: string) {
  openTaskEditor(null, {dueDate: iso, projectId: ui.filter !== 'all' ? ui.filter : 'inbox'})
}

/* ============================================================
 * 拖拽：泳道图 / 日历
 * ============================================================ */
let drag: {taskId: string; el: HTMLElement | null} | null = null

function clearDragDecor(keep: Element | null = null) {
  document.querySelectorAll('.todo-page .drop-marker').forEach(marker => {
    if (!keep || !keep.contains(marker)) marker.remove()
  })
  document.querySelectorAll('.todo-page .drag-over').forEach(el => {
    if (el !== keep) el.classList.remove('drag-over')
  })
}
function cleanupDrag() {
  if (drag?.el) drag.el.classList.remove('dragging')
  drag = null
  document.querySelectorAll('.todo-page .drop-marker').forEach(marker => marker.remove())
  document.querySelectorAll('.todo-page .drag-over').forEach(el => el.classList.remove('drag-over'))
  document.querySelectorAll('.todo-page .dragging').forEach(el => el.classList.remove('dragging'))
}
function onTaskDragStart(event: DragEvent, taskId: string) {
  const el = event.currentTarget as HTMLElement | null
  drag = {taskId, el}
  if (el) el.classList.add('dragging')
  if (event.dataTransfer) {
    event.dataTransfer.effectAllowed = 'move'
    try { event.dataTransfer.setData('text/plain', taskId) } catch { /* ignore */ }
  }
}
function onColumnDragOver(event: DragEvent, projectId: string, statusId: string) {
  if (!drag) return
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
  if (!drag) return
  const column = event.currentTarget
  if (!(column instanceof Element)) return
  event.preventDefault()
  const marker = column.querySelector('.drop-marker')
  let beforeId: string | null = null
  if (marker) {
    const next = marker.nextElementSibling as HTMLElement | null
    if (next?.dataset?.taskId) beforeId = next.dataset.taskId
  }
  const taskId = drag.taskId
  cleanupDrag()
  moveTask(taskId, projectId, statusId, beforeId)
}
function onDayDragOver(event: DragEvent, iso: string) {
  if (!drag) return
  event.preventDefault()
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
  const day = event.currentTarget as Element
  clearDragDecor(day)
  day.classList.add('drag-over')
  void iso
}
function onDayDrop(event: DragEvent, iso: string) {
  if (!drag) return
  event.preventDefault()
  const taskId = drag.taskId
  cleanupDrag()
  setTaskDue(taskId, iso)
}
function onUndatedDragOver(event: DragEvent) {
  if (!drag) return
  event.preventDefault()
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
  const box = event.currentTarget as Element
  clearDragDecor(box)
  box.classList.add('drag-over')
}
function onUndatedDrop(event: DragEvent) {
  if (!drag) return
  event.preventDefault()
  const taskId = drag.taskId
  cleanupDrag()
  setTaskDue(taskId, null)
}
</script>

<template>
  <div class="todo-app todo-page">
    <div class="todo-page-body">
      <div class="page-head">
        <div class="page-title">
          <span class="page-icon"><SquareCheck/></span>
          <div>
            <div class="eyebrow">官方插件 · todo</div>
            <h1>待办事项</h1>
            <p>{{ statsLine }}</p>
          </div>
        </div>
        <div class="page-actions">
          <button type="button" class="btn ghost" :disabled="todoSync.busy" title="通过 GitHub 上的 JSON 文件同步项目与任务" @click="onSyncClick"><RefreshCw :class="{spinning: todoSync.busy}"/><span>{{ todoSync.busy ? '同步中…' : 'GitHub 同步' }}</span></button>
          <button type="button" class="btn ghost" title="从 JSON 文件导入项目、状态和任务" @click="importTodos"><Upload/><span>导入</span></button>
          <button type="button" class="btn ghost" title="导出全部待办数据为 JSON" @click="exportTodos"><Download/><span>导出</span></button>
          <button type="button" class="btn ghost" title="管理桌面上的待办卡片：列表或项目泳道，可添加任意多张" @click="openCardManager()"><LayoutGrid/><span>桌面卡片</span></button>
          <button type="button" class="btn ghost" title="管理项目与每个项目的状态泳道" @click="openProjectSettings"><Settings2/><span>项目与状态</span></button>
          <button type="button" class="btn primary" @click="openTaskEditor()"><Plus/><span>新建任务</span></button>
        </div>
      </div>

      <div class="view-bar">
        <div class="segmented" role="tablist" aria-label="视图切换">
          <button type="button" role="tab" :aria-selected="ui.view === 'board'" :class="{active: ui.view === 'board'}" @click="setTodoView('board')"><Columns3/><span>泳道图</span></button>
          <button type="button" role="tab" :aria-selected="ui.view === 'list'" :class="{active: ui.view === 'list'}" @click="setTodoView('list')"><ListTodo/><span>列表</span></button>
          <button type="button" role="tab" :aria-selected="ui.view === 'calendar'" :class="{active: ui.view === 'calendar'}" @click="setTodoView('calendar')"><CalendarDays/><span>日历</span></button>
        </div>
        <div class="project-filter" role="group" aria-label="按项目筛选">
          <button type="button" class="proj-chip all-chip" :class="{active: ui.filter === 'all'}" @click="setTodoFilter('all')">全部项目</button>
          <button
            v-for="p in data.projects" :key="p.id" type="button"
            class="proj-chip" :class="{active: ui.filter === p.id}"
            :title="`${p.name} · ${data.todos.filter(t => t.projectId === p.id).length} 项`"
            @click="setTodoFilter(p.id)"
          ><i :style="{'--c': p.color}"/>{{ p.name }}</button>
        </div>
        <label class="search-box" title="搜索任务标题或备注">
          <Search/>
          <input v-model="ui.search" type="search" placeholder="搜索任务…" aria-label="搜索任务" autocomplete="off">
        </label>
      </div>

      <div ref="viewRoot" class="view-root">
        <div v-if="!loaded" class="empty-state"><SquareCheck/><b>正在加载待办…</b></div>

        <!-- 泳道图 -->
        <template v-else-if="ui.view === 'board'">
          <div v-if="filteredProjects.length" class="board">
            <section v-for="project in filteredProjects" :key="project.id" class="lane" :data-lane="project.id">
              <header class="lane-head">
                <div class="lane-title">
                  <span class="proj-dot" :style="{'--c': project.color}"/>
                  <h3>{{ project.name }}</h3>
                  <span class="count-pill">{{ data.todos.filter(t => t.projectId === project.id).length }} 项</span>
                </div>
                <div class="lane-actions">
                  <button type="button" class="btn subtle small" @click="openProjectManager(project.id)"><Settings2/>状态设置</button>
                  <button type="button" class="btn subtle small" @click="openTaskEditor(null, {projectId: project.id})"><Plus/>新建任务</button>
                </div>
              </header>
              <div class="lane-cols">
                <div
                  v-for="status in project.statuses" :key="status.id"
                  class="status-col" :class="{'is-done': status.isDone}"
                  :style="{'--status-color': status.color}"
                  :data-project="project.id" :data-status="status.id"
                  @dragover="onColumnDragOver($event, project.id, status.id)"
                  @drop="onColumnDrop($event, project.id, status.id)"
                >
                  <header class="col-head">
                    <div class="col-title">
                      <span class="status-dot" :style="{'--c': status.color}"/>
                      <span class="col-name">{{ status.name }}</span>
                      <span v-if="status.isDone" class="done-tag">完成</span>
                      <b>{{ visibleColumnTasks(project.id, status.id).length }}</b>
                    </div>
                    <button type="button" class="icon-btn small" :title="`在「${status.name}」新建任务`" :aria-label="`在${status.name}新建任务`" @click="openTaskEditor(null, {projectId: project.id, statusId: status.id})"><Plus/></button>
                  </header>
                  <div class="col-body">
                    <article
                      v-for="task in visibleColumnTasks(project.id, status.id)" :key="task.id"
                      class="task-card" :class="{done: status.isDone}"
                      :data-task-id="task.id" draggable="true"
                      @dragstart="onTaskDragStart($event, task.id)" @click="openTaskEditor(task.id)"
                    >
                      <div class="task-main">
                        <button type="button" class="task-check" :class="{checked: status.isDone}" :title="status.isDone ? '标记为未完成' : '标记为已完成'" :aria-label="status.isDone ? '标记为未完成' : '标记为已完成'" @click.stop="toggleTask(task.id)"><Check/></button>
                        <div class="task-text">
                          <div class="task-title">{{ task.title }}</div>
                          <p v-if="task.notes" class="task-notes">{{ task.notes }}</p>
                          <div v-if="taskStart(task) || taskDue(task, status.isDone) || task.priority !== 'none'" class="task-meta">
                            <span v-if="taskStart(task)" class="chip start"><CalendarDays/>{{ taskStart(task) }} 开始</span>
                            <span v-if="taskDue(task, status.isDone)" class="chip due" :class="taskDue(task, status.isDone)?.cls"><CalendarDays/>{{ taskDue(task, status.isDone)?.label }}</span>
                            <span v-if="task.priority !== 'none'" class="chip prio" :class="task.priority"><Flag/>{{ taskPriorityLabel(task) }}</span>
                          </div>
                        </div>
                      </div>
                      <span class="task-grip" aria-hidden="true"><GripVertical/></span>
                    </article>
                    <div v-if="!visibleColumnTasks(project.id, status.id).length" class="col-empty">{{ columnEmptyText(status) }}</div>
                  </div>
                </div>
              </div>
            </section>
          </div>
          <div v-else class="empty-state"><Columns3/><b>还没有项目</b><p>点击右上角「项目与状态」创建第一个项目。</p></div>
        </template>

        <!-- 列表 -->
        <template v-else-if="ui.view === 'list'">
          <div class="list-wrap">
            <form id="quick-add-form" class="quick-add" autocomplete="off" @submit.prevent="onQuickAdd">
              <Plus/>
              <input ref="quickInput" v-model="quickTitle" name="title" maxlength="120" placeholder="快速添加待办，回车保存" aria-label="快速添加待办">
              <TodoSelect
                class="quick-add-select" compact :model-value="quickProjectId" :options="quickProjectOptions"
                name="projectId" aria-label="所属项目" @update:model-value="onQuickProjectChange"
              />
              <button type="submit" class="btn primary small">添加</button>
            </form>
            <div v-if="noSearchResult" class="empty-state"><Search/><b>没有匹配的待办</b><p>换个关键词，或清空搜索框后再试试。</p></div>
            <template v-else>
              <section v-for="group in visibleListGroups" :key="group.project.id" class="list-group">
                <header class="list-group-head">
                  <div class="list-group-title">
                    <span class="proj-dot" :style="{'--c': group.project.color}"/>
                    <h3>{{ group.project.name }}</h3>
                    <span class="count-pill">{{ group.tasks.length }} 项</span>
                  </div>
                  <button type="button" class="btn subtle small" @click="openTaskEditor(null, {projectId: group.project.id})"><Plus/>新建</button>
                </header>
                <template v-if="group.tasks.length">
                  <div v-for="task in group.tasks" :key="task.id" class="list-row" :class="{done: taskDone(task)}" @click="openTaskEditor(task.id)">
                    <button type="button" class="task-check" :class="{checked: taskDone(task)}" :title="taskDone(task) ? '标记为未完成' : '标记为已完成'" :aria-label="taskDone(task) ? '标记为未完成' : '标记为已完成'" @click.stop="toggleTask(task.id)"><Check/></button>
                    <div class="row-text">
                      <div class="row-title">{{ task.title }}</div>
                      <p v-if="task.notes" class="row-notes">{{ task.notes }}</p>
                      <div class="task-meta">
                        <span class="chip status"><i class="s-dot" :style="{'--c': taskStatusColor(task)}"/>{{ taskStatusName(task) }}</span>
                        <span v-if="taskStart(task)" class="chip start"><CalendarDays/>{{ taskStart(task) }} 开始</span>
                        <span v-if="taskDue(task, taskDone(task))" class="chip due" :class="taskDue(task, taskDone(task))?.cls"><CalendarDays/>{{ taskDue(task, taskDone(task))?.label }}</span>
                        <span v-if="task.priority !== 'none'" class="chip prio" :class="task.priority"><Flag/>{{ taskPriorityLabel(task) }}</span>
                      </div>
                    </div>
                    <button type="button" class="icon-btn small row-edit" title="编辑任务" aria-label="编辑任务" @click.stop="openTaskEditor(task.id)"><Pencil/></button>
                  </div>
                </template>
                <div v-else class="list-empty">{{ searchText ? '没有匹配的任务' : '这个项目还没有任务' }}</div>
              </section>
            </template>
          </div>
        </template>

        <!-- 日历 -->
        <template v-else>
          <div class="cal-layout">
            <div class="cal-scroll">
              <section class="cal-card" aria-label="待办日历">
                <div class="cal-toolbar">
                  <h3>{{ calendar.label }}</h3>
                  <div class="cal-nav">
                    <button type="button" class="icon-btn small" title="上个月" aria-label="上个月" @click="prevMonth"><ChevronLeft/></button>
                    <button type="button" class="btn subtle small" @click="goToday">今天</button>
                    <button type="button" class="icon-btn small" title="下个月" aria-label="下个月" @click="nextMonth"><ChevronRight/></button>
                  </div>
                </div>
                <div class="cal-weekdays"><span v-for="day in weekdays" :key="day">{{ day }}</span></div>
                <div class="cal-grid">
                  <div
                    v-for="day in calendar.days" :key="day.iso" class="cal-day"
                    :class="{'other-month': day.other, today: day.today, weekend: day.weekend}"
                    :data-date="day.iso"
                    @dragover="onDayDragOver($event, day.iso)"
                    @drop="onDayDrop($event, day.iso)"
                  >
                    <div class="cal-day-head">
                      <span class="day-num">{{ day.dayNum }}</span>
                      <button type="button" class="cal-add" :title="`在 ${fmtFullDate(day.iso)} 新建任务`" :aria-label="`在${fmtFullDate(day.iso)}新建任务`" @click="openDayTask(day.iso)"><Plus/></button>
                    </div>
                    <div class="cal-tasks">
                      <div
                        v-for="task in day.tasks" :key="task.id"
                        class="cal-task" :class="{done: taskDone(task)}"
                        draggable="true" :style="{'--sc': taskStatusColor(task)}"
                        :title="`${task.title} · ${projectById(task.projectId)?.name} · ${taskStatusName(task)}`"
                        @dragstart="onTaskDragStart($event, task.id)" @click="openTaskEditor(task.id)"
                      >
                        <span class="cal-proj-dot" :style="{'--pc': projectById(task.projectId)?.color || '#94a3b8'}"/>
                        <span class="cal-task-title">{{ task.title }}</span>
                      </div>
                      <span v-if="day.more" class="cal-more">还有 {{ day.more }} 项</span>
                    </div>
                  </div>
                </div>
              </section>
            </div>
            <aside class="cal-side">
              <section class="side-card">
                <header>
                  <h4><Inbox/>未安排日期</h4>
                  <span class="count-pill">{{ calendar.undated.length }}</span>
                </header>
                <div class="undated-list" @dragover="onUndatedDragOver($event)" @drop="onUndatedDrop($event)">
                  <div
                    v-for="task in calendar.undated" :key="task.id"
                    class="cal-task" :class="{done: taskDone(task)}"
                    draggable="true" :style="{'--sc': taskStatusColor(task)}"
                    :title="`${task.title} · ${projectById(task.projectId)?.name} · ${taskStatusName(task)}`"
                    @dragstart="onTaskDragStart($event, task.id)" @click="openTaskEditor(task.id)"
                  >
                    <span class="cal-proj-dot" :style="{'--pc': projectById(task.projectId)?.color || '#94a3b8'}"/>
                    <span class="cal-task-title">{{ task.title }}</span>
                  </div>
                  <div v-if="!calendar.undated.length" class="undated-empty">{{ searchText ? '没有匹配的未安排任务' : '没有未安排日期的任务' }}</div>
                </div>
              </section>
              <p class="cal-tip"><Info/>拖动任务到其他日期即可改期；拖到「未安排日期」可清除日期。点击日期右上角的 + 可在当天新建任务。</p>
            </aside>
          </div>
        </template>
      </div>
    </div>
    <TodoModals/>
  </div>
</template>
