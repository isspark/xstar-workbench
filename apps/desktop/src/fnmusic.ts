import {computed, ref, shallowRef} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen} from '@tauri-apps/api/event'
import {getCurrentWindow} from '@tauri-apps/api/window'

export type FnTrack = {
  id: string
  title: string
  artist: string
  album: string
  quality: string
  duration: string
  duration_ms?: number
  cover: number
}
type ApiTrack = {guid: string; title: string; artist: string; album: string; quality: string; duration_ms: number; cover_id?: string}
type PlayMode = 'list'|'shuffle'|'single'
type SavedPlayback = {
  currentId?: string
  currentIndex?: number
  timeMs?: number
  progress?: number
  durationMs?: number
  volume?: number
  playMode?: PlayMode
}
const PLAYBACK_KEY = 'xstar-fnmusic-playback-v1'

function loadSavedPlayback(): SavedPlayback {
  if (typeof localStorage === 'undefined') return {}
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(PLAYBACK_KEY) || 'null')
    if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return {}
    const value = raw as Record<string, unknown>
    const clampNumber = (input: unknown, min: number, max: number, fallback: number) =>
      typeof input === 'number' && Number.isFinite(input) ? Math.min(max, Math.max(min, input)) : fallback
    const mode = value.playMode === 'list' || value.playMode === 'shuffle' || value.playMode === 'single'
      ? value.playMode as PlayMode
      : undefined
    return {
      currentId: typeof value.currentId === 'string' && value.currentId ? value.currentId : undefined,
      currentIndex: Math.floor(clampNumber(value.currentIndex, 0, 1_000_000, 0)),
      timeMs: clampNumber(value.timeMs, 0, 1_000_000_000, 0),
      progress: clampNumber(value.progress, 0, 100, 0),
      durationMs: clampNumber(value.durationMs, 0, 1_000_000_000, 0),
      volume: Math.round(clampNumber(value.volume, 0, 100, 72)),
      playMode: mode,
    }
  } catch {
    return {}
  }
}
const savedPlayback = loadSavedPlayback()
type SyncedState = {
  currentIndex: number
  currentId?: string
  playing: boolean
  volume: number
  progress: number
  timeMs: number
  durationMs: number
  lyrics: string
  playMode: PlayMode
}
type ChannelMessage =
  | {type: 'state'; ownerId: string; state: SyncedState}
  | {type: 'settings'; volume?: number; playMode?: PlayMode}
  | {type: 'command'; action: 'toggle'|'next'|'previous'}
  | {type: 'sync-request'}

function windowId() {
  try {
    const label = getCurrentWindow().label || 'window'
    return `${label}:${Math.random().toString(36).slice(2, 8)}`
  } catch {
    return `window:${Math.random().toString(36).slice(2, 8)}`
  }
}

const WINDOW_ID = windowId()
// Track objects are immutable; keeping the library shallow avoids creating tens
// of thousands of deep reactive proxies and keeps render work bounded.
const tracks = shallowRef<FnTrack[]>([])
const trackIndexById = new Map<string, number>()
const currentIndex = ref(0)
const playing = ref(false)
const volume = ref(savedPlayback.volume ?? 72)
const progress = ref(savedPlayback.progress ?? 0)
const connected = ref(false)
const syncedAt = ref('尚未同步')
const address = ref('')
const configured = ref(false)
const busy = ref(false)
const lyrics = ref('')
const playMode = ref<PlayMode>(savedPlayback.playMode || 'list')
const timeMs = ref(savedPlayback.timeMs ?? 0)
const durationMs = ref(savedPlayback.durationMs ?? 0)
const current = computed(() => tracks.value[currentIndex.value])
const hiresCount = computed(() => {
  let count = 0
  for (const track of tracks.value) if (track.quality === 'Hi-Res') count++
  return count
})

let libraryLoaded = false
let pendingRemoteState: SyncedState | undefined
let pendingRestore: {currentId?: string; currentIndex: number} | undefined = savedPlayback.currentId
  ? {currentId: savedPlayback.currentId, currentIndex: savedPlayback.currentIndex ?? 0}
  : undefined
let playbackOwnerId: string | null = null
let loadedTrackId: string | null = null
let lyricTrackId: string | null = null
let lastProgressBroadcast = 0
let lastPlaybackPersist = 0
const audio = typeof Audio !== 'undefined' ? new Audio() : null

const CHANNEL_NAME = 'xstar-fnmusic'
let channel: BroadcastChannel | undefined

function ownsPlayback() {
  return playbackOwnerId === WINDOW_ID
}

function post(message: ChannelMessage) {
  try { channel?.postMessage(message) } catch { /* channel closed */ }
}

function sendControl(action: 'toggle'|'next'|'previous') {
  post({type: 'command', action})
}

function persistPlayback(force = false) {
  if (typeof localStorage === 'undefined') return
  const stamp = Date.now()
  if (!force && stamp - lastPlaybackPersist < 2000) return
  lastPlaybackPersist = stamp
  try {
    localStorage.setItem(PLAYBACK_KEY, JSON.stringify({
      currentId: current.value?.id,
      currentIndex: currentIndex.value,
      timeMs: timeMs.value,
      progress: progress.value,
      durationMs: durationMs.value,
      volume: volume.value,
      playMode: playMode.value,
    } satisfies SavedPlayback))
  } catch { /* playback persistence is best-effort */ }
}

function snapshot(): SyncedState {
  return {
    currentIndex: currentIndex.value,
    currentId: current.value?.id,
    playing: playing.value,
    volume: volume.value,
    progress: progress.value,
    timeMs: timeMs.value,
    durationMs: durationMs.value,
    lyrics: lyrics.value,
    playMode: playMode.value,
  }
}

function broadcastState() {
  if (!ownsPlayback()) return
  post({type: 'state', ownerId: WINDOW_ID, state: snapshot()})
}

function broadcastSettings(patch: {volume?: number; playMode?: PlayMode}) {
  post({type: 'settings', ...patch})
}

function silenceLocalAudio() {
  if (!audio) return
  if (audio.getAttribute('src')) {
    audio.pause()
    audio.removeAttribute('src')
    audio.load()
  } else if (!audio.paused) {
    audio.pause()
  }
  loadedTrackId = null
}

function trackIndexFor(currentId: string | undefined, fallback: number) {
  const byId = currentId ? trackIndexById.get(currentId) ?? -1 : -1
  return byId >= 0 ? byId : Math.max(0, Math.min(fallback, tracks.value.length - 1))
}

function resolvePendingCurrent() {
  if (!tracks.value.length) return
  if (pendingRemoteState) {
    const state = pendingRemoteState
    currentIndex.value = trackIndexFor(state.currentId, state.currentIndex)
    pendingRemoteState = undefined
    pendingRestore = undefined
    return
  }
  if (pendingRestore) {
    const restore = pendingRestore
    currentIndex.value = trackIndexFor(restore.currentId, restore.currentIndex)
    pendingRestore = undefined
  }
}

function applyRemoteState(ownerId: string, state: SyncedState) {
  if (ownerId === WINDOW_ID) return
  if (playbackOwnerId !== ownerId) {
    playbackOwnerId = ownerId
    silenceLocalAudio()
  } else if (loadedTrackId) {
    silenceLocalAudio()
  }
  pendingRemoteState = state
  pendingRestore = undefined
  playing.value = state.playing
  volume.value = state.volume
  progress.value = state.progress
  timeMs.value = state.timeMs
  durationMs.value = state.durationMs
  lyrics.value = state.lyrics
  playMode.value = state.playMode
  if (tracks.value.length) resolvePendingCurrent()
}

function applySettings(message: {volume?: number; playMode?: PlayMode}) {
  if (typeof message.volume === 'number') {
    volume.value = Math.max(0, Math.min(100, Math.round(message.volume)))
    if (audio) audio.volume = volume.value / 100
  }
  if (message.playMode === 'list' || message.playMode === 'shuffle' || message.playMode === 'single') {
    playMode.value = message.playMode
  }
}

function formatDuration(value: number) {
  const seconds = Math.max(0, Math.round(value / 1000))
  return `${String(Math.floor(seconds / 60)).padStart(2, '0')}:${String(seconds % 60).padStart(2, '0')}`
}

function toTrack(track: ApiTrack, index: number): FnTrack {
  return {id: track.guid, title: track.title, artist: track.artist, album: track.album, quality: track.quality, duration: formatDuration(track.duration_ms), duration_ms: track.duration_ms, cover: index % 6}
}

async function hydrateTracks(list: ApiTrack[]) {
  const next = list.map(toTrack)
  trackIndexById.clear()
  next.forEach((track, index) => trackIndexById.set(track.id, index))
  tracks.value = next
  if (!tracks.value.some((_, index) => index === currentIndex.value)) currentIndex.value = 0
  libraryLoaded = true
  resolvePendingCurrent()
  if (ownsPlayback()) broadcastState()
}

async function startLocalTrack(track: FnTrack, startMs: number) {
  if (!audio) return
  audio.pause()
  audio.src = await invoke<string>('fnmusic_stream_url', {guid: track.id})
  loadedTrackId = track.id
  audio.volume = volume.value / 100
  if (startMs > 0) {
    await new Promise<void>((resolve, reject) => {
      const applySeek = () => {
        const duration = Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : startMs / 1000
        audio.currentTime = Math.min(startMs / 1000, Math.max(0, duration - 0.15))
      }
      const cleanup = () => {
        audio.removeEventListener('loadedmetadata', onMeta)
        audio.removeEventListener('error', onError)
      }
      const onMeta = () => {
        cleanup()
        try { applySeek(); resolve() } catch (error) { reject(error) }
      }
      const onError = () => {
        cleanup()
        reject(new Error('音频加载失败'))
      }
      audio.addEventListener('loadedmetadata', onMeta)
      audio.addEventListener('error', onError)
      if (audio.readyState >= 1) {
        cleanup()
        try { applySeek(); resolve() } catch (error) { reject(error) }
      }
    })
  }
  await audio.play()
}

async function play(index = currentIndex.value, startMs = 0) {
  if (!tracks.value.length) return
  playbackOwnerId = WINDOW_ID
  currentIndex.value = Math.max(0, Math.min(index, tracks.value.length - 1))
  const track = tracks.value[currentIndex.value]
  const trackChanged = loadedTrackId !== track.id
  timeMs.value = startMs
  durationMs.value = track.duration_ms || 0
  progress.value = durationMs.value > 0 ? Math.min(100, startMs / durationMs.value * 100) : 0
  if (trackChanged) lyrics.value = ''
  broadcastState()
  persistPlayback(true)
  try {
    await startLocalTrack(track, startMs)
  } catch (error) {
    playing.value = false
    loadedTrackId = null
    broadcastState()
    throw error
  }
  // Lyrics are optional: a failed/slow lyrics request must never reset the
  // playing state or unload audio that already started.
  if (lyricTrackId !== track.id) {
    try {
      const result = await invoke<{content: string}>('fnmusic_lyrics', {guid: track.id})
      if (loadedTrackId === track.id) {
        lyrics.value = result.content
        lyricTrackId = track.id
        broadcastState()
      }
    } catch { /* keep playing without lyrics */ }
  }
}

async function resumePlayback() {
  const track = current.value
  if (!track) return
  playbackOwnerId = WINDOW_ID
  if (audio && loadedTrackId === track.id && audio.getAttribute('src')) {
    audio.volume = volume.value / 100
    try {
      await audio.play()
      broadcastState()
    } catch (error) {
      playing.value = false
      broadcastState()
      throw error
    }
    return
  }
  await play(currentIndex.value, timeMs.value)
}

async function toggle() {
  if (playing.value) {
    const wasOwner = ownsPlayback()
    playbackOwnerId = WINDOW_ID
    playing.value = false
    if (wasOwner && audio && !audio.paused) audio.pause()
    else if (!wasOwner) silenceLocalAudio()
    broadcastState()
    persistPlayback(true)
    return
  }
  try { await resumePlayback() } catch { playing.value = false; broadcastState() }
}

function advancePlayback(mode: PlayMode) {
  if (!tracks.value.length) return
  if (mode === 'single') {
    void play(currentIndex.value).catch(() => { playing.value = false; loadedTrackId = null; broadcastState() })
    return
  }
  const nextIndex = mode === 'shuffle' ? Math.floor(Math.random() * tracks.value.length) : (currentIndex.value + 1) % tracks.value.length
  void play(nextIndex).catch(() => { playing.value = false; loadedTrackId = null; broadcastState() })
}

async function next() {
  advancePlayback(playMode.value)
}

async function previous() {
  if (!tracks.value.length) return
  void play((currentIndex.value - 1 + tracks.value.length) % tracks.value.length).catch(() => { playing.value = false; loadedTrackId = null; broadcastState() })
}

async function shuffle() {
  if (!tracks.value.length) return
  playMode.value = 'shuffle'
  broadcastSettings({playMode: 'shuffle'})
  void play(Math.floor(Math.random() * tracks.value.length)).catch(() => { playing.value = false; loadedTrackId = null; broadcastState() })
}

function cyclePlayMode() {
  const nextMode: PlayMode = playMode.value === 'list' ? 'shuffle' : playMode.value === 'shuffle' ? 'single' : 'list'
  playMode.value = nextMode
  broadcastSettings({playMode: nextMode})
  if (ownsPlayback()) broadcastState()
  persistPlayback(true)
}

function setVolume(value: number) {
  const nextVolume = Math.max(0, Math.min(100, Math.round(value)))
  volume.value = nextVolume
  if (audio) audio.volume = nextVolume / 100
  broadcastSettings({volume: nextVolume})
  if (ownsPlayback()) broadcastState()
  persistPlayback(true)
}

async function loadLibrary() {
  const list = await invoke<ApiTrack[]>('fnmusic_library')
  await hydrateTracks(list)
  return tracks.value
}

async function loadConfig() {
  const config = await invoke<{address: string; username: string; configured: boolean; synced_at?: number; track_count: number}>('fnmusic_get_config')
  address.value = config.address
  configured.value = config.configured
  syncedAt.value = config.synced_at ? new Date(config.synced_at * 1000).toLocaleString('zh-CN') : '尚未同步'
  if (config.configured || config.track_count) await loadLibrary()
  return config
}

async function saveConnection(value: string, username: string, password: string) {
  const config = await invoke<{address: string; configured: boolean}>('fnmusic_save_config', {address: value, username, password})
  address.value = config.address
  configured.value = config.configured
  connected.value = false
}

async function testConnection(form: {address: string; username: string; password: string}) {
  const result = await invoke<string>('fnmusic_test_connection', form)
  connected.value = true
  return result
}

async function sync() {
  busy.value = true
  try {
    const result = await invoke<{tracks: ApiTrack[]; synced_at: number}>('fnmusic_sync_library')
    await hydrateTracks(result.tracks)
    syncedAt.value = new Date(result.synced_at * 1000).toLocaleString('zh-CN')
    connected.value = true
    return result
  } finally {
    busy.value = false
  }
}

if (audio) {
  audio.preload = 'auto'
  audio.volume = volume.value / 100
  audio.addEventListener('timeupdate', () => {
    if (!ownsPlayback()) return
    timeMs.value = audio.currentTime * 1000
    if (audio.duration && Number.isFinite(audio.duration)) {
      durationMs.value = audio.duration * 1000
      progress.value = audio.currentTime / audio.duration * 100
    }
    const stamp = Date.now()
    if (stamp - lastProgressBroadcast >= 500) {
      lastProgressBroadcast = stamp
      broadcastState()
      persistPlayback()
    }
  })
  audio.addEventListener('play', () => {
    if (!ownsPlayback()) return
    playing.value = true
    broadcastState()
  })
  audio.addEventListener('pause', () => {
    if (!ownsPlayback()) return
    playing.value = false
    broadcastState()
    persistPlayback(true)
  })
  audio.addEventListener('ended', () => {
    if (!ownsPlayback()) return
    playing.value = false
    broadcastState()
    advancePlayback(playMode.value)
  })
  audio.addEventListener('error', () => {
    if (!ownsPlayback()) return
    playing.value = false
    broadcastState()
  })
}

if (typeof BroadcastChannel !== 'undefined') {
  channel = new BroadcastChannel(CHANNEL_NAME)
  channel.onmessage = event => {
    const message = event.data as ChannelMessage
    if (!message) return
    if (message.type === 'state') {
      applyRemoteState(message.ownerId, message.state)
    } else if (message.type === 'settings') {
      applySettings(message)
    } else if (message.type === 'command') {
      if (ownsPlayback()) {
        if (message.action === 'toggle') void toggle()
        else if (message.action === 'next') void next()
        else if (message.action === 'previous') void previous()
      }
    } else if (message.type === 'sync-request') {
      if (ownsPlayback()) broadcastState()
    }
  }
  post({type: 'sync-request'})
}

if (typeof window !== 'undefined' && !(window as typeof window & {__fnMusicListener__?: boolean}).__fnMusicListener__) {
  (window as typeof window & {__fnMusicListener__?: boolean}).__fnMusicListener__ = true
  void listen('fnmusic-library-changed', () => { void loadLibrary().catch(() => {}) })
}

export function useFnMusic() {
  const currentTime = computed(() => {
    if (!current.value) return '00:00'
    if (durationMs.value > 0) return formatDuration(timeMs.value)
    const total = current.value.duration.split(':').reduce((n, part) => n * 60 + Number(part), 0)
    const seconds = Math.round(total * progress.value / 100)
    return formatDuration(seconds * 1000)
  })
  return {tracks, currentIndex, current, hiresCount, playing, volume, progress, lyrics, playMode, connected, configured, busy, syncedAt, address, currentTime, libraryLoaded, play, toggle, next, previous, sendControl, shuffle, cyclePlayMode, setVolume, sync, saveConnection, loadConfig, loadLibrary, testConnection}
}
