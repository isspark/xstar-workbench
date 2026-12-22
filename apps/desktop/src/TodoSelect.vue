<script setup lang="ts">
import {computed, nextTick, onBeforeUnmount, onMounted, ref, watch} from 'vue'
import {Check, ChevronDown} from 'lucide-vue-next'

interface SelectOption {
  value: string
  label: string
  color?: string
  done?: boolean
}

const props = withDefaults(defineProps<{
  modelValue: string
  options: SelectOption[]
  placeholder?: string
  name?: string
  ariaLabel?: string
  compact?: boolean
  disabled?: boolean
}>(), {
  placeholder: '请选择',
  name: '',
  ariaLabel: '',
  compact: false,
  disabled: false,
})

const emit = defineEmits<{'update:modelValue': [value: string]}>()

const listId = `todo-select-${Math.random().toString(36).slice(2, 9)}`
const wrapEl = ref<HTMLElement | null>(null)
const triggerEl = ref<HTMLButtonElement | null>(null)
const panelEl = ref<HTMLElement | null>(null)
const teleportTarget = ref<HTMLElement | null>(null)
const open = ref(false)
const activeIndex = ref(0)
const panelStyle = ref<Record<string, string>>({})

const selected = computed(() => props.options.find(opt => opt.value === props.modelValue))
const selectedIndex = computed(() => props.options.findIndex(opt => opt.value === props.modelValue))

function position() {
  const rect = triggerEl.value?.getBoundingClientRect()
  if (!rect) return
  const minWidth = props.compact ? 168 : rect.width
  const width = Math.max(rect.width, minWidth)
  const left = Math.min(Math.max(8, rect.left), Math.max(8, window.innerWidth - width - 8))
  const spaceBelow = window.innerHeight - rect.bottom - 8
  const spaceAbove = rect.top - 8
  const desired = Math.min(panelEl.value?.scrollHeight || 240, 248)
  const openAbove = spaceBelow < desired && spaceAbove > spaceBelow
  const maxHeight = Math.max(96, Math.min(248, openAbove ? spaceAbove : spaceBelow))
  const height = Math.min(desired, maxHeight)
  const top = openAbove ? Math.max(8, rect.top - height - 6) : rect.bottom + 6
  panelStyle.value = {
    left: `${Math.round(left)}px`,
    top: `${Math.round(top)}px`,
    width: `${Math.round(width)}px`,
    maxHeight: `${Math.round(maxHeight)}px`,
  }
}

function openPanel() {
  if (props.disabled) return
  open.value = true
  activeIndex.value = Math.max(0, selectedIndex.value)
}

function close() {
  open.value = false
}

function toggleOpen() {
  if (open.value) close()
  else openPanel()
}

function choose(option: SelectOption) {
  emit('update:modelValue', option.value)
  close()
  void nextTick(() => triggerEl.value?.focus())
}

function onTriggerKeydown(event: KeyboardEvent) {
  if (props.disabled) return
  if (event.key === 'Escape') {
    if (open.value) {
      event.preventDefault()
      event.stopPropagation()
      close()
    }
    return
  }
  if (event.key === 'Tab') {
    close()
    return
  }
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault()
    if (!open.value) {
      openPanel()
      return
    }
    const count = props.options.length
    if (!count) return
    const delta = event.key === 'ArrowDown' ? 1 : -1
    activeIndex.value = (activeIndex.value + delta + count) % count
    void nextTick(() => {
      panelEl.value?.querySelector<HTMLElement>('.todo-select-option.active')?.scrollIntoView({block: 'nearest'})
    })
    return
  }
  if (event.key === 'Enter' || event.key === ' ') {
    event.preventDefault()
    if (!open.value) {
      openPanel()
      return
    }
    const option = props.options[activeIndex.value]
    if (option) choose(option)
  }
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
  } else {
    window.removeEventListener('resize', onWindowResize)
    window.removeEventListener('scroll', onWindowScroll, true)
    document.removeEventListener('pointerdown', onDocumentPointerDown, true)
  }
})

onMounted(() => {
  teleportTarget.value = (triggerEl.value?.closest('.todo-app') as HTMLElement | null) || document.body
})

onBeforeUnmount(() => {
  window.removeEventListener('resize', onWindowResize)
  window.removeEventListener('scroll', onWindowScroll, true)
  document.removeEventListener('pointerdown', onDocumentPointerDown, true)
})
</script>

<template>
  <div ref="wrapEl" class="todo-select" :class="{compact, open, disabled}">
    <input v-if="name" type="hidden" :name="name" :value="modelValue">
    <button
      ref="triggerEl" type="button" class="todo-select-trigger" role="combobox"
      :disabled="disabled" :aria-label="ariaLabel || undefined"
      :aria-expanded="open" aria-haspopup="listbox" :aria-controls="listId"
      @click="toggleOpen" @keydown="onTriggerKeydown"
    >
      <i v-if="selected?.color" class="select-dot" :style="{'--c': selected.color}"/>
      <span class="select-value" :class="{placeholder: !selected}">{{ selected?.label || placeholder }}</span>
      <span v-if="selected?.done" class="select-done">完成</span>
      <ChevronDown class="select-arrow"/>
    </button>
    <Teleport v-if="open && teleportTarget" :to="teleportTarget">
      <div
        :id="listId" ref="panelEl" class="todo-select-panel todo-pop-layer" role="listbox"
        :aria-label="ariaLabel || undefined" :style="panelStyle"
      >
        <button
          v-for="(option, index) in options" :key="option.value" type="button"
          class="todo-select-option" :class="{active: index === activeIndex, selected: option.value === modelValue}"
          role="option" :aria-selected="option.value === modelValue"
          @mouseenter="activeIndex = index"
          @click="choose(option)"
        >
          <i v-if="option.color" class="select-dot" :style="{'--c': option.color}"/>
          <span class="option-label">{{ option.label }}</span>
          <span v-if="option.done" class="option-done">完成</span>
          <Check v-if="option.value === modelValue" class="option-check"/>
        </button>
        <div v-if="!options.length" class="todo-select-empty">暂无可选项</div>
      </div>
    </Teleport>
  </div>
</template>
