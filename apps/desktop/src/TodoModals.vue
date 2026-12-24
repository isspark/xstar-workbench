<script setup lang="ts">
import {computed, nextTick, onMounted, onUnmounted, ref, watch} from 'vue'
import {
  AlertCircle, CalendarDays, Check, ChevronDown, ChevronUp, Cloud, Columns3, Download, Eye,
  EyeOff, FolderPlus, Info, LayoutGrid, ListTodo, Plus, RefreshCw, RotateCcw, Settings2, Trash2,
  Upload, X,
} from 'lucide-vue-next'
import TodoDatePicker from './TodoDatePicker.vue'
import TodoSelect from './TodoSelect.vue'
import {PRIORITIES, useTodo, type TodoPriority} from './todo'

declare function toast(message: string): void

const todo = useTodo()
const {
  data, modal, confirm, manageProjectId, manageCard, manageProject,
  projectById, selectManageProject, addProject, renameProject, setProjectColor,
  addStatus, moveStatus, renameStatus, setStatusColor, setDoneStatus, deleteStatus, deleteProject,
  closeModal, saveTask, deleteTask, syncDraftStatus, describeWidget, selectManageCard,
  addCardFromPage, setCardType, setCardProject, setCardRange, resetCardLayout, deleteCard, resolveConfirm, applyImport,
  sync: todoSync, syncConflict, saveSyncSettings, testSyncConnection, syncTodoNow, uploadTodoLocal, downloadTodoRemote,
} = todo

const rootEl = ref<HTMLElement | null>(null)
const newProjectName = ref('')
const syncToken = ref('')
const syncRepo = ref('')
const syncBranch = ref('main')
const syncPath = ref('xstar-todos.json')
const syncTokenVisible = ref(false)
const syncFormFeedback = ref<{kind: 'ok' | 'error'; text: string} | null>(null)
const syncHasUnsaved = computed(() => {
  const config = todoSync.config
  return !!syncToken.value.trim()
    || syncRepo.value.trim() !== config.repo
    || (syncBranch.value.trim() || 'main') !== (config.branch || 'main')
    || (syncPath.value.trim() || 'xstar-todos.json') !== (config.path || 'xstar-todos.json')
})
const priorityEntries = Object.entries(PRIORITIES) as Array<[TodoPriority, {label: string}]>

const draftProject = computed(() => {
  if (modal.value?.type !== 'task') return undefined
  return projectById(modal.value.draft.projectId)
})
const draftProjectOptions = computed(() => data.projects.map(p => ({value: p.id, label: p.name, color: p.color})))
const draftStatusOptions = computed(() => (draftProject.value?.statuses || []).map(s => ({
  value: s.id, label: s.name, color: s.color, done: s.isDone,
})))

function setDraftProject(value: string) {
  if (modal.value?.type !== 'task') return
  modal.value.draft.projectId = value
  syncDraftStatus(modal.value.draft)
}
function setDraftStatus(value: string) {
  if (modal.value?.type !== 'task') return
  modal.value.draft.statusId = value
}
function submitTask() {
  if (modal.value?.type !== 'task') return
  saveTask(modal.value.taskId, modal.value.draft)
}
function requestDeleteTask() {
  if (modal.value?.type !== 'task' || !modal.value.taskId) return
  deleteTask(modal.value.taskId)
}

/* 项目与状态 */
function onAddProject() {
  if (addProject(newProjectName.value)) newProjectName.value = ''
}
function onProjectNameChange(event: Event) {
  const input = event.target as HTMLInputElement
  const project = manageProject.value
  if (!project) return
  if (!renameProject(input.value)) input.value = project.name
}
function onProjectColorChange(event: Event) {
  setProjectColor((event.target as HTMLInputElement).value)
}
function onStatusNameChange(event: Event) {
  const input = event.target as HTMLInputElement
  const status = manageProject.value?.statuses.find(s => s.id === input.dataset.statusId)
  if (!status) return
  if (!renameStatus(status.id, input.value)) input.value = status.name
}
function onStatusColorChange(event: Event) {
  const input = event.target as HTMLInputElement
  setStatusColor(input.dataset.statusId || '', input.value)
}
function onDoneStatusChange(event: Event, statusId: string) {
  const input = event.target as HTMLInputElement
  const project = manageProject.value
  const previousDone = project?.statuses.find(s => s.isDone)?.id
  if (!setDoneStatus(statusId)) {
    input.checked = false
    if (previousDone && project) {
      const previous = rootEl.value?.querySelector<HTMLInputElement>(`input[type="radio"][name="done-status-${CSS.escape(project.id)}"][value="${CSS.escape(previousDone)}"]`)
      if (previous) previous.checked = true
    }
  }
}

/* 桌面卡片 */
const selectedCardProject = computed(() => {
  const card = manageCard.value
  if (!card) return ''
  const project = card.type === 'board'
    ? projectById(card.projectId)
    : (card.projectId !== 'all' ? projectById(card.projectId) : null)
  return project?.id || card.projectId
})
const cardProjectOptions = computed(() => {
  const card = manageCard.value
  if (!card) return [] as Array<{value: string; label: string; color?: string}>
  const options: Array<{value: string; label: string; color?: string}> = []
  if (card.type === 'list' || card.type === 'calendar') options.push({value: 'all', label: '全部项目'})
  for (const p of data.projects) options.push({value: p.id, label: p.name, color: p.color})
  return options
})
const cardScopeText = computed(() => {
  const card = manageCard.value
  if (!card) return ''
  if (card.type === 'board') {
    const project = projectById(card.projectId)
    return project
      ? `泳道将按「${project.name}」的状态分列：${project.statuses.map(s => s.name).join(' / ')}`
      : '请选择要展示的项目'
  }
  const project = card.projectId !== 'all' ? projectById(card.projectId) : null
  if (card.type === 'calendar') {
    return `${project ? `仅展示「${project.name}」` : '展示所有项目中'}有截止日期的任务，支持在周视图与月视图之间切换`
  }
  return project ? `仅展示「${project.name}」中未完成的待办` : '展示所有项目中未完成的待办'
})
function onCardProjectChange(value: string) {
  setCardProject(value)
}

/* GitHub 同步 */
function formatSyncTime(seconds: number) {
  if (!seconds) return '尚未同步'
  const date = new Date(seconds * 1000)
  if (Number.isNaN(date.getTime())) return '尚未同步'
  const pad = (n: number) => String(n).padStart(2, '0')
  return `上次同步 ${date.getMonth() + 1}月${date.getDate()}日 ${pad(date.getHours())}:${pad(date.getMinutes())}`
}
function formatExportedAt(value?: string) {
  if (!value) return ''
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  const pad = (n: number) => String(n).padStart(2, '0')
  return `云端文件时间 ${date.getFullYear()}年${date.getMonth() + 1}月${date.getDate()}日 ${pad(date.getHours())}:${pad(date.getMinutes())}`
}
async function onSaveSync() {
  if (todoSync.saving || todoSync.busy) return
  syncFormFeedback.value = null
  try {
    const saved = await saveSyncSettings(syncToken.value, syncRepo.value, syncBranch.value, syncPath.value)
    syncRepo.value = saved.repo
    syncBranch.value = saved.branch
    syncPath.value = saved.path
    syncToken.value = ''
    syncFormFeedback.value = {kind: 'ok', text: '同步设置已保存，可以开始同步了'}
    toast('GitHub 同步设置已保存')
  } catch (error) {
    syncFormFeedback.value = {kind: 'error', text: String(error)}
  }
}
async function onTestSync() {
  if (todoSync.testing || todoSync.busy || todoSync.saving) return
  todoSync.testing = true
  syncFormFeedback.value = null
  try {
    const message = await testSyncConnection(syncToken.value, syncRepo.value, syncBranch.value, syncPath.value)
    syncFormFeedback.value = {kind: 'ok', text: message}
    toast(message)
  } catch (error) {
    syncFormFeedback.value = {kind: 'error', text: String(error)}
  } finally {
    todoSync.testing = false
  }
}
async function onSyncNow() {
  if (todoSync.busy || todoSync.saving) return
  if (!todoSync.config.configured) {
    syncFormFeedback.value = {kind: 'error', text: '请先保存 GitHub 同步设置'}
    return
  }
  syncFormFeedback.value = null
  const action = await syncTodoNow()
  if (action === 'uploaded') syncFormFeedback.value = {kind: 'ok', text: '已将本地待办上传到 GitHub'}
  else if (action === 'downloaded') syncFormFeedback.value = {kind: 'ok', text: '已从 GitHub 下载最新待办'}
  else if (action === 'up_to_date') syncFormFeedback.value = {kind: 'ok', text: '待办数据已是最新'}
}
async function onUploadLocal() {
  syncFormFeedback.value = null
  if (await uploadTodoLocal()) syncFormFeedback.value = {kind: 'ok', text: '已用本地待办覆盖云端文件'}
}
async function onDownloadRemote() {
  syncFormFeedback.value = null
  if (await downloadTodoRemote()) syncFormFeedback.value = {kind: 'ok', text: '已用云端待办覆盖本地数据'}
}

/* 确认弹窗 */
const confirmIcon = computed(() => confirm.value?.icon === 'reset' ? RotateCcw : Trash2)
function onConfirmKey(event: KeyboardEvent) {
  if (event.key !== 'Escape') return
  if (document.querySelector('.todo-pop-layer')) return
  if (confirm.value) {
    event.preventDefault()
    event.stopImmediatePropagation()
    resolveConfirm(false)
  } else if (modal.value) {
    event.preventDefault()
    event.stopImmediatePropagation()
    closeModal()
  }
}
watch(() => modal.value?.type, async type => {
  if (!type) return
  if (type === 'sync') {
    syncToken.value = ''
    syncRepo.value = todoSync.config.repo
    syncBranch.value = todoSync.config.branch || 'main'
    syncPath.value = todoSync.config.path || 'xstar-todos.json'
    syncTokenVisible.value = false
    syncFormFeedback.value = null
  }
  await nextTick()
  const target = rootEl.value?.querySelector<HTMLElement>('.modal [autofocus]')
    || rootEl.value?.querySelector<HTMLElement>('.modal input:not([type="color"]):not([type="radio"]):not([type="hidden"]), .modal textarea, .modal select')
  if (target) {
    target.focus()
    if (target instanceof HTMLInputElement && target.type !== 'date' && target.type !== 'color') target.select()
  }
}, {flush: 'post'})
onMounted(() => window.addEventListener('keydown', onConfirmKey, true))
onUnmounted(() => window.removeEventListener('keydown', onConfirmKey, true))
</script>

<template>
  <div ref="rootEl" class="todo-modals-root">
    <!-- 任务编辑 -->
    <div v-if="modal?.type === 'task'" class="modal-backdrop" @mousedown.self="closeModal">
      <form id="task-form" class="modal" autocomplete="off" @submit.prevent="submitTask">
        <header class="modal-head">
          <div>
            <h2>{{ modal.taskId ? '编辑任务' : '新建任务' }}</h2>
            <p>{{ modal.taskId ? '修改后会立即保存到本地。' : '填写任务信息，保存后会出现在对应的项目和状态泳道中。' }}</p>
          </div>
          <button type="button" class="icon-btn" aria-label="关闭" @click="closeModal"><X/></button>
        </header>
        <label class="field">
          <span>标题</span>
          <input v-model="modal.draft.title" name="title" required maxlength="120" placeholder="要做什么？" autofocus>
        </label>
        <label class="field" style="margin-top:12px">
          <span>备注</span>
          <textarea v-model="modal.draft.notes" name="notes" maxlength="1000" rows="3" placeholder="补充说明（可选）"/>
        </label>
        <div class="field-row">
          <div class="field">
            <span>所属项目</span>
            <TodoSelect
              :model-value="modal.draft.projectId" :options="draftProjectOptions"
              name="projectId" aria-label="所属项目" @update:model-value="setDraftProject"
            />
          </div>
          <div class="field">
            <span>状态（泳道）</span>
            <TodoSelect
              :model-value="modal.draft.statusId" :options="draftStatusOptions"
              name="statusId" aria-label="状态（泳道）" @update:model-value="setDraftStatus"
            />
          </div>
        </div>
        <div class="field-row">
          <div class="field">
            <span>开始日期</span>
            <TodoDatePicker v-model="modal.draft.startDate" aria-label="开始日期" placeholder="选择开始日期"/>
          </div>
          <div class="field">
            <span>截止日期</span>
            <TodoDatePicker v-model="modal.draft.dueDate" aria-label="截止日期" placeholder="选择截止日期"/>
          </div>
        </div>
        <div class="field" style="margin-top:12px">
          <span>优先级</span>
          <div class="priority-pick">
            <button
              v-for="[key, val] in priorityEntries" :key="key" type="button"
              :class="{active: modal.draft.priority === key}"
              @click="modal.draft.priority = key"
            >{{ val.label }}</button>
          </div>
        </div>
        <div class="modal-foot">
          <button v-if="modal.taskId" type="button" class="btn danger-ghost" @click="requestDeleteTask"><Trash2/>删除任务</button>
          <span class="spacer"/>
          <button type="button" class="btn ghost" @click="closeModal">取消</button>
          <button type="submit" class="btn primary">{{ modal.taskId ? '保存修改' : '创建任务' }}</button>
        </div>
      </form>
    </div>

    <!-- 项目与状态 -->
    <div v-if="modal?.type === 'projects'" class="modal-backdrop" @mousedown.self="closeModal">
      <div class="modal wide">
        <header class="modal-head">
          <div>
            <h2>项目与状态</h2>
            <p>每个项目拥有独立的状态泳道。可自定义状态名称、颜色、顺序，并指定一个「完成状态」。</p>
          </div>
          <button type="button" class="icon-btn" aria-label="关闭" @click="closeModal"><X/></button>
        </header>
        <div class="manage-grid">
          <aside class="manage-side">
            <div class="manage-label">项目</div>
            <div class="manage-proj-list">
              <button
                v-for="p in data.projects" :key="p.id" type="button"
                class="manage-proj" :class="{active: p.id === manageProjectId}"
                @click="selectManageProject(p.id)"
              >
                <span class="proj-dot" :style="{'--c': p.color}"/>
                <span class="m-name">{{ p.name }}</span>
                <span class="m-count">{{ data.todos.filter(t => t.projectId === p.id).length }}</span>
              </button>
            </div>
            <form id="add-project-form" class="add-inline" autocomplete="off" @submit.prevent="onAddProject">
              <input v-model="newProjectName" name="name" maxlength="24" placeholder="新项目名称" aria-label="新项目名称">
              <button type="submit" class="btn primary small"><Plus/>添加</button>
            </form>
          </aside>
          <section v-if="manageProject" class="manage-detail">
            <div class="detail-top">
              <label class="field">
                <span>项目名称</span>
                <input type="text" :value="manageProject.name" maxlength="24" aria-label="项目名称" @change="onProjectNameChange">
              </label>
              <label class="field color-field">
                <span>项目颜色</span>
                <input type="color" :value="manageProject.color" aria-label="项目颜色" @change="onProjectColorChange">
              </label>
              <button
                type="button" class="btn danger-ghost" :disabled="manageProject.id === 'inbox'"
                :title="manageProject.id === 'inbox' ? '收件箱不能删除' : '删除项目，任务迁移到收件箱'"
                @click="deleteProject(manageProject.id)"
              ><Trash2/>删除项目</button>
            </div>
            <div class="status-head">
              <b>状态泳道（{{ manageProject.statuses.length }}）</b>
              <small>新项目自动包含默认状态；单选设置完成状态</small>
            </div>
            <div class="status-list">
              <div v-for="(status, index) in manageProject.statuses" :key="status.id" class="status-row">
                <input type="color" :data-status-id="status.id" :value="status.color" :aria-label="status.name + '的颜色'" title="状态颜色" @change="onStatusColorChange">
                <input type="text" :data-status-id="status.id" :value="status.name" maxlength="16" aria-label="状态名称" placeholder="状态名称" @change="onStatusNameChange">
                <label class="status-done-toggle" title="设为该项目的完成状态">
                  <input type="radio" :name="'done-status-' + manageProject.id" :value="status.id" :checked="status.isDone" @change="onDoneStatusChange($event, status.id)">完成状态
                </label>
                <div class="status-tools">
                  <button type="button" class="icon-btn" :disabled="index === 0" title="上移" aria-label="上移" @click="moveStatus(status.id, -1)"><ChevronUp/></button>
                  <button type="button" class="icon-btn" :disabled="index === manageProject.statuses.length - 1" title="下移" aria-label="下移" @click="moveStatus(status.id, 1)"><ChevronDown/></button>
                  <button type="button" class="icon-btn" title="删除状态" aria-label="删除状态" @click="deleteStatus(status.id)"><Trash2/></button>
                </div>
              </div>
            </div>
            <button type="button" class="btn dashed" @click="addStatus"><Plus/>添加状态</button>
            <p class="manage-note">提示：勾选任务时，任务会移动到该项目的「完成状态」；取消勾选会回到之前的状态。删除仍含任务的状态时，任务会自动迁移到同类型的其他状态。</p>
          </section>
        </div>
        <div class="modal-foot">
          <span class="spacer"/>
          <button type="button" class="btn primary" @click="closeModal">完成</button>
        </div>
      </div>
    </div>

    <!-- 桌面卡片管理 -->
    <div v-if="modal?.type === 'cards'" class="modal-backdrop" @mousedown.self="closeModal">
      <div class="modal card-modal">
        <header class="modal-head">
          <div>
            <h2>桌面卡片</h2>
            <p>桌面可添加任意多张待办卡片：列表卡片展示待办清单，项目泳道卡片按项目状态分列展示，日历卡片按日期展示任务并支持周/月切换。</p>
          </div>
          <button type="button" class="icon-btn" aria-label="关闭" @click="closeModal"><X/></button>
        </header>
        <div class="card-manage-grid">
          <aside class="manage-side">
            <div class="manage-label">卡片（{{ data.widgets.length }}）</div>
            <div class="card-item-list">
              <button
                v-for="card in data.widgets" :key="card.id" type="button"
                class="card-item" :class="{active: manageCard?.id === card.id}"
                @click="selectManageCard(card.id)"
              >
                <span class="card-item-icon"><Columns3 v-if="describeWidget(card).icon === 'board'"/><CalendarDays v-else-if="describeWidget(card).icon === 'calendar'"/><ListTodo v-else/></span>
                <span class="card-item-text">
                  <b>{{ describeWidget(card).title }}</b>
                  <small>{{ describeWidget(card).subtitle }}</small>
                </span>
              </button>
              <div v-if="!data.widgets.length" class="card-empty-side">暂无卡片</div>
            </div>
            <button type="button" class="btn dashed card-add-btn" @click="addCardFromPage"><Plus/>添加卡片</button>
          </aside>
          <section class="card-detail-panel">
            <div v-if="manageCard" class="card-detail-body">
              <div class="card-type-pick">
                <button type="button" class="type-option" :class="{active: manageCard.type === 'list'}" @click="setCardType('list')">
                  <span class="type-option-icon"><ListTodo/></span>
                  <b>待办列表</b>
                  <small>以清单展示未完成的待办；点击卡片右上角 + 图标弹框填写表单添加。</small>
                </button>
                <button type="button" class="type-option" :class="{active: manageCard.type === 'board'}" @click="setCardType('board')">
                  <span class="type-option-icon"><Columns3/></span>
                  <b>项目泳道</b>
                  <small>按所选项目自己的状态分列展示，可直接拖动任务改变状态或排序。</small>
                </button>
                <button type="button" class="type-option" :class="{active: manageCard.type === 'calendar'}" @click="setCardType('calendar')">
                  <span class="type-option-icon"><CalendarDays/></span>
                  <b>日历卡片</b>
                  <small>按截止日期展示选中项目或全部项目的任务，支持周视图与月视图切换。</small>
                </button>
              </div>
              <div class="field" style="margin-top:14px">
                <span>{{ manageCard.type === 'board' ? '选择项目' : '项目范围' }}</span>
                <TodoSelect
                  :model-value="selectedCardProject" :options="cardProjectOptions"
                  aria-label="选择项目" @update:model-value="onCardProjectChange"
                />
              </div>
              <div v-if="manageCard.type === 'calendar'" class="field" style="margin-top:14px">
                <span>日历显示</span>
                <div class="choices" role="group" aria-label="日历显示范围">
                  <button type="button" :class="{active: (manageCard.range || 'month') === 'month'}" @click="setCardRange('month')">月视图</button>
                  <button type="button" :class="{active: manageCard.range === 'week'}" @click="setCardRange('week')">周视图</button>
                </div>
              </div>
              <p class="card-scope-note"><Info/><span>{{ cardScopeText }}</span></p>
              <div class="card-detail-foot">
                <div class="card-detail-actions">
                  <button type="button" class="btn subtle" @click="resetCardLayout(manageCard.id)"><RotateCcw/>重置位置与大小</button>
                  <button type="button" class="btn danger-ghost" @click="deleteCard(manageCard.id)"><Trash2/>删除卡片</button>
                </div>
                <small>拖动卡片标题栏移动，拖动右下角手柄调整大小</small>
              </div>
            </div>
            <div v-else class="empty-state card-empty-detail">
              <LayoutGrid/><b>还没有桌面卡片</b><p>点击左侧「添加卡片」创建一张待办列表、项目泳道或日历卡片。</p>
            </div>
          </section>
        </div>
        <div class="modal-foot">
          <span class="spacer"/>
          <button type="button" class="btn primary" @click="closeModal">完成</button>
        </div>
      </div>
    </div>

    <!-- GitHub 同步设置 -->
    <div v-if="modal?.type === 'sync'" class="modal-backdrop" @mousedown.self="closeModal">
      <div class="modal sync-modal">
        <header class="modal-head">
          <div>
            <h2>GitHub 同步</h2>
            <p>通过 GitHub 仓库中的 JSON 文件同步项目与任务；桌面卡片布局保留在本机。</p>
          </div>
          <button type="button" class="icon-btn" aria-label="关闭" @click="closeModal"><X/></button>
        </header>
        <div class="sync-status" :class="{on: todoSync.config.configured}">
          <span class="sync-status-dot"/>
          <div class="sync-status-text">
            <b>{{ todoSync.config.configured ? 'GitHub 同步已配置' : '尚未配置 GitHub 同步' }}</b>
            <small v-if="todoSync.config.configured">{{ todoSync.config.repo }} · {{ todoSync.config.branch }} · {{ todoSync.config.path }}</small>
            <small v-else>填写 GitHub 令牌与仓库信息后即可开始同步</small>
          </div>
          <span class="sync-status-time">{{ formatSyncTime(todoSync.config.last_sync_at) }}</span>
        </div>
        <div v-if="syncConflict" class="sync-conflict">
          <b>云端与本地都有修改</b>
          <p>请选择保留哪一侧的数据：上传会用本地待办覆盖云端 JSON 文件（{{ formatExportedAt(syncConflict.remoteExportedAt) || '云端已有文件' }}），下载会用云端内容覆盖本地待办。桌面卡片布局不受影响。</p>
          <div class="sync-conflict-actions">
            <button type="button" class="btn primary small" :disabled="todoSync.busy" @click="onUploadLocal"><Upload/>上传本地覆盖云端</button>
            <button type="button" class="btn ghost small" :disabled="todoSync.busy" @click="onDownloadRemote"><Download/>下载云端覆盖本地</button>
          </div>
        </div>
        <div class="sync-form">
          <label class="field">
            <span>GitHub 令牌（Personal Access Token）</span>
            <div class="sync-token-wrap">
              <input
                v-model="syncToken" :type="syncTokenVisible ? 'text' : 'password'" name="token" maxlength="512"
                autocomplete="off" :disabled="todoSync.saving || todoSync.busy"
                :placeholder="todoSync.config.has_token ? '已保存令牌，留空则保持不变' : 'ghp_... 或 github_pat_...'" autofocus
              >
              <button
                type="button" class="sync-token-toggle" :title="syncTokenVisible ? '隐藏令牌' : '显示令牌'"
                :aria-label="syncTokenVisible ? '隐藏令牌' : '显示令牌'" @click="syncTokenVisible = !syncTokenVisible"
              ><EyeOff v-if="syncTokenVisible"/><Eye v-else/></button>
            </div>
          </label>
          <label class="field">
            <span>仓库</span>
            <input v-model="syncRepo" type="text" name="repo" maxlength="201" autocomplete="off" :disabled="todoSync.saving || todoSync.busy" placeholder="owner/repo">
          </label>
          <div class="field-row">
            <label class="field">
              <span>分支</span>
              <input v-model="syncBranch" type="text" name="branch" maxlength="120" autocomplete="off" :disabled="todoSync.saving || todoSync.busy" placeholder="main">
            </label>
            <label class="field">
              <span>JSON 文件路径</span>
              <input v-model="syncPath" type="text" name="path" maxlength="200" autocomplete="off" :disabled="todoSync.saving || todoSync.busy" placeholder="xstar-todos.json">
            </label>
          </div>
          <p class="sync-tip"><Info/><span>令牌仅保存在本机数据库，不会写入同步文件。推荐使用仅授权该仓库 Contents 读写权限的 Fine-grained PAT，并确保目标分支与所在目录已存在于仓库中。</span></p>
          <div v-if="syncFormFeedback" class="sync-feedback" :class="syncFormFeedback.kind" role="status" aria-live="polite">
            <Check v-if="syncFormFeedback.kind === 'ok'"/><AlertCircle v-else/>
            <span>{{ syncFormFeedback.text }}</span>
          </div>
        </div>
        <div class="modal-foot">
          <button type="button" class="btn ghost" :disabled="todoSync.testing || todoSync.busy || todoSync.saving" @click="onTestSync"><RefreshCw v-if="todoSync.testing" class="spinning"/><Cloud v-else/>{{ todoSync.testing ? '测试中…' : '测试连接' }}</button>
          <button type="button" class="btn ghost" :disabled="!todoSync.config.configured || todoSync.busy || todoSync.saving" title="立即同步当前待办数据" @click="onSyncNow"><RefreshCw :class="{spinning: todoSync.busy}"/>{{ todoSync.busy ? '同步中…' : '立即同步' }}</button>
          <span class="spacer"/>
          <span v-if="syncHasUnsaved && !todoSync.saving" class="sync-unsaved">有未保存的更改</span>
          <button type="button" class="btn ghost" :disabled="todoSync.saving || todoSync.busy" @click="closeModal">关闭</button>
          <button type="button" class="btn primary" :disabled="todoSync.saving || todoSync.busy" @click="onSaveSync"><RefreshCw v-if="todoSync.saving" class="spinning"/><Check v-else/>{{ todoSync.saving ? '保存中…' : '保存设置' }}</button>
        </div>
      </div>
    </div>

    <!-- 导入确认 -->
    <div v-if="modal?.type === 'import'" class="modal-backdrop" @mousedown.self="closeModal">
      <div class="modal">
        <header class="modal-head">
          <div>
            <h2>导入待办数据</h2>
            <p>文件已通过格式校验，请选择导入方式。</p>
          </div>
          <button type="button" class="icon-btn" aria-label="关闭" @click="closeModal"><X/></button>
        </header>
        <div class="import-summary">
          <div class="import-stat"><b>{{ modal.data.projects.length }}</b><span>个项目 · {{ modal.data.projects.reduce((n, p) => n + p.statuses.length, 0) }} 个状态</span></div>
          <div class="import-stat"><b>{{ modal.data.todos.length }}</b><span>个任务</span></div>
          <div class="import-stat">
            <template v-if="modal.data.widgets"><b>{{ modal.data.widgets.length }}</b><span>张桌面卡片</span></template>
            <template v-else><b>默认</b><span>替换时生成 1 张列表卡片</span></template>
          </div>
        </div>
        <div class="import-modes">
          <button type="button" class="import-mode" @click="applyImport('replace')">
            <Upload/>
            <span><b>替换现有数据</b><small>用导入文件覆盖当前全部项目、状态、任务和桌面卡片；默认收件箱如果缺失会自动补回。</small></span>
          </button>
          <button type="button" class="import-mode" @click="applyImport('append')">
            <FolderPlus/>
            <span><b>追加为新项目</b><small>把导入的项目复制为新项目并重新生成 ID，不影响现有数据和收件箱。</small></span>
          </button>
        </div>
        <div class="modal-foot">
          <span class="spacer"/>
          <button type="button" class="btn ghost" @click="closeModal">取消</button>
        </div>
      </div>
    </div>

    <!-- 自定义确认框 -->
    <div v-if="confirm" class="modal-backdrop confirm-backdrop" @mousedown.self="resolveConfirm(false)">
      <div class="modal confirm-modal" role="alertdialog" aria-modal="true">
        <div class="confirm-head">
          <span class="confirm-icon" :class="{danger: confirm.danger}"><component :is="confirmIcon"/></span>
          <div>
            <h3>{{ confirm.title }}</h3>
            <p>{{ confirm.message }}</p>
          </div>
        </div>
        <div class="modal-foot">
          <span class="spacer"/>
          <button type="button" class="btn ghost" @click="resolveConfirm(false)">取消</button>
          <button type="button" class="btn" :class="confirm.danger ? 'danger' : 'primary'" @click="resolveConfirm(true)">{{ confirm.confirmLabel }}</button>
        </div>
      </div>
    </div>
  </div>
</template>
