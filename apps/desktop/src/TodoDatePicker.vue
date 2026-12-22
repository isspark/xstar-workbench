<script setup lang="ts">
import {computed, nextTick, onBeforeUnmount, onMounted, ref, watch} from 'vue'
import {CalendarDays, ChevronLeft, ChevronRight, X} from 'lucide-vue-next'
import {fmtFullDate, parseISO, startOfMonth, toISO, todayISO} from './todo'

const props = withDefaults(defineProps<{
  modelValue: string
  placeholder?: string
  ariaLabel?: string
  clearable?: boolean
}>(), {
  placeholder: '选择日期',
  ariaLabel: '选择日期',
  clearable: true,
})

const emit = defineEmits<{'update:modelValue': [value: string]}>()

const weekdays = ['一', '二', '三', '四', '五', '六', '日']
const wrapEl = ref<HTMLElement | null>(null)
const inputEl = ref<HTMLInputElement | null>(null)
const panelEl = ref<HTMLElement | null>(null)
const teleportTarget = ref<HTMLElement | null>(null)
const open = ref(false)
const viewMonth = ref(startOfMonth(new Date()))
const focusedISO = ref('')
const panelStyle = ref<Record<string, string>>({})

const displayText = computed(() => (props.modelValue && parseISO(props.modelValue) ? fmtFullDate(props.modelValue) : ''))
const monthLabel = computed(() => `${viewMonth.value.getFullYear()}年${viewMonth.value.getMonth() + 1}月`)

const cells = computed(() => {
  const year = viewMonth.value.getFullYear()
  const month = viewMonth.value.getMonth()
  const today = todayISO()
  const offset = (new Date(year, month, 1).getDay() + 6) % 7
  const daysInMonth = new Date(year, month + 1, 0).getDate()
  const count = Math.ceil((offset + daysInMonth) / 7) * 7
  const list: Array<{iso: string; day: number; other: boolean; today: boolean}> = []
  for (let i = 0; i < count; i++) {
    const date = new Date(year, month, 1 - offset + i, 12)
    const iso = toISO(date)
    list.push({iso, day: date.getDate(), other: date.getMonth() !== month, today: iso === today})
  }
  return list
})

function position() {
  const rect = wrapEl.value?.getBoundingClientRect()
  if (!rect) return
  const width = 292
  let left = rect.left
  if (left + width > window.innerWidth - 8) left = window.innerWidth - width - 8
  left = Math.max(8, left)
  const panelHeight = panelEl.value?.offsetHeight || 338
  const spaceBelow = window.innerHeight - rect.bottom - 8
  const spaceAbove = rect.top - 8
  const openAbove = spaceBelow < panelHeight && spaceAbove > spaceBelow
  const top = openAbove ? Math.max(8, rect.top - panelHeight - 6) : rect.bottom + 6
  panelStyle.value = {
    left: `${Math.round(left)}px`,
    top: `${Math.round(top)}px`,
    width: `${width}px`,
  }
}

function syncView() {
  const base = parseISO(props.modelValue) || parseISO(todayISO()) || new Date()
  viewMonth.value = startOfMonth(base)
  focusedISO.value = toISO(base)
}

function openPanel() {
  syncView()
  open.value = true
}

function close() {
  open.value = false
}

function toggleOpen() {
  if (open.value) close()
  else openPanel()
}

function selectDate(iso: string) {
  emit('update:modelValue', iso)
  close()
  void nextTick(() => inputEl.value?.focus())
}

function clearDate() {
  emit('update:modelValue', '')
  close()
  void nextTick(() => inputEl.value?.focus())
}

function changeMonth(delta: number) {
  viewMonth.value = new Date(viewMonth.value.getFullYear(), viewMonth.value.getMonth() + delta, 1)
  void nextTick(position)
}

function goToday() {
  selectDate(todayISO())
}

function onInputKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    if (open.value) {
      event.preventDefault()
      event.stopPropagation()
      close()
    }
    return
  }
  if (event.key === 'Enter' || event.key === ' ' || event.key === 'ArrowDown') {
    event.preventDefault()
    if (!open.value) openPanel()
  }
}

function onPanelKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    close()
    void nextTick(() => inputEl.value?.focus())
    return
  }
  const deltas: Record<string, number> = {ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7}
  if (!(event.key in deltas)) return
  event.preventDefault()
  const base = parseISO(focusedISO.value) || parseISO(props.modelValue) || parseISO(todayISO()) || new Date()
  const next = new Date(base.getFullYear(), base.getMonth(), base.getDate() + deltas[event.key], 12)
  focusedISO.value = toISO(next)
  if (next.getMonth() !== viewMonth.value.getMonth() || next.getFullYear() !== viewMonth.value.getFullYear()) {
    viewMonth.value = startOfMonth(next)
  }
  void nextTick(() => {
    panelEl.value?.querySelector<HTMLElement>('.date-cell.is-focus')?.focus()
  })
}

function onDocumentPointerDown(event: PointerEvent) {
  const target = event.target instanceof Node ? event.target : null
  if (!target) return
  if (wrapEl.value?.contains(target) || panelEl.value?.contains(target)) return
  close()
}

function onWindowScroll(event: Event) {
  const target = event.target instanceof Node ? event.target : null
  if (target && panelEl.value?.contains(target)) return
  position()
}

function onWindowResize() {
  position()
}

watch(open, async value => {
  if (value) {
    await nextTick()
    position()
    window.addEventListener('resize', onWindowResize)
    window.addEventListener('scroll', onWindowScroll, true)
    document.addEventListener('pointerdown', onDocumentPointerDown, true)
    void nextTick(() => panelEl.value?.querySelector<HTMLElement>('.date-cell.is-focus')?.focus())
  } else {
    window.removeEventListener('resize', onWindowResize)
    window.removeEventListener('scroll', onWindowScroll, true)
    document.removeEventListener('pointerdown', onDocumentPointerDown, true)
  }
})

onMounted(() => {
  teleportTarget.value = (wrapEl.value?.closest('.todo-app') as HTMLElement | null) || document.body
})

onBeforeUnmount(() => {
  window.removeEventListener('resize', onWindowResize)
  window.removeEventListener('scroll', onWindowScroll, true)
  document.removeEventListener('pointerdown', onDocumentPointerDown, true)
})
</script>

<template>
  <div ref="wrapEl" class="todo-date" :class="{open, 'has-value': !!modelValue}">
    <input
      ref="inputEl" class="todo-date-input" :value="displayText" readonly
      :placeholder="placeholder" :aria-label="ariaLabel"
      :aria-expanded="open" aria-haspopup="dialog" autocomplete="off"
      @click="toggleOpen" @keydown="onInputKeydown"
    >
    <button
      v-if="modelValue && clearable" type="button" class="todo-date-tool date-clear"
      title="清除日期" aria-label="清除日期" @click.stop="clearDate"
    ><X/></button>
    <button
      type="button" class="todo-date-tool date-toggle" :title="open ? '收起日历' : '选择日期'"
      aria-label="选择日期" @click.stop="toggleOpen"
    ><CalendarDays/></button>
    <Teleport v-if="open && teleportTarget" :to="teleportTarget">
      <div
        ref="panelEl" class="todo-date-panel todo-pop-layer" role="dialog" :aria-label="ariaLabel"
        :style="panelStyle" @keydown="onPanelKeydown"
      >
        <div class="date-head">
          <button type="button" class="date-nav" title="上个月" aria-label="上个月" @click="changeMonth(-1)"><ChevronLeft/></button>
          <b>{{ monthLabel }}</b>
          <button type="button" class="date-nav" title="下个月" aria-label="下个月" @click="changeMonth(1)"><ChevronRight/></button>
        </div>
        <div class="date-weekdays"><span v-for="day in weekdays" :key="day">{{ day }}</span></div>
        <div class="date-grid">
          <button
            v-for="cell in cells" :key="cell.iso" type="button" class="date-cell"
            :class="{other: cell.other, today: cell.today, selected: cell.iso === modelValue, 'is-focus': cell.iso === focusedISO}"
            :data-iso="cell.iso" :aria-selected="cell.iso === modelValue"
            @focus="focusedISO = cell.iso" @click="selectDate(cell.iso)"
          >{{ cell.day }}</button>
        </div>
        <div class="date-foot">
          <button type="button" class="btn subtle small" @click="goToday">今天</button>
          <span class="spacer"/>
          <button v-if="modelValue && clearable" type="button" class="btn subtle small" @click="clearDate">清除日期</button>
        </div>
      </div>
    </Teleport>
  </div>
</template>
