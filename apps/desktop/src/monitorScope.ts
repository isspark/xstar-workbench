// Per-monitor WebView storage scope. The primary desktop keeps the legacy
// unsuffixed keys so existing user layouts survive the upgrade; secondary
// desktop windows (label `main-<monitor_key>`) get their own namespace.
let scope = ''

export function setMonitorScope(value: string) {
  scope = value || ''
}
export function getMonitorScope() {
  return scope
}
export function scopedStorageKey(base: string) {
  return scope ? `${base}@${scope}` : base
}
// Reads prefer the monitor-scoped value, then fall back to the legacy
// unscoped key so upgrading or swapping the primary monitor does not wipe a
// monitor's saved layout. Writes always stay in the current monitor namespace.
export function scopedStorageGet(base: string) {
  const scoped = localStorage.getItem(scopedStorageKey(base))
  if (scoped !== null) return scoped
  return scope ? localStorage.getItem(base) : null
}
export function scopedStorageSet(base: string, value: string) {
  localStorage.setItem(scopedStorageKey(base), value)
}
