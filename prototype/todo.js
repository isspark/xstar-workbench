(() => {
  'use strict'

  /* ============================================================
   * 基础工具
   * ============================================================ */
  const $ = (selector, root = document) => root.querySelector(selector)
  const $$ = (selector, root = document) => [...root.querySelectorAll(selector)]
  const ICON = name => `<i data-lucide="${name}"></i>`
  const esc = value => String(value ?? '').replace(/[&<>"']/g, ch => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[ch]))
  const refreshIcons = () => window.lucide?.createIcons()
  const pad = n => String(n).padStart(2, '0')
  const toISO = date => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
  const todayISO = () => toISO(new Date())
  const offsetISO = days => {
    const d = new Date()
    d.setHours(12, 0, 0, 0)
    d.setDate(d.getDate() + days)
    return toISO(d)
  }
  const parseISO = iso => {
    if (!iso) return null
    const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(iso))
    if (!match) return null
    const d = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]), 12)
    return toISO(d) === iso ? d : null
  }
  const isValidISO = iso => !!parseISO(iso)
  const dayDiff = iso => {
    const a = parseISO(iso), b = parseISO(todayISO())
    return a && b ? Math.round((a - b) / 86400000) : null
  }
  const fmtDate = iso => {
    const d = parseISO(iso)
    return d ? `${d.getMonth() + 1}月${d.getDate()}日` : ''
  }
  const fmtFullDate = iso => {
    const d = parseISO(iso)
    return d ? `${d.getFullYear()}年${d.getMonth() + 1}月${d.getDate()}日` : ''
  }
  const nowISO = () => new Date().toISOString()
  let uidSeq = 0
  const uid = prefix => `${prefix}-${Date.now().toString(36)}-${(++uidSeq).toString(36)}${Math.random().toString(36).slice(2, 5)}`
  const color = value => /^#[0-9a-fA-F]{6}$/.test(String(value || '')) ? String(value) : '#94a3b8'
  const startOfMonth = date => new Date(date.getFullYear(), date.getMonth(), 1)

  const STORAGE_KEY = 'xstar-todo-prototype-v1'
  const PREFS_KEY = 'xstar-todo-prototype-prefs-v1'
  const PALETTE = ['#38bdf8', '#818cf8', '#a78bfa', '#f472b6', '#fb7185', '#fbbf24', '#34d399', '#2dd4bf', '#94a3b8']
  const PRIORITIES = {
    none: { label: '无' },
    low: { label: '低' },
    medium: { label: '中' },
    high: { label: '高' },
  }
  const PRIORITY_RANK = { none: 0, low: 1, medium: 2, high: 3 }

  /* ============================================================
   * 初始示例数据（每个项目拥有独立状态）
   * ============================================================ */
  const DEFAULT_STATUS_DEFS = [
    { name: '待办', color: '#60a5fa', isDone: false },
    { name: '进行中', color: '#f59e0b', isDone: false },
    { name: '已完成', color: '#34d399', isDone: true },
  ]

  const defaultStatuses = () => DEFAULT_STATUS_DEFS.map(def => ({ id: uid('s'), ...def }))

  function seedState() {
    const inboxStatuses = [
      { id: 's-inbox-todo', name: '待办', color: '#60a5fa', isDone: false },
      { id: 's-inbox-doing', name: '进行中', color: '#f59e0b', isDone: false },
      { id: 's-inbox-done', name: '已完成', color: '#34d399', isDone: true },
    ]
    const xstarStatuses = [
      { id: 's-x-backlog', name: '需求池', color: '#818cf8', isDone: false },
      { id: 's-x-dev', name: '开发中', color: '#f59e0b', isDone: false },
      { id: 's-x-review', name: '待验收', color: '#f472b6', isDone: false },
      { id: 's-x-done', name: '已完成', color: '#34d399', isDone: true },
    ]
    const lifeStatuses = [
      { id: 's-l-plan', name: '计划中', color: '#38bdf8', isDone: false },
      { id: 's-l-doing', name: '进行中', color: '#facc15', isDone: false },
      { id: 's-l-wait', name: '等待中', color: '#a78bfa', isDone: false },
      { id: 's-l-done', name: '已完成', color: '#4ade80', isDone: true },
    ]
    const projects = [
      { id: 'inbox', name: '收件箱', color: '#38bdf8', statuses: inboxStatuses },
      { id: 'p-xstar', name: 'XStar Desktop', color: '#818cf8', statuses: xstarStatuses },
      { id: 'p-life', name: '个人生活', color: '#f472b6', statuses: lifeStatuses },
    ]
    const raw = [
      { id: 't-1', title: '整理本周会议记录', notes: '补充待办插件评审结论与后续分工', projectId: 'inbox', statusId: 's-inbox-todo', dueOffset: 0, priority: 'medium' },
      { id: 't-2', title: '更新 XStar 插件说明', notes: '在插件中心补充待办事项的权限说明', projectId: 'inbox', statusId: 's-inbox-todo', dueOffset: 3, priority: 'low' },
      { id: 't-3', title: '研究日历周视图', notes: '', projectId: 'inbox', statusId: 's-inbox-todo', dueOffset: null, priority: 'low' },
      { id: 't-4', title: '回复设计评审邮件', notes: '确认泳道图配色与卡片圆角', projectId: 'inbox', statusId: 's-inbox-doing', dueOffset: -1, priority: 'high' },
      { id: 't-5', title: '整理桌面快捷方式', notes: '', projectId: 'inbox', statusId: 's-inbox-done', dueOffset: -4, priority: 'low', previousStatusId: 's-inbox-todo' },
      { id: 't-6', title: '列表视图与快速添加', notes: '保留传统待办清单，支持按项目筛选', projectId: 'p-xstar', statusId: 's-x-backlog', dueOffset: 7, priority: 'medium' },
      { id: 't-7', title: '日历视图与拖动改期', notes: '拖到其他日期即可修改截止日期', projectId: 'p-xstar', statusId: 's-x-backlog', dueOffset: 10, priority: 'low' },
      { id: 't-8', title: '补充导入导出说明文档', notes: '', projectId: 'p-xstar', statusId: 's-x-backlog', dueOffset: 5, priority: 'low' },
      { id: 't-9', title: '实现项目独立状态配置', notes: '每个项目可自定义状态名称、颜色与顺序', projectId: 'p-xstar', statusId: 's-x-dev', dueOffset: 2, priority: 'high' },
      { id: 't-10', title: '泳道图拖拽交互', notes: '支持跨状态、跨项目拖动与同列排序', projectId: 'p-xstar', statusId: 's-x-dev', dueOffset: 4, priority: 'medium' },
      { id: 't-11', title: '待办插件：数据模型与持久化设计', notes: 'SQLite 事务保存任务、项目与状态', projectId: 'p-xstar', statusId: 's-x-review', dueOffset: 0, priority: 'high' },
      { id: 't-12', title: '导入导出 JSON 校验与备份', notes: '替换 / 追加两种导入方式', projectId: 'p-xstar', statusId: 's-x-review', dueOffset: 1, priority: 'high' },
      { id: 't-13', title: '完成插件中心启停联动', notes: '停用保留数据，卸载时清除', projectId: 'p-xstar', statusId: 's-x-done', dueOffset: -2, priority: 'medium', previousStatusId: 's-x-dev' },
      { id: 't-14', title: '周末整理书架', notes: '', projectId: 'p-life', statusId: 's-l-plan', dueOffset: 5, priority: 'low' },
      { id: 't-15', title: '给爸妈订生日蛋糕', notes: '提前一天再确认配送时间', projectId: 'p-life', statusId: 's-l-plan', dueOffset: 6, priority: 'medium' },
      { id: 't-16', title: '续办图书证', notes: '', projectId: 'p-life', statusId: 's-l-plan', dueOffset: null, priority: 'low' },
      { id: 't-17', title: '预约年度体检', notes: '对比两家体检机构的套餐', projectId: 'p-life', statusId: 's-l-doing', dueOffset: 2, priority: 'high' },
      { id: 't-18', title: '等快递送达显示器支架', notes: '', projectId: 'p-life', statusId: 's-l-wait', dueOffset: 1, priority: 'low' },
      { id: 't-19', title: '买跑鞋', notes: '', projectId: 'p-life', statusId: 's-l-done', dueOffset: -3, priority: 'low', previousStatusId: 's-l-plan' },
    ]
    const counters = new Map()
    const base = Date.now()
    const todos = raw.map((item, index) => {
      const key = `${item.projectId}/${item.statusId}`
      const position = counters.get(key) ?? 0
      counters.set(key, position + 1)
      const created = new Date(base - (raw.length - index) * 3600000).toISOString()
      return {
        id: item.id,
        title: item.title,
        notes: item.notes || '',
        projectId: item.projectId,
        statusId: item.statusId,
        priority: PRIORITIES[item.priority] ? item.priority : 'none',
        dueDate: item.dueOffset == null ? null : offsetISO(item.dueOffset),
        position,
        previousStatusId: item.previousStatusId || null,
        createdAt: created,
        updatedAt: created,
      }
    })
    const widgets = [
      { id: 'w-list', type: 'list', projectId: 'all' },
      { id: 'w-board', type: 'board', projectId: 'p-xstar' },
    ]
    return { projects, todos, widgets }
  }

  function defaultWidgets(projects) {
    const widgets = [{ id: 'w-list', type: 'list', projectId: 'all' }]
    const project = projects.find(p => p.id === 'p-xstar') || projects.find(p => p.id !== 'inbox') || projects[0]
    if (project) widgets.push({ id: 'w-board', type: 'board', projectId: project.id })
    return widgets
  }

  /* ============================================================
   * 状态与持久化
   * ============================================================ */
  function loadState() {
    try {
      const raw = localStorage.getItem(STORAGE_KEY)
      if (!raw) return seedState()
      const data = JSON.parse(raw)
      const ok = data && Array.isArray(data.projects) && Array.isArray(data.todos) &&
        data.projects.every(p => p && typeof p.id === 'string' && typeof p.name === 'string' && Array.isArray(p.statuses) &&
          p.statuses.some(s => s.isDone) && p.statuses.some(s => !s.isDone))
      if (!ok || !data.projects.some(p => p.id === 'inbox')) return seedState()
      const widgets = Array.isArray(data.widgets) ? data.widgets : defaultWidgets(data.projects)
      return { projects: data.projects, todos: data.todos, widgets }
    } catch {
      return seedState()
    }
  }

  function loadPrefs() {
    try {
      const prefs = JSON.parse(localStorage.getItem(PREFS_KEY) || 'null')
      return prefs && typeof prefs === 'object' ? prefs : {}
    } catch {
      return {}
    }
  }

  const state = loadState()
  const initialPrefs = loadPrefs()
  const ui = {
    panelOpen: true,
    view: ['board', 'list', 'calendar'].includes(initialPrefs.view) ? initialPrefs.view : 'board',
    filter: initialPrefs.filter || 'all',
    search: '',
    calMonth: startOfMonth(new Date()),
    modal: null,
    manageProjectId: 'inbox',
    manageCardId: state.widgets[0]?.id || null,
    pendingImport: null,
  }
  if (ui.filter !== 'all' && !state.projects.some(p => p.id === ui.filter)) ui.filter = 'all'
  if (!state.projects.some(p => p.id === ui.manageProjectId)) ui.manageProjectId = 'inbox'

  function save() {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify({ projects: state.projects, todos: state.todos, widgets: state.widgets }))
    } catch {
      toast('保存失败：浏览器本地存储不可用')
    }
  }

  function persistPrefs() {
    try {
      localStorage.setItem(PREFS_KEY, JSON.stringify({ view: ui.view, filter: ui.filter }))
    } catch { /* 偏好保存失败不影响使用 */ }
  }

  /* ============================================================
   * 查询辅助
   * ============================================================ */
  const projectById = id => state.projects.find(p => p.id === id)
  const findTask = id => state.todos.find(t => t.id === id)
  const statusOf = task => {
    const project = projectById(task?.projectId)
    return project?.statuses.find(s => s.id === task.statusId)
  }
  const firstOpenStatus = project => project?.statuses.find(s => !s.isDone) || project?.statuses[0]
  const doneStatus = project => project?.statuses.find(s => s.isDone)
  const isTaskDone = task => !!statusOf(task)?.isDone
  const matchesSearch = task => {
    const q = ui.search.trim().toLowerCase()
    if (!q) return true
    return `${task.title || ''}\n${task.notes || ''}`.toLowerCase().includes(q)
  }
  const columnTasks = (projectId, statusId) => state.todos
    .filter(t => t.projectId === projectId && t.statusId === statusId)
    .sort((a, b) => (Number(a.position) || 0) - (Number(b.position) || 0) || String(a.createdAt).localeCompare(String(b.createdAt)))
  const maxPosition = (projectId, statusId) => state.todos
    .filter(t => t.projectId === projectId && t.statusId === statusId)
    .reduce((max, t) => Math.max(max, Number(t.position) || 0), -1) + 1
  const widgetById = id => state.widgets.find(w => w.id === id)
  const CARD_MIN_SIZE = { list: { w: 290, h: 190 }, board: { w: 360, h: 230 } }
  const CARD_DEFAULT_SIZE = { list: { w: 344, h: 340 }, board: { w: 460, h: 340 } }
  const clampNumber = (value, min, max) => Math.min(Math.max(value, min), Math.max(min, max))

  function widgetMaxZ() {
    return state.widgets.reduce((max, w) => Math.max(max, Number(w.z) || 0), 0)
  }

  function findWidgetSpot(type, others) {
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
    const placed = others.filter(o => ['x', 'y', 'w', 'h'].every(k => Number.isFinite(Number(o[k]))))
    const overlaps = (x, y) => placed.some(o => {
      const ox = Number(o.x), oy = Number(o.y), ow = Number(o.w), oh = Number(o.h)
      return x < ox + ow + gap && x + w + gap > ox && y < oy + oh + gap && y + h + gap > oy
    })
    const xs = []
    const step = Math.max(120, w + gap)
    for (let x = Math.round(maxX); x >= minX - 0.5; x -= step) xs.push(Math.max(minX, Math.round(x)))
    if (!xs.includes(minX)) xs.push(minX)
    for (const x of xs) {
      for (let y = Math.round(minY); y <= maxY + 0.5; y += 28) {
        const yy = Math.min(Math.round(y), Math.round(maxY))
        if (!overlaps(x, yy)) return { x, y: yy, w: Math.round(w), h: Math.round(h) }
      }
    }
    const last = placed[placed.length - 1]
    const fallbackX = last ? clampNumber(Number(last.x) + 24, 8, Math.max(8, vw - w - 8)) : maxX
    const fallbackY = last ? clampNumber(Number(last.y) + 24, 8, Math.max(8, vh - h - 8)) : minY
    return { x: Math.round(fallbackX), y: Math.round(fallbackY), w: Math.round(w), h: Math.round(h) }
  }

  function clampWidgetRect(card) {
    const min = CARD_MIN_SIZE[card.type] || CARD_MIN_SIZE.list
    const def = CARD_DEFAULT_SIZE[card.type] || CARD_DEFAULT_SIZE.list
    const vw = window.innerWidth, vh = window.innerHeight
    const w = clampNumber(Number(card.w) || def.w, min.w, Math.max(min.w, vw - 16))
    const h = clampNumber(Number(card.h) || def.h, min.h, Math.max(min.h, vh - 16))
    const x = clampNumber(Number(card.x) || 0, 8, Math.max(8, vw - w - 8))
    const y = clampNumber(Number(card.y) || 0, 8, Math.max(8, vh - h - 8))
    const next = { x: Math.round(x), y: Math.round(y), w: Math.round(w), h: Math.round(h) }
    const changed = next.x !== card.x || next.y !== card.y || next.w !== card.w || next.h !== card.h
    Object.assign(card, next)
    return changed
  }

  function sanitizeWidgets() {
    if (!Array.isArray(state.widgets)) state.widgets = defaultWidgets(state.projects)
    const fallbackBoard = state.projects.some(p => p.id === 'inbox') ? 'inbox' : (state.projects[0]?.id || 'inbox')
    const seen = new Set()
    const next = []
    for (const widget of state.widgets) {
      if (!widget || typeof widget !== 'object') continue
      const id = String(widget.id || '')
      const type = widget.type === 'board' ? 'board' : widget.type === 'list' ? 'list' : null
      if (!id || !type || seen.has(id)) continue
      seen.add(id)
      let projectId = String(widget.projectId ?? 'all')
      if (type === 'board') {
        if (!state.projects.some(p => p.id === projectId)) projectId = fallbackBoard
      } else if (projectId !== 'all' && !state.projects.some(p => p.id === projectId)) {
        projectId = 'all'
      }
      widget.id = id
      widget.type = type
      widget.projectId = projectId
      next.push(widget)
    }
    state.widgets = next
    const placed = []
    let maxZ = 0
    for (const card of state.widgets) {
      const hasRect = ['x', 'y', 'w', 'h'].every(key => Number.isFinite(Number(card[key])))
      if (!hasRect) Object.assign(card, findWidgetSpot(card.type, placed))
      else clampWidgetRect(card)
      if (!Number.isFinite(Number(card.z))) card.z = maxZ + 1
      maxZ = Math.max(maxZ, Number(card.z) || 0)
      placed.push(card)
    }
  }

  function computeStats() {
    const open = state.todos.filter(t => !isTaskDone(t))
    const overdue = open.filter(t => t.dueDate && dayDiff(t.dueDate) < 0)
    return { total: state.todos.length, open: open.length, overdue: overdue.length, done: state.todos.length - open.length }
  }

  /* ============================================================
   * 渲染：Toast / 桌面卡片 / 完整页面
   * ============================================================ */
  function toast(message) {
    const stack = $('#toast-stack')
    if (!stack) return
    const el = document.createElement('div')
    el.className = 'toast'
    el.textContent = message
    stack.appendChild(el)
    setTimeout(() => {
      el.classList.add('out')
      setTimeout(() => el.remove(), 280)
    }, 2400)
  }

  function renderAll() {
    renderWidget()
    renderPanel()
    refreshIcons()
  }

  function sortWidgetTasks(a, b) {
    const da = a.dueDate ? dayDiff(a.dueDate) : Infinity
    const db = b.dueDate ? dayDiff(b.dueDate) : Infinity
    if (da !== db) return da - db
    const pa = PRIORITY_RANK[a.priority] ?? 0, pb = PRIORITY_RANK[b.priority] ?? 0
    if (pa !== pb) return pb - pa
    return (Number(a.position) || 0) - (Number(b.position) || 0)
  }

  function renderWidgetRow(task, showProject = true) {
    const project = projectById(task.projectId)
    const status = statusOf(task)
    if (!project || !status) return ''
    const diff = task.dueDate ? dayDiff(task.dueDate) : null
    const dueClass = diff != null && diff < 0 ? ' w-overdue' : ''
    const dueText = task.dueDate
      ? (diff < 0 ? `逾期 ${-diff} 天` : diff === 0 ? '今天' : diff === 1 ? '明天' : fmtDate(task.dueDate))
      : ''
    return `<div class="widget-row" data-task-open="${esc(task.id)}">
      <button type="button" class="task-check" data-action="toggle-task" data-task="${esc(task.id)}" title="标记为已完成" aria-label="标记为已完成">${ICON('check')}</button>
      <div class="task-text">
        <div class="w-title">${esc(task.title)}</div>
        <div class="w-meta">
          ${showProject ? `<span class="w-tag"><i style="--c:${color(project.color)}"></i>${esc(project.name)}</span>` : ''}
          <span class="w-tag"><i style="--c:${color(status.color)}"></i>${esc(status.name)}</span>
          ${dueText ? `<span class="w-tag${dueClass}">${esc(dueText)}</span>` : ''}
        </div>
      </div>
    </div>`
  }

  function widgetCardStyle(card) {
    return `left:${Math.round(card.x)}px;top:${Math.round(card.y)}px;width:${Math.round(card.w)}px;height:${Math.round(card.h)}px;z-index:${Number(card.z) || 1}`
  }

  function widgetListHTML(card) {
    const scopedProject = card.projectId !== 'all' ? projectById(card.projectId) : null
    const scopeId = scopedProject ? scopedProject.id : 'all'
    const scoped = state.todos.filter(t => scopeId === 'all' || t.projectId === scopeId)
    const openTasks = scoped.filter(t => !isTaskDone(t)).sort(sortWidgetTasks)
    const overdue = openTasks.filter(t => t.dueDate && dayDiff(t.dueDate) < 0).length
    const addProjectId = scopedProject ? scopedProject.id : 'inbox'
    const scopeLabel = scopedProject ? `${esc(scopedProject.name)} · ` : ''
    return `<section class="todo-widget widget-type-list glass desk-card" style="${widgetCardStyle(card)}" data-widget-card="${esc(card.id)}" aria-label="桌面待办列表卡片">
      <header class="widget-head" title="按住标题栏拖动卡片">
        <div class="widget-title">
          <span class="icon-badge">${ICON('square-check')}</span>
          <div>
            <h3>待办事项</h3>
            <p>${scopeLabel}${openTasks.length} 项未完成${overdue ? ` · <b>${overdue} 项逾期</b>` : ''}</p>
          </div>
        </div>
        <div class="widget-actions">
          <button type="button" class="icon-btn" data-action="open-card" data-card="${esc(card.id)}" title="打开完整待办" aria-label="打开完整待办">${ICON('arrow-up-right')}</button>
          <button type="button" class="icon-btn" data-action="new-task" data-project="${esc(addProjectId)}" title="添加待办（弹框填写表单）" aria-label="添加待办">${ICON('plus')}</button>
          <button type="button" class="icon-btn" data-action="edit-card" data-card="${esc(card.id)}" title="卡片设置" aria-label="卡片设置">${ICON('settings-2')}</button>
        </div>
      </header>
      <div class="widget-list">
        ${openTasks.length ? openTasks.map(task => renderWidgetRow(task, scopeId === 'all')).join('') : `<div class="widget-empty">${scopedProject ? `「${esc(scopedProject.name)}」暂无未完成任务` : '暂无待办，点击右上角 + 添加'}</div>`}
      </div>
      <button type="button" class="card-resize" data-card-resize="${esc(card.id)}" title="拖动调整卡片大小" aria-label="拖动调整卡片大小"></button>
    </section>`
  }

  function widgetBoardColumnHTML(project, status) {
    const tasks = columnTasks(project.id, status.id)
    return `<div class="status-col${status.isDone ? ' is-done' : ''}" data-project="${esc(project.id)}" data-status="${esc(status.id)}" style="--status-color:${color(status.color)}">
      <header class="col-head">
        <div class="col-title">
          <span class="status-dot" style="--c:${color(status.color)}"></span>
          <span class="col-name">${esc(status.name)}</span>
          ${status.isDone ? '<span class="done-tag">完成</span>' : ''}
          <b>${tasks.length}</b>
        </div>
        <button type="button" class="icon-btn" data-action="new-task" data-project="${esc(project.id)}" data-status="${esc(status.id)}" title="在「${esc(status.name)}」新建任务" aria-label="在${esc(status.name)}新建任务">${ICON('plus')}</button>
      </header>
      <div class="col-body">
        ${tasks.map(task => taskCardHTML(task)).join('')}
        ${tasks.length ? '' : `<div class="col-empty">${status.isDone ? '暂无' : '暂无任务'}</div>`}
      </div>
    </div>`
  }

  function widgetBoardHTML(card) {
    const project = projectById(card.projectId)
    if (!project) return ''
    const projectTasks = state.todos.filter(t => t.projectId === project.id)
    const openCount = projectTasks.filter(t => !isTaskDone(t)).length
    return `<section class="todo-widget widget-type-board glass desk-card" style="${widgetCardStyle(card)}" data-widget-card="${esc(card.id)}" aria-label="${esc(project.name)}项目泳道卡片">
      <header class="widget-head" title="按住标题栏拖动卡片">
        <div class="widget-title">
          <span class="icon-badge board" style="--c:${color(project.color)}">${ICON('columns-3')}</span>
          <div>
            <h3>${esc(project.name)}</h3>
            <p>项目泳道 · ${openCount} 项未完成 · ${projectTasks.length} 项</p>
          </div>
        </div>
        <div class="widget-actions">
          <button type="button" class="icon-btn" data-action="open-card" data-card="${esc(card.id)}" title="打开完整泳道图" aria-label="打开完整泳道图">${ICON('arrow-up-right')}</button>
          <button type="button" class="icon-btn" data-action="new-task" data-project="${esc(project.id)}" title="新建任务（弹框填写表单）" aria-label="新建任务">${ICON('plus')}</button>
          <button type="button" class="icon-btn" data-action="edit-card" data-card="${esc(card.id)}" title="卡片设置" aria-label="卡片设置">${ICON('settings-2')}</button>
        </div>
      </header>
      <div class="lane-cols">
        ${project.statuses.map(status => widgetBoardColumnHTML(project, status)).join('')}
      </div>
      <button type="button" class="card-resize" data-card-resize="${esc(card.id)}" title="拖动调整卡片大小" aria-label="拖动调整卡片大小"></button>
    </section>`
  }

  function renderWidget() {
    const root = $('#widget-root')
    if (!root) return
    sanitizeWidgets()
    if (ui.manageCardId && !widgetById(ui.manageCardId)) ui.manageCardId = state.widgets[0]?.id || null
    if (!state.widgets.length) {
      root.innerHTML = `<div class="desk-empty-hint">${ICON('layout-grid')}<div><b>还没有待办卡片</b><small>点击左上角「添加待办卡片」创建列表或项目泳道卡片</small></div></div>`
      return
    }
    root.innerHTML = state.widgets.map(card => card.type === 'board' ? widgetBoardHTML(card) : widgetListHTML(card)).join('')
  }

  function renderPanel(resetScroll = false) {
    const backdrop = $('#panel-backdrop')
    backdrop.hidden = !ui.panelOpen
    if (!ui.panelOpen) return
    const stats = computeStats()
    $('#page-stats').textContent = `共 ${stats.total} 项 · ${stats.open} 项未完成 · ${stats.done} 项已完成${stats.overdue ? ` · ${stats.overdue} 项逾期` : ''}`
    $$('#view-switch button').forEach(btn => {
      const active = btn.dataset.view === ui.view
      btn.classList.toggle('active', active)
      btn.setAttribute('aria-selected', String(active))
    })
    $('#project-filter').innerHTML =
      `<button type="button" class="proj-chip all-chip${ui.filter === 'all' ? ' active' : ''}" data-action="set-filter" data-project="all">全部项目</button>` +
      state.projects.map(p => {
        const count = state.todos.filter(t => t.projectId === p.id).length
        return `<button type="button" class="proj-chip${ui.filter === p.id ? ' active' : ''}" data-action="set-filter" data-project="${esc(p.id)}" title="${esc(p.name)} · ${count} 项"><i style="--c:${color(p.color)}"></i>${esc(p.name)}</button>`
      }).join('')
    const searchInput = $('#search-input')
    if (searchInput.value !== ui.search) searchInput.value = ui.search
    renderView()
    if (resetScroll) {
      const root = $('#view-root')
      if (root) root.scrollTop = 0
    }
  }

  function renderView() {
    const root = $('#view-root')
    if (ui.view === 'board') root.innerHTML = boardHTML()
    else if (ui.view === 'list') root.innerHTML = listHTML()
    else root.innerHTML = calendarHTML()
    refreshIcons()
  }

  function emptyState(icon, title, text) {
    return `<div class="empty-state">${ICON(icon)}<b>${esc(title)}</b><p>${esc(text)}</p></div>`
  }

  /* ============================================================
   * 泳道图视图
   * ============================================================ */
  function dueChipHTML(task, done) {
    if (!task.dueDate) return ''
    const diff = dayDiff(task.dueDate)
    if (diff == null) return ''
    const label = done
      ? fmtDate(task.dueDate)
      : diff < 0 ? `逾期 ${-diff} 天` : diff === 0 ? '今天' : diff === 1 ? '明天' : fmtDate(task.dueDate)
    const cls = !done && diff < 0 ? ' overdue' : !done && diff <= 1 ? ' soon' : ''
    return `<span class="chip due${cls}" title="截止 ${esc(fmtFullDate(task.dueDate))}">${ICON('calendar-days')}${esc(label)}</span>`
  }

  function priorityChipHTML(task) {
    const key = PRIORITIES[task.priority] ? task.priority : 'none'
    if (key === 'none') return ''
    return `<span class="chip prio ${key}">${ICON('flag')}${PRIORITIES[key].label}</span>`
  }

  function statusChipHTML(task) {
    const status = statusOf(task)
    if (!status) return ''
    return `<span class="chip status"><i class="s-dot" style="--c:${color(status.color)}"></i>${esc(status.name)}</span>`
  }

  function taskCardHTML(task) {
    const status = statusOf(task)
    const done = !!status?.isDone
    return `<article class="task-card${done ? ' done' : ''}" draggable="true" data-drag-task="${esc(task.id)}" data-task-open="${esc(task.id)}">
      <div class="task-main">
        <button type="button" class="task-check${done ? ' checked' : ''}" data-action="toggle-task" data-task="${esc(task.id)}" title="${done ? '标记为未完成' : '标记为已完成'}" aria-label="${done ? '标记为未完成' : '标记为已完成'}">${ICON('check')}</button>
        <div class="task-text">
          <div class="task-title">${esc(task.title)}</div>
          ${task.notes ? `<p class="task-notes">${esc(task.notes)}</p>` : ''}
          <div class="task-meta">${dueChipHTML(task, done)}${priorityChipHTML(task)}</div>
        </div>
      </div>
      <span class="task-grip" aria-hidden="true">${ICON('grip-vertical')}</span>
    </article>`
  }

  function columnHTML(project, status) {
    const tasks = columnTasks(project.id, status.id).filter(matchesSearch)
    const emptyText = ui.search.trim() ? '无匹配任务' : status.isDone ? '暂无已完成任务' : '拖入任务或点击 + 新建'
    return `<div class="status-col${status.isDone ? ' is-done' : ''}" data-project="${esc(project.id)}" data-status="${esc(status.id)}" style="--status-color:${color(status.color)}">
      <header class="col-head">
        <div class="col-title">
          <span class="status-dot" style="--c:${color(status.color)}"></span>
          <span class="col-name">${esc(status.name)}</span>
          ${status.isDone ? '<span class="done-tag">完成</span>' : ''}
          <b>${tasks.length}</b>
        </div>
        <button type="button" class="icon-btn small" data-action="new-task" data-project="${esc(project.id)}" data-status="${esc(status.id)}" title="在「${esc(status.name)}」新建任务" aria-label="在${esc(status.name)}新建任务">${ICON('plus')}</button>
      </header>
      <div class="col-body">
        ${tasks.map(taskCardHTML).join('')}
        ${tasks.length ? '' : `<div class="col-empty">${emptyText}</div>`}
      </div>
    </div>`
  }

  function projectLaneHTML(project) {
    const all = state.todos.filter(t => t.projectId === project.id)
    return `<section class="lane" data-lane="${esc(project.id)}">
      <header class="lane-head">
        <div class="lane-title">
          <span class="proj-dot" style="--c:${color(project.color)}"></span>
          <h3>${esc(project.name)}</h3>
          <span class="count-pill">${all.length} 项</span>
        </div>
        <div class="lane-actions">
          <button type="button" class="btn subtle small" data-action="manage-project" data-project="${esc(project.id)}">${ICON('settings-2')}状态设置</button>
          <button type="button" class="btn subtle small" data-action="new-task" data-project="${esc(project.id)}">${ICON('plus')}新建任务</button>
        </div>
      </header>
      <div class="lane-cols">
        ${project.statuses.map(status => columnHTML(project, status)).join('')}
      </div>
    </section>`
  }

  function boardHTML() {
    const projects = state.projects.filter(p => ui.filter === 'all' || p.id === ui.filter)
    if (!projects.length) return emptyState('columns-3', '还没有项目', '点击右上角「项目与状态」创建第一个项目。')
    return `<div class="board">${projects.map(projectLaneHTML).join('')}</div>`
  }

  /* ============================================================
   * 列表视图
   * ============================================================ */
  function listRowHTML(task) {
    const status = statusOf(task)
    const done = !!status?.isDone
    return `<div class="list-row${done ? ' done' : ''}" data-task-open="${esc(task.id)}">
      <button type="button" class="task-check${done ? ' checked' : ''}" data-action="toggle-task" data-task="${esc(task.id)}" title="${done ? '标记为未完成' : '标记为已完成'}" aria-label="${done ? '标记为未完成' : '标记为已完成'}">${ICON('check')}</button>
      <div class="row-text">
        <div class="row-title">${esc(task.title)}</div>
        ${task.notes ? `<p class="row-notes">${esc(task.notes)}</p>` : ''}
        <div class="task-meta">${statusChipHTML(task)}${dueChipHTML(task, done)}${priorityChipHTML(task)}</div>
      </div>
      <button type="button" class="icon-btn small row-edit" data-action="edit-task" data-task="${esc(task.id)}" title="编辑任务" aria-label="编辑任务">${ICON('pencil')}</button>
    </div>`
  }

  function listHTML() {
    const projects = state.projects.filter(p => ui.filter === 'all' || p.id === ui.filter)
    const defaultProjectId = ui.filter !== 'all' && projectById(ui.filter) ? ui.filter : 'inbox'
    const options = state.projects.map(p =>
      `<option value="${esc(p.id)}"${p.id === defaultProjectId ? ' selected' : ''}>${esc(p.name)}</option>`
    ).join('')
    let hasAny = false
    const groups = projects.map(project => {
      const all = state.todos.filter(t => t.projectId === project.id)
      const tasks = all.filter(matchesSearch)
      if (ui.search.trim() && !tasks.length) return ''
      if (tasks.length) hasAny = true
      const sorted = [...tasks].sort((a, b) => {
        const ad = isTaskDone(a) ? 1 : 0, bd = isTaskDone(b) ? 1 : 0
        if (ad !== bd) return ad - bd
        if (!ad) {
          const da = a.dueDate ? dayDiff(a.dueDate) : Infinity
          const db = b.dueDate ? dayDiff(b.dueDate) : Infinity
          if (da !== db) return da - db
          const pa = PRIORITY_RANK[a.priority] ?? 0, pb = PRIORITY_RANK[b.priority] ?? 0
          if (pa !== pb) return pb - pa
        }
        return (Number(a.position) || 0) - (Number(b.position) || 0)
      })
      return `<section class="list-group">
        <header class="list-group-head">
          <div class="list-group-title">
            <span class="proj-dot" style="--c:${color(project.color)}"></span>
            <h3>${esc(project.name)}</h3>
            <span class="count-pill">${tasks.length} 项</span>
          </div>
          <button type="button" class="btn subtle small" data-action="new-task" data-project="${esc(project.id)}">${ICON('plus')}新建</button>
        </header>
        ${sorted.length ? sorted.map(listRowHTML).join('') : `<div class="list-empty">${ui.search.trim() ? '没有匹配的任务' : '这个项目还没有任务'}</div>`}
      </section>`
    }).join('')
    const noSearchResult = ui.search.trim() && !hasAny
    return `<div class="list-wrap">
      <form id="quick-add-form" class="quick-add" autocomplete="off">
        ${ICON('plus')}
        <input name="title" maxlength="120" placeholder="快速添加待办，回车保存" aria-label="快速添加待办">
        <select name="projectId" aria-label="所属项目">${options}</select>
        <button type="button" class="btn primary small" data-action="quick-add">添加</button>
      </form>
      ${noSearchResult ? emptyState('search', '没有匹配的待办', '换个关键词，或清空搜索框后再试试。') : groups}
    </div>`
  }

  /* ============================================================
   * 日历视图
   * ============================================================ */
  function calTaskHTML(task) {
    const project = projectById(task.projectId)
    const status = statusOf(task)
    if (!project || !status) return ''
    return `<div class="cal-task${status.isDone ? ' done' : ''}" draggable="true" data-drag-task="${esc(task.id)}" data-task-open="${esc(task.id)}" style="--sc:${color(status.color)}" title="${esc(task.title)} · ${esc(project.name)} · ${esc(status.name)}">
      <span class="cal-proj-dot" style="--pc:${color(project.color)}"></span><span class="cal-task-title">${esc(task.title)}</span>
    </div>`
  }

  function calendarHTML() {
    const month = ui.calMonth
    const year = month.getFullYear(), m = month.getMonth()
    const today = todayISO()
    const first = new Date(year, m, 1)
    const offset = (first.getDay() + 6) % 7
    const daysInMonth = new Date(year, m + 1, 0).getDate()
    const weeks = Math.ceil((offset + daysInMonth) / 7)
    const cells = weeks * 7
    const baseTasks = state.todos.filter(t => (ui.filter === 'all' || t.projectId === ui.filter) && matchesSearch(t))
    const byDate = new Map()
    baseTasks.forEach(task => {
      if (!task.dueDate) return
      if (!byDate.has(task.dueDate)) byDate.set(task.dueDate, [])
      byDate.get(task.dueDate).push(task)
    })
    const sortDayTasks = list => list.sort((a, b) => {
      const ad = isTaskDone(a) ? 1 : 0, bd = isTaskDone(b) ? 1 : 0
      if (ad !== bd) return ad - bd
      return (Number(a.position) || 0) - (Number(b.position) || 0)
    })
    byDate.forEach(sortDayTasks)
    const weekdays = ['周一', '周二', '周三', '周四', '周五', '周六', '周日']
    let dayCells = ''
    for (let i = 0; i < cells; i++) {
      const date = new Date(year, m, 1 - offset + i)
      const iso = toISO(date)
      const other = date.getMonth() !== m
      const isToday = iso === today
      const weekend = i % 7 >= 5
      const dayTasks = byDate.get(iso) || []
      dayCells += `<div class="cal-day${other ? ' other-month' : ''}${isToday ? ' today' : ''}${weekend ? ' weekend' : ''}" data-date="${iso}">
        <div class="cal-day-head">
          <span class="day-num">${date.getDate()}</span>
          <button type="button" class="cal-add" data-action="new-task-day" data-date="${iso}" title="在 ${fmtFullDate(iso)} 新建任务" aria-label="在${fmtFullDate(iso)}新建任务">${ICON('plus')}</button>
        </div>
        <div class="cal-tasks">
          ${dayTasks.slice(0, 4).map(calTaskHTML).join('')}
          ${dayTasks.length > 4 ? `<span class="cal-more">还有 ${dayTasks.length - 4} 项</span>` : ''}
        </div>
      </div>`
    }
    const undated = baseTasks.filter(t => !t.dueDate).sort((a, b) => {
      const ad = isTaskDone(a) ? 1 : 0, bd = isTaskDone(b) ? 1 : 0
      if (ad !== bd) return ad - bd
      return (Number(a.position) || 0) - (Number(b.position) || 0)
    })
    const undatedHTML = undated.length
      ? undated.map(calTaskHTML).join('')
      : `<div class="undated-empty">${ui.search.trim() ? '没有匹配的未安排任务' : '没有未安排日期的任务'}</div>`
    return `<div class="cal-layout">
      <div class="cal-scroll">
        <section class="cal-card" aria-label="待办日历">
          <div class="cal-toolbar">
            <h3>${year}年${m + 1}月</h3>
            <div class="cal-nav">
              <button type="button" class="icon-btn small" data-action="cal-prev" title="上个月" aria-label="上个月">${ICON('chevron-left')}</button>
              <button type="button" class="btn subtle small" data-action="cal-today">今天</button>
              <button type="button" class="icon-btn small" data-action="cal-next" title="下个月" aria-label="下个月">${ICON('chevron-right')}</button>
            </div>
          </div>
          <div class="cal-weekdays">${weekdays.map(day => `<span>${day}</span>`).join('')}</div>
          <div class="cal-grid">${dayCells}</div>
        </section>
      </div>
      <aside class="cal-side">
        <section class="side-card">
          <header><h4>${ICON('inbox')}未安排日期</h4><span class="count-pill">${undated.length}</span></header>
          <div class="undated-list" data-undated>${undatedHTML}</div>
        </section>
        <p class="cal-tip">${ICON('info')}拖动任务到其他日期即可改期；拖到「未安排日期」可清除日期。点击日期右上角的 + 可在当天新建任务。</p>
      </aside>
    </div>`
  }

  /* ============================================================
   * 弹窗基础
   * ============================================================ */
  function showModal(html, cls = '', focusSelector = null) {
    const backdrop = $('#modal-backdrop')
    const modal = $('#modal')
    modal.className = `modal${cls ? ' ' + cls : ''}`
    modal.innerHTML = html
    backdrop.hidden = false
    refreshIcons()
    if (focusSelector) {
      const target = $(focusSelector, modal)
      if (target) {
        target.focus()
        if (target.tagName === 'INPUT' && target.select && target.type !== 'date' && target.type !== 'color') target.select()
      }
    }
  }

  function closeModal() {
    const backdrop = $('#modal-backdrop')
    const modal = $('#modal')
    backdrop.hidden = true
    modal.innerHTML = ''
    ui.modal = null
    ui.pendingImport = null
  }

  let confirmAction = null

  function askConfirm({ title = '请确认', message = '', confirmLabel = '确定', icon = 'trash-2', danger = true, onConfirm }) {
    const backdrop = $('#confirm-backdrop')
    confirmAction = onConfirm || null
    backdrop.innerHTML = `<div class="modal confirm-modal" role="alertdialog" aria-modal="true">
      <div class="confirm-head">
        <span class="confirm-icon${danger ? ' danger' : ''}">${ICON(icon)}</span>
        <div><h3>${esc(title)}</h3><p>${esc(message)}</p></div>
      </div>
      <div class="modal-foot">
        <span class="spacer"></span>
        <button type="button" class="btn ghost" data-confirm="no">取消</button>
        <button type="button" class="btn ${danger ? 'danger' : 'primary'}" data-confirm="yes">${esc(confirmLabel)}</button>
      </div>
    </div>`
    backdrop.hidden = false
    refreshIcons()
    backdrop.querySelector('[data-confirm="yes"]')?.focus()
  }

  function closeConfirm(run = false) {
    const backdrop = $('#confirm-backdrop')
    if (!backdrop || backdrop.hidden) return
    const action = confirmAction
    confirmAction = null
    backdrop.hidden = true
    backdrop.innerHTML = ''
    if (run && action) action()
  }

  $('#confirm-backdrop').addEventListener('click', event => {
    const target = event.target instanceof Element ? event.target : event.target?.parentElement
    const button = target?.closest('[data-confirm]')
    if (button) {
      event.preventDefault()
      closeConfirm(button.dataset.confirm === 'yes')
      return
    }
    if (event.target === event.currentTarget) closeConfirm(false)
  })

  function openPanel() {
    ui.panelOpen = true
    renderPanel(true)
    refreshIcons()
  }

  function closePanel() {
    if (ui.modal) {
      closeModal()
      return
    }
    ui.panelOpen = false
    renderPanel()
  }

  /* ============================================================
   * 任务编辑
   * ============================================================ */
  function openTaskEditor(taskId = null, prefill = {}) {
    const task = taskId ? findTask(taskId) : null
    if (taskId && !task) return
    let projectId = task?.projectId || prefill.projectId || (ui.filter !== 'all' ? ui.filter : 'inbox')
    if (!projectById(projectId)) projectId = 'inbox'
    const project = projectById(projectId) || state.projects[0]
    if (!project) {
      toast('请先创建一个项目')
      return
    }
    let statusId = task?.statusId || prefill.statusId
    if (!statusId || !project.statuses.some(s => s.id === statusId)) statusId = firstOpenStatus(project)?.id || project.statuses[0]?.id
    const draft = {
      title: task?.title || '',
      notes: task?.notes || '',
      projectId: project.id,
      statusId,
      priority: task?.priority && PRIORITIES[task.priority] ? task.priority : 'none',
      dueDate: task?.dueDate || prefill.dueDate || '',
    }
    ui.modal = { type: 'task', taskId: task?.id || null }
    showModal(taskFormHTML(draft, task), '', '[name="title"]')
  }

  function taskFormHTML(draft, task) {
    const project = projectById(draft.projectId) || state.projects[0]
    const projectOptions = state.projects.map(p =>
      `<option value="${esc(p.id)}"${p.id === draft.projectId ? ' selected' : ''}>${esc(p.name)}</option>`
    ).join('')
    const statusOptions = project.statuses.map(s =>
      `<option value="${esc(s.id)}" data-done="${s.isDone ? 1 : 0}"${s.id === draft.statusId ? ' selected' : ''}>${esc(s.name)}${s.isDone ? ' ✓' : ''}</option>`
    ).join('')
    const priority = PRIORITIES[draft.priority] ? draft.priority : 'none'
    return `<form id="task-form" data-task-id="${esc(task?.id || '')}" autocomplete="off">
      <header class="modal-head">
        <div>
          <h2>${task ? '编辑任务' : '新建任务'}</h2>
          <p>${task ? '修改后会立即保存到本地。' : '填写任务信息，保存后会出现在对应的项目和状态泳道中。'}</p>
        </div>
        <button type="button" class="icon-btn" data-action="close-modal" aria-label="关闭">${ICON('x')}</button>
      </header>
      <label class="field"><span>标题</span><input name="title" required maxlength="120" value="${esc(draft.title)}" placeholder="要做什么？" autofocus></label>
      <label class="field" style="margin-top:12px"><span>备注</span><textarea name="notes" maxlength="1000" rows="3" placeholder="补充说明（可选）">${esc(draft.notes)}</textarea></label>
      <div class="field-row">
        <label class="field"><span>所属项目</span><select name="projectId">${projectOptions}</select></label>
        <label class="field"><span>状态（泳道）</span><select name="statusId">${statusOptions}</select></label>
      </div>
      <div class="field-row">
        <label class="field"><span>截止日期</span><input type="date" name="dueDate" value="${esc(draft.dueDate)}"></label>
        <div class="field">
          <span>优先级</span>
          <div class="priority-pick">
            ${Object.entries(PRIORITIES).map(([key, val]) => `<button type="button" class="${key === priority ? 'active' : ''}" data-action="pick-priority" data-priority="${key}">${val.label}</button>`).join('')}
          </div>
          <input type="hidden" name="priority" value="${priority}">
        </div>
      </div>
      <footer class="modal-foot">
        ${task ? `<button type="button" class="btn danger-ghost" data-action="delete-task">${ICON('trash-2')}删除任务</button>` : ''}
        <span class="spacer"></span>
        <button type="button" class="btn ghost" data-action="close-modal">取消</button>
        <button type="button" class="btn primary" data-action="save-task">${task ? '保存修改' : '创建任务'}</button>
      </footer>
    </form>`
  }

  function saveTaskForm(form) {
    const fd = new FormData(form)
    const title = String(fd.get('title') || '').trim()
    if (!title) {
      toast('请输入任务标题')
      form.elements.title?.focus()
      return
    }
    if (title.length > 120) {
      toast('标题不能超过 120 个字符')
      return
    }
    const project = projectById(fd.get('projectId'))
    const status = project?.statuses.find(s => s.id === fd.get('statusId'))
    if (!project || !status) {
      toast('请选择有效的项目和状态')
      return
    }
    const dueRaw = String(fd.get('dueDate') || '').trim()
    if (dueRaw && !isValidISO(dueRaw)) {
      toast('截止日期格式不正确')
      return
    }
    const priority = PRIORITIES[fd.get('priority')] ? fd.get('priority') : 'none'
    const notes = String(fd.get('notes') || '').trim().slice(0, 1000)
    const taskId = form.dataset.taskId || ''
    if (taskId) {
      const task = findTask(taskId)
      if (!task) {
        toast('任务不存在，可能已经被删除')
        closeModal()
        renderAll()
        return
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
      task.dueDate = dueRaw || null
      if (moved) task.position = nextPosition
      task.updatedAt = nowISO()
      save()
      closeModal()
      renderAll()
      toast('任务已更新')
    } else {
      const task = {
        id: uid('t'),
        title,
        notes,
        projectId: project.id,
        statusId: status.id,
        priority,
        dueDate: dueRaw || null,
        position: maxPosition(project.id, status.id),
        previousStatusId: status.isDone ? (project.statuses.find(s => !s.isDone)?.id ?? null) : null,
        createdAt: nowISO(),
        updatedAt: nowISO(),
      }
      state.todos.push(task)
      save()
      closeModal()
      renderAll()
      toast(`已添加到「${project.name} · ${status.name}」`)
    }
  }

  function toggleTask(taskId) {
    const task = findTask(taskId)
    if (!task) return
    const project = projectById(task.projectId)
    if (!project) return
    const status = statusOf(task)
    const done = doneStatus(project)
    const open = firstOpenStatus(project)
    if (!done || !open) {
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
    save()
    renderAll()
  }

  function deleteCurrentTask() {
    const taskId = ui.modal?.taskId
    const task = findTask(taskId)
    if (!task) return
    askConfirm({
      title: '删除任务',
      message: `删除任务「${task.title}」？删除后无法恢复。`,
      confirmLabel: '删除任务',
      onConfirm: () => {
        state.todos = state.todos.filter(t => t.id !== taskId)
        save()
        closeModal()
        renderAll()
        toast('任务已删除')
      },
    })
  }

  function moveTask(taskId, targetProjectId, targetStatusId, beforeId) {
    const task = findTask(taskId)
    const target = projectById(targetProjectId)
    const targetStatus = target?.statuses.find(s => s.id === targetStatusId)
    if (!task || !target || !targetStatus) return false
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
    save()
    renderAll()
    return true
  }

  /* ============================================================
   * 项目与状态管理
   * ============================================================ */
  function openProjectManager(projectId = null) {
    let nextId = projectId || ui.manageProjectId || 'inbox'
    if (!projectById(nextId)) nextId = ui.filter !== 'all' && projectById(ui.filter) ? ui.filter : (state.projects[0]?.id || 'inbox')
    ui.manageProjectId = nextId
    if (!projectById(ui.manageProjectId)) ui.manageProjectId = state.projects[0]?.id || ''
    ui.modal = { type: 'projects' }
    showModal(projectManagerHTML(), 'wide')
  }

  function rerenderProjectManager() {
    if (ui.modal?.type !== 'projects') return
    const modal = $('#modal')
    if (!modal || $('#modal-backdrop').hidden) return
    modal.innerHTML = projectManagerHTML()
    refreshIcons()
  }

  function projectManagerHTML() {
    const project = projectById(ui.manageProjectId)
    if (!project) return ''
    const projectButtons = state.projects.map(p => {
      const count = state.todos.filter(t => t.projectId === p.id).length
      return `<button type="button" class="manage-proj${p.id === project.id ? ' active' : ''}" data-action="manage-select-project" data-project="${esc(p.id)}">
        <span class="proj-dot" style="--c:${color(p.color)}"></span><span class="m-name">${esc(p.name)}</span><span class="m-count">${count}</span>
      </button>`
    }).join('')
    const statusRows = project.statuses.map((status, index) => `<div class="status-row" data-status-row="${esc(status.id)}">
      <input type="color" data-status-color value="${color(status.color)}" aria-label="${esc(status.name)}的颜色" title="状态颜色">
      <input type="text" data-status-name value="${esc(status.name)}" maxlength="16" aria-label="状态名称" placeholder="状态名称">
      <label class="status-done-toggle" title="设为该项目的完成状态"><input type="radio" name="done-status" data-status-done value="${esc(status.id)}"${status.isDone ? ' checked' : ''}>完成状态</label>
      <div class="status-tools">
        <button type="button" class="icon-btn" data-action="move-status" data-dir="-1" data-status="${esc(status.id)}" ${index === 0 ? 'disabled' : ''} title="上移" aria-label="上移">${ICON('chevron-up')}</button>
        <button type="button" class="icon-btn" data-action="move-status" data-dir="1" data-status="${esc(status.id)}" ${index === project.statuses.length - 1 ? 'disabled' : ''} title="下移" aria-label="下移">${ICON('chevron-down')}</button>
        <button type="button" class="icon-btn" data-action="delete-status" data-status="${esc(status.id)}" title="删除状态" aria-label="删除状态">${ICON('trash-2')}</button>
      </div>
    </div>`).join('')
    return `<header class="modal-head">
      <div>
        <h2>项目与状态</h2>
        <p>每个项目拥有独立的状态泳道。可自定义状态名称、颜色、顺序，并指定一个「完成状态」。</p>
      </div>
      <button type="button" class="icon-btn" data-action="close-modal" aria-label="关闭">${ICON('x')}</button>
    </header>
    <div class="manage-grid">
      <aside class="manage-side">
        <div class="manage-label">项目</div>
        <div class="manage-proj-list">${projectButtons}</div>
        <form id="add-project-form" class="add-inline" autocomplete="off">
          <input name="name" maxlength="24" placeholder="新项目名称" aria-label="新项目名称">
          <button type="button" class="btn primary small" data-action="add-project">${ICON('plus')}添加</button>
        </form>
      </aside>
      <section class="manage-detail">
        <div class="detail-top">
          <label class="field"><span>项目名称</span><input type="text" data-project-name value="${esc(project.name)}" maxlength="24" aria-label="项目名称"></label>
          <label class="field color-field"><span>项目颜色</span><input type="color" data-project-color value="${color(project.color)}" aria-label="项目颜色"></label>
          <button type="button" class="btn danger-ghost" data-action="delete-project" data-project="${esc(project.id)}" ${project.id === 'inbox' ? 'disabled' : ''} title="${project.id === 'inbox' ? '收件箱不能删除' : '删除项目，任务迁移到收件箱'}">${ICON('trash-2')}删除项目</button>
        </div>
        <div class="status-head">
          <b>状态泳道（${project.statuses.length}）</b>
          <small>新项目自动包含默认状态；单选设置完成状态</small>
        </div>
        <div class="status-list">${statusRows}</div>
        <button type="button" class="btn dashed" data-action="add-status">${ICON('plus')}添加状态</button>
        <p class="manage-note">提示：勾选任务时，任务会移动到该项目的「完成状态」；取消勾选会回到之前的状态。删除仍含任务的状态时，任务会自动迁移到同类型的其他状态。</p>
      </section>
    </div>
    <footer class="modal-foot">
      <button type="button" class="btn subtle" data-action="reset-demo">${ICON('rotate-ccw')}恢复示例数据</button>
      <span class="spacer"></span>
      <button type="button" class="btn primary" data-action="close-modal">完成</button>
    </footer>`
  }

  function addProject(form) {
    const fd = new FormData(form)
    const name = String(fd.get('name') || '').trim()
    if (!name) {
      toast('请输入项目名称')
      return
    }
    if (name.length > 24) {
      toast('项目名称不能超过 24 个字符')
      return
    }
    if (state.projects.some(p => p.name.trim().toLowerCase() === name.toLowerCase())) {
      toast('已存在同名项目')
      form.elements.name?.focus()
      return
    }
    const project = {
      id: uid('p'),
      name,
      color: PALETTE[state.projects.length % PALETTE.length],
      statuses: defaultStatuses(),
      createdAt: nowISO(),
    }
    state.projects.push(project)
    ui.manageProjectId = project.id
    save()
    renderAll()
    rerenderProjectManager()
    toast(`已创建项目「${name}」，包含 ${project.statuses.length} 个默认状态`)
  }

  function addStatus() {
    const project = projectById(ui.manageProjectId)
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
    save()
    renderAll()
    rerenderProjectManager()
  }

  function moveStatus(statusId, dir) {
    const project = projectById(ui.manageProjectId)
    if (!project) return
    const index = project.statuses.findIndex(s => s.id === statusId)
    const next = index + dir
    if (index < 0 || next < 0 || next >= project.statuses.length) return
    const [status] = project.statuses.splice(index, 1)
    project.statuses.splice(next, 0, status)
    save()
    renderAll()
    rerenderProjectManager()
  }

  function deleteStatus(statusId) {
    const project = projectById(ui.manageProjectId)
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
    const affected = state.todos.filter(t => t.projectId === project.id && t.statusId === statusId)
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
      save()
      renderAll()
      rerenderProjectManager()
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

  function deleteProject(projectId) {
    const project = projectById(projectId)
    if (!project) return
    if (project.id === 'inbox') {
      toast('收件箱是默认项目，不能删除')
      return
    }
    const inbox = projectById('inbox')
    const inboxOpen = firstOpenStatus(inbox)
    const inboxDone = doneStatus(inbox)
    if (!inboxOpen || !inboxDone) {
      toast('默认收件箱状态异常，无法迁移任务')
      return
    }
    const affected = state.todos.filter(t => t.projectId === project.id)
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
        state.projects = state.projects.filter(p => p.id !== project.id)
        state.widgets.forEach(card => {
          if (card.type === 'board' && card.projectId === project.id) card.projectId = 'inbox'
          else if (card.projectId === project.id) card.projectId = 'all'
        })
        if (ui.filter === project.id) ui.filter = 'all'
        ui.manageProjectId = 'inbox'
        save()
        persistPrefs()
        renderAll()
        rerenderProjectManager()
        toast(`已删除项目「${project.name}」`)
      },
    })
  }

  function resetDemo() {
    askConfirm({
      title: '恢复示例数据',
      message: '恢复示例数据会覆盖当前全部待办、项目和状态，确定继续？',
      confirmLabel: '恢复示例数据',
      icon: 'rotate-ccw',
      danger: false,
      onConfirm: () => {
        const fresh = seedState()
        state.projects = fresh.projects
        state.todos = fresh.todos
        state.widgets = fresh.widgets
        ui.filter = 'all'
        ui.search = ''
        ui.manageProjectId = 'inbox'
        ui.manageCardId = fresh.widgets[0]?.id || null
        ui.view = 'board'
        ui.calMonth = startOfMonth(new Date())
        save()
        persistPrefs()
        renderAll()
        rerenderProjectManager()
        rerenderCardManager()
        const root = $('#view-root')
        if (root) root.scrollTop = 0
        toast('已恢复示例数据')
      },
    })
  }

  /* ============================================================
   * 桌面卡片管理
   * ============================================================ */
  function describeWidget(card) {
    if (!card) return { icon: 'layout-grid', title: '', subtitle: '' }
    if (card.type === 'board') {
      const project = projectById(card.projectId)
      return {
        icon: 'columns-3',
        title: project ? project.name : '项目泳道',
        subtitle: project ? `项目泳道 · ${project.statuses.length} 条状态` : '项目泳道',
      }
    }
    const project = card.projectId !== 'all' ? projectById(card.projectId) : null
    return {
      icon: 'list-todo',
      title: '待办列表',
      subtitle: project ? `项目范围 · ${project.name}` : '全部项目',
    }
  }

  function openCardManager(cardId = null) {
    let selectedId = cardId || ui.manageCardId || state.widgets[0]?.id || null
    if (selectedId && !widgetById(selectedId)) selectedId = state.widgets[0]?.id || null
    ui.manageCardId = selectedId
    ui.modal = { type: 'cards' }
    showModal(cardManagerHTML(), 'card-modal')
  }

  function rerenderCardManager() {
    if (ui.modal?.type !== 'cards') return
    const modal = $('#modal')
    if (!modal || $('#modal-backdrop').hidden) return
    modal.innerHTML = cardManagerHTML()
    refreshIcons()
  }

  function addWidget() {
    const spot = findWidgetSpot('list', state.widgets)
    const card = {
      id: uid('w'),
      type: 'list',
      projectId: 'all',
      ...spot,
      z: widgetMaxZ() + 1,
    }
    state.widgets.push(card)
    ui.manageCardId = card.id
    save()
    return card
  }

  function resetCardLayout(cardId) {
    const card = widgetById(cardId)
    if (!card) return
    const others = state.widgets.filter(w => w.id !== cardId)
    const spot = findWidgetSpot(card.type, others)
    Object.assign(card, spot, { z: widgetMaxZ() + 1 })
    save()
    renderWidget()
    rerenderCardManager()
    toast('已重置卡片位置和大小')
  }

  function setCardType(type) {
    const card = widgetById(ui.manageCardId)
    if (!card || !['list', 'board'].includes(type) || card.type === type) return
    card.type = type
    if (type === 'list') {
      card.projectId = 'all'
    } else {
      card.projectId = ui.filter !== 'all' && projectById(ui.filter) ? ui.filter : (state.projects.some(p => p.id === 'inbox') ? 'inbox' : state.projects[0].id)
    }
    const min = CARD_MIN_SIZE[type]
    if (card.w < min.w) card.w = min.w
    if (card.h < min.h) card.h = min.h
    if (type === 'board' && card.w < CARD_DEFAULT_SIZE.board.w) {
      const available = window.innerWidth - card.x - 8
      card.w = Math.max(min.w, Math.min(CARD_DEFAULT_SIZE.board.w, available))
    }
    clampWidgetRect(card)
    save()
    renderWidget()
    rerenderCardManager()
  }

  function deleteCard(cardId) {
    const card = widgetById(cardId)
    if (!card) return
    const info = describeWidget(card)
    askConfirm({
      title: '删除卡片',
      message: `从桌面移除「${info.title}」卡片？不会删除任何任务数据。`,
      confirmLabel: '删除卡片',
      onConfirm: () => {
        state.widgets = state.widgets.filter(w => w.id !== cardId)
        if (ui.manageCardId === cardId) ui.manageCardId = state.widgets[0]?.id || null
        save()
        renderWidget()
        rerenderCardManager()
        toast('已移除桌面卡片')
      },
    })
  }

  function openCardFull(cardId) {
    const card = widgetById(cardId)
    if (!card) return
    ui.panelOpen = true
    ui.search = ''
    if (card.type === 'board') {
      ui.view = 'board'
      ui.filter = projectById(card.projectId) ? card.projectId : 'all'
    } else {
      ui.view = 'list'
      ui.filter = card.projectId !== 'all' && projectById(card.projectId) ? card.projectId : 'all'
    }
    persistPrefs()
    renderPanel(true)
    refreshIcons()
  }

  function cardManagerHTML() {
    const selected = widgetById(ui.manageCardId)
    const items = state.widgets.map(card => {
      const info = describeWidget(card)
      return `<button type="button" class="card-item${selected?.id === card.id ? ' active' : ''}" data-action="card-select" data-card="${esc(card.id)}">
        <span class="card-item-icon">${ICON(info.icon)}</span>
        <span class="card-item-text"><b>${esc(info.title)}</b><small>${esc(info.subtitle)}</small></span>
      </button>`
    }).join('')
    let detail = ''
    if (selected) {
      const isBoard = selected.type === 'board'
      const project = isBoard
        ? projectById(selected.projectId)
        : (selected.projectId !== 'all' ? projectById(selected.projectId) : null)
      const projectOptions =
        (isBoard ? '' : `<option value="all"${selected.projectId === 'all' ? ' selected' : ''}>全部项目</option>`) +
        state.projects.map(p => `<option value="${esc(p.id)}"${p.id === selected.projectId ? ' selected' : ''}>${esc(p.name)}</option>`).join('')
      const scopeText = isBoard
        ? (project ? `泳道将按「${project.name}」的状态分列：${project.statuses.map(s => s.name).join(' / ')}` : '请选择要展示的项目')
        : (project ? `仅展示「${project.name}」中未完成的待办` : '展示所有项目中未完成的待办')
      detail = `<div class="card-detail-body">
        <div class="card-type-pick">
          <button type="button" class="type-option${!isBoard ? ' active' : ''}" data-action="card-set-type" data-type="list">
            <span class="type-option-icon">${ICON('list-todo')}</span>
            <b>待办列表</b>
            <small>以清单展示未完成的待办；点击卡片右上角 + 图标弹框填写表单添加。</small>
          </button>
          <button type="button" class="type-option${isBoard ? ' active' : ''}" data-action="card-set-type" data-type="board">
            <span class="type-option-icon">${ICON('columns-3')}</span>
            <b>项目泳道</b>
            <small>按所选项目自己的状态分列展示，可直接拖动任务改变状态或排序。</small>
          </button>
        </div>
        <label class="field" style="margin-top:14px">
          <span>${isBoard ? '选择项目' : '项目范围'}</span>
          <select data-card-project>${projectOptions}</select>
        </label>
        <p class="card-scope-note">${ICON('info')}<span>${esc(scopeText)}</span></p>
        <div class="card-detail-foot">
          <div class="card-detail-actions">
            <button type="button" class="btn subtle" data-action="reset-card-layout" data-card="${esc(selected.id)}">${ICON('rotate-ccw')}重置位置与大小</button>
            <button type="button" class="btn danger-ghost" data-action="delete-card" data-card="${esc(selected.id)}">${ICON('trash-2')}删除卡片</button>
          </div>
          <small>拖动卡片标题栏移动，拖动右下角手柄调整大小</small>
        </div>
      </div>`
    } else {
      detail = `<div class="empty-state card-empty-detail">${ICON('layout-grid')}<b>还没有桌面卡片</b><p>点击左侧「添加卡片」创建一张待办列表或项目泳道卡片。</p></div>`
    }
    return `<header class="modal-head">
      <div>
        <h2>桌面卡片</h2>
        <p>桌面可添加任意多张待办卡片：列表卡片展示待办清单，项目泳道卡片按项目状态分列展示。</p>
      </div>
      <button type="button" class="icon-btn" data-action="close-modal" aria-label="关闭">${ICON('x')}</button>
    </header>
    <div class="card-manage-grid">
      <aside class="manage-side">
        <div class="manage-label">卡片（${state.widgets.length}）</div>
        <div class="card-item-list">${items || '<div class="card-empty-side">暂无卡片</div>'}</div>
        <button type="button" class="btn dashed card-add-btn" data-action="card-add">${ICON('plus')}添加卡片</button>
      </aside>
      <section class="card-detail-panel">${detail}</section>
    </div>
    <footer class="modal-foot">
      <span class="spacer"></span>
      <button type="button" class="btn primary" data-action="close-modal">完成</button>
    </footer>`
  }

  /* ============================================================
   * 导入 / 导出
   * ============================================================ */
  function exportTodos() {
    const data = {
      format: 'xstar.todo',
      version: 1,
      exportedAt: nowISO(),
      projects: state.projects,
      todos: state.todos,
      widgets: state.widgets,
    }
    const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = `xstar-todos-${todayISO().replaceAll('-', '')}.json`
    document.body.appendChild(a)
    a.click()
    a.remove()
    setTimeout(() => URL.revokeObjectURL(url), 1000)
    toast(`已导出 ${state.projects.length} 个项目、${state.todos.length} 个任务`)
  }

  function validateImport(data) {
    if (!data || typeof data !== 'object' || Array.isArray(data)) return { ok: false, error: '文件内容格式不正确' }
    if (data.format !== 'xstar.todo') return { ok: false, error: '不是 XStar 待办导出文件' }
    if (data.version !== 1) return { ok: false, error: '不支持的导出文件版本' }
    if (!Array.isArray(data.projects) || !Array.isArray(data.todos)) return { ok: false, error: '缺少项目或任务列表' }
    if (data.projects.length > 100) return { ok: false, error: '项目数量超过限制（100）' }
    if (data.todos.length > 2000) return { ok: false, error: '任务数量超过限制（2000）' }
    const projects = []
    const projectIds = new Set()
    const statusIds = new Set()
    for (const p of data.projects) {
      if (!p || typeof p !== 'object') return { ok: false, error: '项目数据无效' }
      const id = String(p.id || '')
      const name = String(p.name || '').trim()
      if (!id || projectIds.has(id)) return { ok: false, error: '项目 ID 缺失或重复' }
      if (!name || name.length > 24) return { ok: false, error: '项目名称无效或超过 24 个字符' }
      if (!Array.isArray(p.statuses) || !p.statuses.length || p.statuses.length > 20) return { ok: false, error: `项目「${name}」的状态无效` }
      const statuses = []
      const localStatusIds = new Set()
      for (const s of p.statuses) {
        if (!s || typeof s !== 'object') return { ok: false, error: '状态数据无效' }
        const sid = String(s.id || '')
        const sname = String(s.name || '').trim()
        if (!sid || localStatusIds.has(sid) || statusIds.has(sid)) return { ok: false, error: `项目「${name}」的状态 ID 缺失或重复` }
        if (!sname || sname.length > 16) return { ok: false, error: '状态名称无效或超过 16 个字符' }
        localStatusIds.add(sid)
        statusIds.add(sid)
        statuses.push({ id: sid, name: sname, color: color(s.color), isDone: !!s.isDone })
      }
      if (!statuses.some(s => s.isDone) || !statuses.some(s => !s.isDone)) {
        return { ok: false, error: `项目「${name}」需要至少一个普通状态和一个完成状态` }
      }
      projects.push({ id, name, color: color(p.color), statuses })
      projectIds.add(id)
    }
    const projectMap = new Map(projects.map(p => [p.id, p]))
    const todos = []
    const taskIds = new Set()
    for (const t of data.todos) {
      if (!t || typeof t !== 'object') return { ok: false, error: '任务数据无效' }
      const id = String(t.id || '')
      const title = String(t.title || '').trim()
      if (!id || taskIds.has(id)) return { ok: false, error: '任务 ID 缺失或重复' }
      if (!title || title.length > 120) return { ok: false, error: '任务标题为空或超过 120 个字符' }
      const project = projectMap.get(String(t.projectId || ''))
      if (!project) return { ok: false, error: `任务「${title}」引用了不存在的项目` }
      const status = project.statuses.find(s => s.id === String(t.statusId || ''))
      if (!status) return { ok: false, error: `任务「${title}」引用了不属于该项目状态` }
      const due = t.dueDate == null || t.dueDate === '' ? null : String(t.dueDate)
      if (due && !isValidISO(due)) return { ok: false, error: `任务「${title}」的截止日期无效` }
      const priority = PRIORITIES[t.priority] ? t.priority : 'none'
      const previousStatusId = status.isDone
        ? (t.previousStatusId && project.statuses.some(s => s.id === t.previousStatusId && !s.isDone)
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
        dueDate: due,
        position: Number.isFinite(Number(t.position)) ? Number(t.position) : 0,
        previousStatusId,
        createdAt: typeof t.createdAt === 'string' ? t.createdAt : nowISO(),
        updatedAt: typeof t.updatedAt === 'string' ? t.updatedAt : nowISO(),
      })
      taskIds.add(id)
    }
    let widgets = null
    if (data.widgets !== undefined) {
      if (!Array.isArray(data.widgets)) return { ok: false, error: '桌面卡片数据无效' }
      if (data.widgets.length > 50) return { ok: false, error: '桌面卡片数量超过限制（50）' }
      widgets = []
      const widgetIds = new Set()
      const fallbackBoard = projectMap.has('inbox') ? 'inbox' : (projects[0]?.id || 'inbox')
      for (const w of data.widgets) {
        if (!w || typeof w !== 'object') return { ok: false, error: '桌面卡片数据无效' }
        const wid = String(w.id || '')
        const type = w.type === 'board' ? 'board' : w.type === 'list' ? 'list' : null
        if (!wid || widgetIds.has(wid)) return { ok: false, error: '桌面卡片 ID 缺失或重复' }
        if (!type) return { ok: false, error: '桌面卡片类型无效' }
        widgetIds.add(wid)
        let projectId = String(w.projectId ?? 'all')
        if (type === 'board') {
          if (!projectMap.has(projectId)) projectId = fallbackBoard
        } else if (projectId !== 'all' && !projectMap.has(projectId)) {
          projectId = 'all'
        }
        const entry = { id: wid, type, projectId }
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
    return { ok: true, data: { projects, todos, widgets } }
  }

  function openImportModal(data) {
    ui.pendingImport = data
    const projectCount = data.projects.length
    const statusCount = data.projects.reduce((n, p) => n + p.statuses.length, 0)
    const taskCount = data.todos.length
    const cardStat = data.widgets
      ? `<div class="import-stat"><b>${data.widgets.length}</b><span>张桌面卡片</span></div>`
      : `<div class="import-stat"><b>默认</b><span>替换时生成 1 张列表卡片</span></div>`
    showModal(`<header class="modal-head">
      <div>
        <h2>导入待办数据</h2>
        <p>文件已通过格式校验，请选择导入方式。</p>
      </div>
      <button type="button" class="icon-btn" data-action="close-modal" aria-label="关闭">${ICON('x')}</button>
    </header>
    <div class="import-summary">
      <div class="import-stat"><b>${projectCount}</b><span>个项目 · ${statusCount} 个状态</span></div>
      <div class="import-stat"><b>${taskCount}</b><span>个任务</span></div>
      ${cardStat}
    </div>
    <div class="import-modes">
      <button type="button" class="import-mode" data-action="import-replace">
        ${ICON('upload')}
        <span><b>替换现有数据</b><small>用导入文件覆盖当前全部项目、状态和任务；默认收件箱如果缺失会自动补回。</small></span>
      </button>
      <button type="button" class="import-mode" data-action="import-append">
        ${ICON('folder-plus')}
        <span><b>追加为新项目</b><small>把导入的项目复制为新项目并重新生成 ID，不影响现有数据和收件箱。</small></span>
      </button>
    </div>
    <footer class="modal-foot">
      <span class="spacer"></span>
      <button type="button" class="btn ghost" data-action="close-modal">取消</button>
    </footer>`)
  }

  function applyImport(mode) {
    const data = ui.pendingImport
    if (!data) return
    if (mode === 'replace') {
      const projects = data.projects.map(p => ({ ...p, statuses: p.statuses.map(s => ({ ...s })) }))
      if (!projects.some(p => p.id === 'inbox')) {
        projects.unshift({ id: 'inbox', name: '收件箱', color: '#38bdf8', statuses: defaultStatuses() })
      }
      state.projects = projects
      state.todos = data.todos.map(t => ({ ...t }))
      state.widgets = data.widgets
        ? data.widgets.map(w => ({ ...w }))
        : [{ id: uid('w'), type: 'list', projectId: 'all' }]
      sanitizeWidgets()
      ui.filter = 'all'
      ui.manageProjectId = 'inbox'
      ui.manageCardId = state.widgets[0]?.id || null
    } else {
      const nameSet = new Set(state.projects.map(p => p.name.trim().toLowerCase()))
      const projectMap = new Map()
      const statusMap = new Map()
      const addedProjects = data.projects.map(p => {
        let name = p.name
        if (nameSet.has(name.toLowerCase())) name = `${name}（导入）`.slice(0, 24)
        nameSet.add(name.toLowerCase())
        const pid = uid('p')
        projectMap.set(p.id, pid)
        const statuses = p.statuses.map(s => {
          const sid = uid('s')
          statusMap.set(s.id, sid)
          return { ...s, id: sid }
        })
        return { ...p, id: pid, name, statuses }
      })
      const addedTodos = data.todos.map(t => ({
        ...t,
        id: uid('t'),
        projectId: projectMap.get(t.projectId),
        statusId: statusMap.get(t.statusId),
        previousStatusId: t.previousStatusId && statusMap.has(t.previousStatusId) ? statusMap.get(t.previousStatusId) : null,
      }))
      state.projects.push(...addedProjects)
      state.todos.push(...addedTodos)
      if (data.widgets?.length) {
        const addedWidgets = data.widgets.map(w => {
          let projectId = w.projectId
          if (w.type === 'board') {
            projectId = projectMap.get(projectId) || (state.projects.some(p => p.id === 'inbox') ? 'inbox' : (state.projects[0]?.id || 'inbox'))
          } else if (projectId !== 'all') {
            projectId = projectMap.get(projectId) || 'all'
          }
          return { id: uid('w'), type: w.type, projectId }
        })
        state.widgets.push(...addedWidgets)
      }
    }
    const info = `${data.projects.length} 个项目、${data.todos.length} 个任务`
    ui.search = ''
    save()
    persistPrefs()
    closeModal()
    renderAll()
    const root = $('#view-root')
    if (root) root.scrollTop = 0
    toast(`已${mode === 'replace' ? '替换' : '追加'}导入 ${info}`)
  }

  $('#import-file').addEventListener('change', async event => {
    const input = event.target
    const file = input.files?.[0]
    input.value = ''
    if (!file) return
    if (file.size > 2 * 1024 * 1024) {
      toast('导入失败：文件不能超过 2 MB')
      return
    }
    try {
      const text = await file.text()
      let parsed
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
      openImportModal(result.data)
    } catch {
      toast('读取文件失败，请重试')
    }
  })

  /* ============================================================
   * 弹窗事件（change / submit）
   * ============================================================ */
  $('#modal').addEventListener('change', event => {
    const el = event.target
    if (el.name === 'projectId' && el.closest('#task-form')) {
      const form = el.closest('#task-form')
      const project = projectById(el.value)
      if (!project) return
      const statusSelect = form.elements.statusId
      const wasDone = statusSelect.selectedOptions[0]?.dataset.done === '1'
      statusSelect.innerHTML = project.statuses.map(s =>
        `<option value="${esc(s.id)}" data-done="${s.isDone ? 1 : 0}">${esc(s.name)}${s.isDone ? ' ✓' : ''}</option>`
      ).join('')
      const target = project.statuses.find(s => s.isDone === wasDone) || firstOpenStatus(project) || project.statuses[0]
      if (target) statusSelect.value = target.id
      return
    }
    if (el.matches('[data-project-name]')) {
      const project = projectById(ui.manageProjectId)
      if (!project) return
      const name = el.value.trim()
      if (!name || name.length > 24) {
        toast('项目名称不能为空且不超过 24 个字符')
        rerenderProjectManager()
        return
      }
      if (state.projects.some(p => p.id !== project.id && p.name.trim().toLowerCase() === name.toLowerCase())) {
        toast('已存在同名项目')
        rerenderProjectManager()
        return
      }
      if (name === project.name) return
      project.name = name
      save()
      renderAll()
      rerenderProjectManager()
      return
    }
    if (el.matches('[data-project-color]')) {
      const project = projectById(ui.manageProjectId)
      if (!project) return
      project.color = color(el.value)
      save()
      renderAll()
      rerenderProjectManager()
      return
    }
    if (el.matches('[data-status-name]')) {
      const project = projectById(ui.manageProjectId)
      const statusId = el.closest('[data-status-row]')?.dataset.statusRow
      const status = project?.statuses.find(s => s.id === statusId)
      if (!status) return
      const name = el.value.trim()
      if (!name || name.length > 16) {
        toast('状态名称不能为空且不超过 16 个字符')
        rerenderProjectManager()
        return
      }
      if (project.statuses.some(s => s.id !== status.id && s.name.trim().toLowerCase() === name.toLowerCase())) {
        toast('同一项目下状态名称不能重复')
        rerenderProjectManager()
        return
      }
      if (name === status.name) return
      status.name = name
      save()
      renderAll()
      rerenderProjectManager()
      return
    }
    if (el.matches('[data-status-color]')) {
      const project = projectById(ui.manageProjectId)
      const statusId = el.closest('[data-status-row]')?.dataset.statusRow
      const status = project?.statuses.find(s => s.id === statusId)
      if (!status) return
      status.color = color(el.value)
      save()
      renderAll()
      rerenderProjectManager()
      return
    }
    if (el.matches('[data-status-done]')) {
      const project = projectById(ui.manageProjectId)
      if (!project) return
      const statusId = el.value
      project.statuses.forEach(s => { s.isDone = s.id === statusId })
      if (!project.statuses.some(s => !s.isDone)) {
        toast('每个项目至少保留一个普通状态')
        rerenderProjectManager()
        return
      }
      state.todos.forEach(task => {
        if (task.projectId === project.id && task.previousStatusId && !project.statuses.some(s => s.id === task.previousStatusId && !s.isDone)) {
          task.previousStatusId = project.statuses.find(s => !s.isDone)?.id || null
        }
      })
      save()
      renderAll()
      rerenderProjectManager()
      return
    }
    if (el.matches('[data-card-project]')) {
      const card = widgetById(ui.manageCardId)
      if (!card) return
      const value = el.value
      if (card.type === 'board') {
        card.projectId = projectById(value) ? value : (state.projects.some(p => p.id === 'inbox') ? 'inbox' : (state.projects[0]?.id || 'inbox'))
      } else {
        card.projectId = value === 'all' || projectById(value) ? value : 'all'
      }
      save()
      renderWidget()
      rerenderCardManager()
    }
  })

  function quickAdd(form) {
    const fd = new FormData(form)
    const title = String(fd.get('title') || '').trim()
    if (!title) {
      toast('请输入待办内容')
      form.elements.title?.focus()
      return
    }
    if (title.length > 120) {
      toast('标题不能超过 120 个字符')
      return
    }
    const project = projectById(fd.get('projectId')) || projectById('inbox')
    const status = firstOpenStatus(project)
    if (!project || !status) {
      toast('项目缺少可用状态')
      return
    }
    state.todos.push({
      id: uid('t'),
      title,
      notes: '',
      projectId: project.id,
      statusId: status.id,
      priority: 'none',
      dueDate: null,
      position: maxPosition(project.id, status.id),
      previousStatusId: null,
      createdAt: nowISO(),
      updatedAt: nowISO(),
    })
    const formId = form.id
    save()
    renderAll()
    requestAnimationFrame(() => { $(`#${formId} input[name="title"]`)?.focus() })
  }

  // 原型中所有表单操作均由按钮或回车显式调用，避免内嵌预览的沙箱拦截原生命令提交。
  document.addEventListener('submit', event => event.preventDefault())

  /* ============================================================
   * 点击事件
   * ============================================================ */
  document.addEventListener('click', event => {
    const target = event.target instanceof Element ? event.target : event.target?.parentElement
    if (!target) return
    const actionEl = target.closest('[data-action]')
    if (actionEl && !actionEl.disabled) {
      event.preventDefault()
      handleAction(actionEl.dataset.action, actionEl.dataset, actionEl)
      return
    }
    if (target.closest('#modal-backdrop') === target) {
      closeModal()
      return
    }
    if (target.closest('#panel-backdrop') === target) {
      closePanel()
      return
    }
    const openEl = target.closest('[data-task-open]')
    if (openEl) {
      openTaskEditor(openEl.dataset.taskOpen)
    }
  })

  function handleAction(action, data, el) {
    switch (action) {
      case 'open-panel': openPanel(); break
      case 'close-panel': closePanel(); break
      case 'close-modal': closeModal(); break
      case 'open-card-manager': openCardManager(ui.manageCardId || state.widgets[0]?.id || null); break
      case 'add-card': {
        const card = addWidget()
        renderWidget()
        refreshIcons()
        openCardManager(card.id)
        toast('已添加桌面卡片，可选择列表或项目泳道')
        break
      }
      case 'card-add': {
        addWidget()
        renderWidget()
        rerenderCardManager()
        toast('已添加桌面卡片')
        break
      }
      case 'card-select':
        if (widgetById(data.card)) {
          ui.manageCardId = data.card
          rerenderCardManager()
        }
        break
      case 'card-set-type': setCardType(data.type); break
      case 'reset-card-layout': resetCardLayout(data.card); break
      case 'delete-card': deleteCard(data.card); break
      case 'edit-card': openCardManager(data.card); break
      case 'open-card': openCardFull(data.card); break
      case 'stub-tab': toast('原型仅演示待办插件，其他页面未展开'); break
      case 'set-view': {
        if (!['board', 'list', 'calendar'].includes(data.view)) return
        ui.view = data.view
        persistPrefs()
        renderPanel(true)
        break
      }
      case 'set-filter': {
        ui.filter = data.project === 'all' ? 'all' : (projectById(data.project) ? data.project : 'all')
        persistPrefs()
        renderPanel(true)
        break
      }
      case 'new-task':
        openTaskEditor(null, { projectId: data.project, statusId: data.status })
        break
      case 'new-task-day':
        openTaskEditor(null, { dueDate: data.date, projectId: ui.filter !== 'all' ? ui.filter : 'inbox' })
        break
      case 'edit-task':
        openTaskEditor(data.task)
        break
      case 'widget-add':
      case 'quick-add':
        quickAdd(el.closest('form'))
        break
      case 'save-task':
        saveTaskForm(el.closest('form'))
        break
      case 'add-project':
        addProject(el.closest('form'))
        break
      case 'toggle-task':
        toggleTask(data.task)
        break
      case 'pick-priority': {
        const form = el.closest('form')
        if (!form) return
        $$('button', el.closest('.priority-pick')).forEach(btn => btn.classList.toggle('active', btn === el))
        const hidden = form.querySelector('input[name="priority"]')
        if (hidden) hidden.value = data.priority
        break
      }
      case 'delete-task': deleteCurrentTask(); break
      case 'manage-projects':
        openProjectManager(ui.filter !== 'all' ? ui.filter : (ui.manageProjectId || 'inbox'))
        break
      case 'manage-project': openProjectManager(data.project); break
      case 'manage-select-project':
        if (projectById(data.project)) {
          ui.manageProjectId = data.project
          rerenderProjectManager()
        }
        break
      case 'add-status': addStatus(); break
      case 'move-status': moveStatus(data.status, Number(data.dir)); break
      case 'delete-status': deleteStatus(data.status); break
      case 'delete-project': deleteProject(data.project); break
      case 'reset-demo': resetDemo(); break
      case 'import': $('#import-file').click(); break
      case 'export': exportTodos(); break
      case 'import-replace': applyImport('replace'); break
      case 'import-append': applyImport('append'); break
      case 'cal-prev':
        ui.calMonth = new Date(ui.calMonth.getFullYear(), ui.calMonth.getMonth() - 1, 1)
        renderView()
        break
      case 'cal-next':
        ui.calMonth = new Date(ui.calMonth.getFullYear(), ui.calMonth.getMonth() + 1, 1)
        renderView()
        break
      case 'cal-today':
        ui.calMonth = startOfMonth(new Date())
        renderView()
        break
      default: break
    }
  }

  /* ============================================================
   * 搜索与键盘
   * ============================================================ */
  $('#search-input').addEventListener('input', event => {
    ui.search = event.target.value
    renderView()
    const root = $('#view-root')
    if (root) root.scrollTop = 0
  })

  document.addEventListener('keydown', event => {
    if (event.key === 'Escape') {
      if (!$('#confirm-backdrop').hidden) {
        event.preventDefault()
        closeConfirm(false)
        return
      }
      if (ui.modal || $('#modal-backdrop').hidden === false) {
        event.preventDefault()
        closeModal()
        return
      }
      if (ui.panelOpen) {
        event.preventDefault()
        closePanel()
      }
      return
    }
    if (event.key !== 'Enter' || event.isComposing) return
    const target = event.target instanceof Element ? event.target : null
    const form = target?.closest('form')
    if (!form) return
    if (form.id === 'widget-add-form' || form.id === 'quick-add-form') {
      if (target.tagName === 'INPUT' || target.tagName === 'SELECT') {
        event.preventDefault()
        quickAdd(form)
      }
    } else if (form.id === 'task-form') {
      if (target.tagName === 'INPUT') {
        event.preventDefault()
        saveTaskForm(form)
      }
    } else if (form.id === 'add-project-form') {
      if (target.tagName === 'INPUT') {
        event.preventDefault()
        addProject(form)
      }
    }
  })

  /* ============================================================
   * 拖拽：泳道图 / 日历
   * ============================================================ */
  let drag = null

  function clearDragDecor(keep = null) {
    $$('.drop-marker').forEach(marker => {
      if (!keep || !keep.contains(marker)) marker.remove()
    })
    $$('.drag-over').forEach(el => {
      if (el !== keep) el.classList.remove('drag-over')
    })
  }

  function cleanupDrag() {
    if (drag?.el) drag.el.classList.remove('dragging')
    drag = null
    $$('.drop-marker').forEach(marker => marker.remove())
    $$('.drag-over').forEach(el => el.classList.remove('drag-over'))
  }

  document.addEventListener('dragstart', event => {
    const target = event.target instanceof Element ? event.target : null
    const el = target?.closest('[data-drag-task]')
    if (!el) return
    const taskId = el.dataset.dragTask
    if (!findTask(taskId)) {
      event.preventDefault()
      return
    }
    drag = { taskId, el, target: null }
    el.classList.add('dragging')
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move'
      try { event.dataTransfer.setData('text/plain', taskId) } catch { /* ignore */ }
    }
  })

  document.addEventListener('dragover', event => {
    if (!drag) return
    const target = event.target instanceof Element ? event.target : null
    if (!target) return
    const column = target.closest('.status-col')
    if (column) {
      event.preventDefault()
      if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
      clearDragDecor(column)
      column.classList.add('drag-over')
      const body = column.querySelector('.col-body')
      if (!body) return
      let marker = body.querySelector('.drop-marker')
      if (!marker) {
        marker = document.createElement('div')
        marker.className = 'drop-marker'
      }
      const cards = [...body.querySelectorAll('.task-card:not(.dragging)')]
      const after = cards.find(card => {
        const rect = card.getBoundingClientRect()
        return event.clientY < rect.top + rect.height / 2
      })
      if (after) body.insertBefore(marker, after)
      else body.appendChild(marker)
      drag.target = { type: 'status', projectId: column.dataset.project, statusId: column.dataset.status }
      return
    }
    const day = target.closest('.cal-day')
    if (day) {
      event.preventDefault()
      if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
      clearDragDecor(day)
      day.classList.add('drag-over')
      drag.target = { type: 'date', date: day.dataset.date }
      return
    }
    const undated = target.closest('[data-undated]')
    if (undated) {
      event.preventDefault()
      if (event.dataTransfer) event.dataTransfer.dropEffect = 'move'
      clearDragDecor(undated)
      undated.classList.add('drag-over')
      drag.target = { type: 'undated' }
      return
    }
    if (drag.target && !target.closest('.status-col,.cal-day,[data-undated]')) {
      clearDragDecor()
      drag.target = null
    }
  })

  document.addEventListener('drop', event => {
    if (!drag) return
    const target = event.target instanceof Element ? event.target : null
    if (!target) return
    const column = target.closest('.status-col')
    if (column) {
      event.preventDefault()
      const marker = column.querySelector('.drop-marker')
      let beforeId = null
      if (marker) {
        const next = marker.nextElementSibling
        if (next?.dataset?.taskOpen) beforeId = next.dataset.taskOpen
      }
      const taskId = drag.taskId
      cleanupDrag()
      moveTask(taskId, column.dataset.project, column.dataset.status, beforeId)
      return
    }
    const day = target.closest('.cal-day')
    if (day) {
      event.preventDefault()
      const taskId = drag.taskId
      cleanupDrag()
      const task = findTask(taskId)
      const date = day.dataset.date
      if (task && task.dueDate !== date) {
        task.dueDate = date
        task.updatedAt = nowISO()
        save()
        renderAll()
        toast(`已改期到 ${fmtDate(date)}`)
      }
      return
    }
    const undated = target.closest('[data-undated]')
    if (undated) {
      event.preventDefault()
      const taskId = drag.taskId
      cleanupDrag()
      const task = findTask(taskId)
      if (task && task.dueDate) {
        task.dueDate = null
        task.updatedAt = nowISO()
        save()
        renderAll()
        toast('已清除截止日期')
      }
    }
  })

  document.addEventListener('dragend', cleanupDrag)

  /* ============================================================
   * 桌面卡片：自由拖动、调整大小、置顶
   * ============================================================ */
  function widgetCardEl(cardId) {
    return $$('.todo-widget[data-widget-card]').find(node => node.dataset.widgetCard === cardId)
  }

  function bringCardToFront(cardId) {
    const card = widgetById(cardId)
    if (!card) return
    const top = widgetMaxZ()
    if ((Number(card.z) || 0) >= top) return
    card.z = top + 1
    const el = widgetCardEl(cardId)
    if (el) el.style.zIndex = String(card.z)
    save()
  }

  function startCardDrag(event, el, cardId) {
    const card = widgetById(cardId)
    if (!card) return
    event.preventDefault()
    const start = { px: event.clientX, py: event.clientY, x: card.x, y: card.y }
    el.classList.add('is-dragging')
    document.body.classList.add('card-dragging')
    const move = ev => {
      if (ev.pointerId !== event.pointerId) return
      const maxX = Math.max(8, window.innerWidth - card.w - 8)
      const maxY = Math.max(8, window.innerHeight - card.h - 8)
      card.x = Math.round(clampNumber(start.x + ev.clientX - start.px, 8, maxX))
      card.y = Math.round(clampNumber(start.y + ev.clientY - start.py, 8, maxY))
      el.style.left = card.x + 'px'
      el.style.top = card.y + 'px'
    }
    const end = ev => {
      if (ev.pointerId !== event.pointerId) return
      window.removeEventListener('pointermove', move)
      window.removeEventListener('pointerup', end)
      window.removeEventListener('pointercancel', end)
      el.classList.remove('is-dragging')
      document.body.classList.remove('card-dragging')
      save()
    }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', end)
    window.addEventListener('pointercancel', end)
  }

  function startCardResize(event, el, cardId) {
    const card = widgetById(cardId)
    if (!card) return
    event.preventDefault()
    event.stopPropagation()
    const min = CARD_MIN_SIZE[card.type] || CARD_MIN_SIZE.list
    const start = { px: event.clientX, py: event.clientY, w: card.w, h: card.h }
    el.classList.add('is-resizing')
    document.body.classList.add('card-resizing')
    const move = ev => {
      if (ev.pointerId !== event.pointerId) return
      const maxW = Math.max(min.w, window.innerWidth - card.x - 8)
      const maxH = Math.max(min.h, window.innerHeight - card.y - 8)
      card.w = Math.round(clampNumber(start.w + ev.clientX - start.px, min.w, maxW))
      card.h = Math.round(clampNumber(start.h + ev.clientY - start.py, min.h, maxH))
      el.style.width = card.w + 'px'
      el.style.height = card.h + 'px'
    }
    const end = ev => {
      if (ev.pointerId !== event.pointerId) return
      window.removeEventListener('pointermove', move)
      window.removeEventListener('pointerup', end)
      window.removeEventListener('pointercancel', end)
      el.classList.remove('is-resizing')
      document.body.classList.remove('card-resizing')
      save()
    }
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', end)
    window.addEventListener('pointercancel', end)
  }

  $('#widget-root').addEventListener('pointerdown', event => {
    if (event.button !== 0 || !event.isPrimary) return
    const target = event.target instanceof Element ? event.target : null
    if (!target) return
    const cardEl = target.closest('.todo-widget[data-widget-card]')
    if (!cardEl) return
    const cardId = cardEl.dataset.widgetCard
    bringCardToFront(cardId)
    if (target.closest('[data-card-resize]')) {
      startCardResize(event, cardEl, cardId)
      return
    }
    if (target.closest('.widget-head') && !target.closest('button,a,input,select,textarea')) {
      startCardDrag(event, cardEl, cardId)
    }
  })

  let resizeTimer = 0
  window.addEventListener('resize', () => {
    clearTimeout(resizeTimer)
    resizeTimer = setTimeout(() => {
      const changed = state.widgets.some(card => clampWidgetRect(card))
      if (!changed) return
      save()
      renderWidget()
      refreshIcons()
    }, 120)
  })

  /* ============================================================
   * 时钟与启动
   * ============================================================ */
  function tickClock() {
    const now = new Date()
    const timeEl = $('#desk-time'), dateEl = $('#desk-date')
    if (timeEl) timeEl.textContent = `${pad(now.getHours())}:${pad(now.getMinutes())}`
    if (dateEl) dateEl.textContent = now.toLocaleDateString('zh-CN', { month: 'long', day: 'numeric', weekday: 'long' }).replace('星期', '星期 ')
  }

  tickClock()
  setInterval(tickClock, 1000)
  renderAll()
  save()
})()
