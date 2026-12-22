// The studio edits the current Vue desktop in place. Only the named gallery
// lives in WebView storage; the applied theme is owned by the native store.
const s = { theme: [0, 0, 0], saved: [] }
const previewChannel = new BroadcastChannel('xstar-pages')
// Slider input fires per pixel. Coalesce to one broadcast per animation frame
// so the desktop and the independent Dock both receive a smooth, low-volume
// stream of draft themes instead of a backlog.
let previewFrame = 0, pendingPreview
function broadcastThemeNow(theme){
  if (previewFrame) cancelAnimationFrame(previewFrame)
  previewFrame = 0
  pendingPreview = undefined
  previewChannel.postMessage({themePreview:theme})
}
window.addEventListener('xstar-theme-preview',e=>{
  pendingPreview = e.detail
  if (previewFrame) return
  previewFrame = requestAnimationFrame(()=>{
    previewFrame = 0
    previewChannel.postMessage({themePreview:pendingPreview})
  })
})
function render() {
  document.querySelectorAll('#desk button').forEach(b => b.disabled = false)
}
function save() {
  try { localStorage.setItem('xstar-gallery', JSON.stringify(s.saved)) }
  catch { toast('主题库保存失败，请减少本地图片数量') }
}
function updateStudioTheme(active, broadcast = true) {
  try {
    const source=active&&typeof active==='object'&&!Array.isArray(active)?active:{}
    s.theme=active ? validatePack({ version: 1, theme: {...sets[0],...source} }) : sets[0]
  }
  catch { toast('当前主题无效，已显示默认主题'); s.theme = sets[0] }
  theme()
  if (broadcast) previewChannel.postMessage({themePreview:s.theme})
}
function initStudio(active, persist, done) {
  const checked = value => {
    const source=value&&typeof value==='object'&&!Array.isArray(value)?value:{}
    return validatePack({ version: 1, theme: {...sets[0],...source} })
  }
  persistLayout = async value => persist(checked(value))
  try {
    const saved = JSON.parse(localStorage.getItem('xstar-gallery') ?? 'null') ?? JSON.parse(localStorage.xstar1 || '{}').saved ?? []
    s.saved = saved.map(t => checked(migrate(t)))
  } catch { toast('本地主题库格式异常') }
  updateStudioTheme(active)
  const exit = leave
  let saving = false
  leave = async apply => {
    if (saving) return
    if (!apply) { exit(false); done?.(false); return }
    saving = true
    workshop.inert = stage.inert = true
    try {
      const applied = checked(draft)
      await persist(applied)
      // Applying should keep the appearance window where it is. Make the
      // persisted theme the new baseline so later cancel/undo cannot revert it.
      const baseline = structuredClone(applied)
      s.theme = baseline
      draft = structuredClone(baseline)
      undo = []; redo = []; before = null
      draw()
      done?.(true, true)
      toast('主题已应用')
    } catch (error) { toast(String(error)) }
    finally { saving = workshop.inert = stage.inert = false }
  }
  dlg.onclick = e => { if (e.target.closest('[data-action="close"]')) dlg.close() }
  dlg.onsubmit = e => { e.preventDefault(); saveNamed() }
  document.onkeydown = e => { if (draft && !saving) editorKeys(e) }
}
