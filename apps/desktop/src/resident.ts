import {invoke} from '@tauri-apps/api/core'
import {listen} from '@tauri-apps/api/event'
import {onUnmounted, ref} from 'vue'

type Rect = [number,number,number,number,number]
const selectors = '#clock time, #date, #desk main section, #desk .todo-widget, #desk footer, #desk .fallback, #desk .desk-empty-hint, #desk .todo-modals-root .modal-backdrop, output:not(:empty), .desktop-card-menu'

function widgetRects():Rect[] {
  const scale = window.devicePixelRatio
  const result:Rect[] = []
  for (const widget of document.querySelectorAll(selectors)) {
    const style = getComputedStyle(widget)
    const box = widget.getBoundingClientRect()
    if (style.visibility === 'hidden' || !box.width || !box.height) continue
    const radius = parseFloat(style.borderTopLeftRadius) || 0
    result.push([Math.floor(box.left*scale), Math.floor(box.top*scale),
      Math.ceil(box.right*scale)+1, Math.ceil(box.bottom*scale)+1, Math.round(2*radius*scale)])
  }
  return result
}

export type DesktopMode = 'desktop'|'wallpaper'|'widgets'
export function useResident(openSettings:()=>void, report:(e:unknown)=>void) {
  const mode = ref<DesktopMode>('widgets')
  const safeMode = ref(false)
  const autoStart = ref<boolean|null>(null)
  let previous = '', frame = 0, initial = true
  let stop: (()=>void)|undefined
  let stopSwitch: (()=>void)|undefined

  async function sync() {
    frame = 0
    const cardsLayer = document.body.classList.contains('layer-cards')
    const interactive = !!document.querySelector('dialog[open],body.editing,.todo-modals-root .modal-backdrop')
    const adjusting = ['adjusting','card-dragging','card-resizing'].some(name => document.body.classList.contains(name))
    const menuOpen = !!document.querySelector('.desktop-card-menu')
    let rects: Rect[] | null
    if (cardsLayer) {
      // The card layer is transparent and only receives input inside cards,
      // menus and widgets; everything else falls through to the background.
      // While a context menu is open the whole monitor receives clicks so a
      // click on the empty desktop dismisses it.
      rects = interactive || adjusting || menuOpen ? null : widgetRects()
    } else if (mode.value === 'widgets') {
      // In widgets mode the background layer is invisible and click-through.
      rects = []
    } else {
      rects = null
    }
    const key = JSON.stringify([rects,interactive])
    if (key === previous) return
    previous = key
    try {
      await invoke('desktop_surface',{rects, interactive, initial})
      initial = false
    } catch(e) {
      previous = ''
      // A failed region must never leave a transparent screen intercepting clicks.
      if (rects) {
        if (cardsLayer) {
          try { await invoke('desktop_surface',{rects:[], interactive:false, initial}) } catch {}
        } else {
          applyMode('wallpaper')
          await sync()
        }
      }
      report(e)
    }
  }
  function schedule(){ if (!frame) frame = requestAnimationFrame(sync) }
  const sizes = new ResizeObserver(schedule)
  // Teleported dialogs can mount and unmount after a mode switch.
  const dialogs = new MutationObserver(schedule)
  function observeWidgets(){
    sizes.disconnect()
    document.querySelectorAll(selectors).forEach(el=>sizes.observe(el))
    schedule()
  }
  const changes = new MutationObserver(records=>{
    if(records.some(r=>r.type==='childList' && (r.target.nodeName==='OUTPUT' ||
        [...r.addedNodes,...r.removedNodes].some(n=>n instanceof Element && (n.matches(selectors)||n.querySelector(selectors)))))) observeWidgets()
    else schedule()
  })
  const overlays = new MutationObserver(records=>{
    if(records.some(r=>[...r.addedNodes,...r.removedNodes].some(n=>n instanceof Element && (n.matches('.desktop-card-menu')||!!n.querySelector('.desktop-card-menu'))))) schedule()
  })
  function applyMode(value:DesktopMode){
    mode.value=value
    document.body.classList.toggle('widgets-only',value==='widgets')
    document.body.classList.toggle('desktop-mode',value==='desktop')
  }
  function setMode(value:DesktopMode){
    if(safeMode.value)return
    applyMode(value)
    localStorage.setItem('xstar-mode',value)
    schedule()
  }
  async function loginStart(enabled?:boolean){
    autoStart.value = await invoke<boolean>('login_start',{enabled:enabled??null})
  }
  async function start(safe:boolean){
    safeMode.value=safe
    const saved=localStorage.getItem('xstar-mode')
    applyMode(safe?'widgets':saved==='widgets'||saved==='wallpaper'?saved:'desktop')
    changes.observe(document.body,{attributes:true,attributeFilter:['class','data-layout','data-dock','data-style']})
    changes.observe(document.querySelector('#desk')!,{subtree:true,childList:true,attributes:true,attributeFilter:['class','style']})
    changes.observe(document.querySelector('output')!,{childList:true})
    dialogs.observe(document.body,{subtree:true,attributes:true,attributeFilter:['open']})
    overlays.observe(document.body,{childList:true})
    window.addEventListener('resize',schedule)
    window.addEventListener('scroll',schedule,true)
    // Hidden WebViews may defer requestAnimationFrame until after show().
    await sync()
    observeWidgets()
    stop = await listen<boolean>('desktop-restored', e=>{
      previous=''
      schedule()
      if (e.payload && !document.body.classList.contains('editing')) openSettings()
    })
    stopSwitch=await listen('desktop-switch',()=>setMode(mode.value==='desktop'?'widgets':'desktop'))
  }
  onUnmounted(()=>{
    sizes.disconnect(); changes.disconnect(); dialogs.disconnect(); overlays.disconnect(); stop?.(); stopSwitch?.(); cancelAnimationFrame(frame)
    window.removeEventListener('resize',schedule)
    window.removeEventListener('scroll',schedule,true)
  })
  return {start,mode,setMode,safeMode,autoStart,loginStart}
}
