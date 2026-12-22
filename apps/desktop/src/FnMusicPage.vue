<script setup lang="ts">
import {computed, onMounted, onUnmounted, ref, watch} from 'vue'
import {listen, type UnlistenFn} from '@tauri-apps/api/event'
import {Check, Cloud, Music2, Pause, Play, RefreshCw, Repeat, Repeat1, Search, Settings2, Shuffle, SkipBack, SkipForward, SlidersHorizontal, Volume2, X} from 'lucide-vue-next'
import {useFnMusic} from './fnmusic'
import FnMusicSelect from './FnMusicSelect.vue'

declare function toast(message: string): void
const music = useFnMusic()
const query = ref('')
const filter = ref<'all'|'recent'|'hires'>('all')
const settingsOpen = ref(false)
const addressDraft = ref(music.address.value)
const passwordVisible = ref(false)
const usernameDraft = ref('')
const passwordDraft = ref('')
const testing = ref(false)
const syncMessage = ref('')
const syncError = ref('')
const page = ref(1)
const pageSize = ref(50)
const pageSizeOptions = [{value: '25', label: '25 首'}, {value: '50', label: '50 首'}, {value: '100', label: '100 首'}, {value: '200', label: '200 首'}]
const playModeLabel = computed(() => music.playMode.value === 'list' ? '列表循环' : music.playMode.value === 'shuffle' ? '随机播放' : '单曲循环')
const filtered = computed(() => music.tracks.value.filter((track, index) => {
  const q = query.value.trim().toLowerCase()
  const matches = !q || `${track.title} ${track.artist} ${track.album}`.toLowerCase().includes(q)
  return matches && (filter.value === 'all' || (filter.value === 'recent' && index < 4) || (filter.value === 'hires' && track.quality === 'Hi-Res'))
}))
const totalPages = computed(() => Math.max(1, Math.ceil(filtered.value.length / pageSize.value)))
const pagedTracks = computed(() => filtered.value.slice((page.value - 1) * pageSize.value, page.value * pageSize.value))
const pageNumbers = computed(() => {
  const total = totalPages.value
  const current = page.value
  const start = Math.max(1, Math.min(current - 2, total - 4))
  return Array.from({length: Math.min(5, total)}, (_, index) => start + index)
})
let stopSyncProgress: UnlistenFn | undefined
watch([filtered, () => filter.value, query], () => { if (page.value > totalPages.value) page.value = totalPages.value; else page.value = 1 })
onMounted(() => {
  void music.loadConfig().then(config => { usernameDraft.value = config.username }).catch(() => {})
  void listen<{phase: string; page: number; discovered: number; message: string}>('fnmusic-sync-progress', event => {
    syncMessage.value = event.payload.message
  }).then(stop => { stopSyncProgress = stop })
})
onUnmounted(() => { stopSyncProgress?.() })
async function openSettings() { addressDraft.value = music.address.value; try { const config=await music.loadConfig(); usernameDraft.value=config.username } catch { /* first-time setup */ } settingsOpen.value = true }
async function saveSettings() { try { await music.saveConnection(addressDraft.value, usernameDraft.value, passwordDraft.value); settingsOpen.value = false; toast('飞牛音乐连接设置已保存') } catch (error) { toast(String(error)) } }
async function sync() { if (music.busy.value) return; syncError.value=''; syncMessage.value='正在登录飞牛音乐…'; try { await music.sync(); syncMessage.value=`同步完成 · ${music.tracks.value.length} 首歌曲`; toast(`音乐库同步完成 · ${music.tracks.value.length} 首歌曲`) } catch (error) { syncMessage.value=''; syncError.value=String(error); toast(syncError.value) } }
async function testConnection() { if (testing.value) return; testing.value=true; try { await music.testConnection({address:addressDraft.value,username:usernameDraft.value,password:passwordDraft.value}); toast('连接成功，可以保存设置') } catch (error) { toast(String(error)) } finally { testing.value=false } }
async function play(track: typeof music.tracks.value[number]) { try { await music.play(music.tracks.value.indexOf(track)); if (music.current.value) toast(`正在播放 · ${music.current.value.title}`) } catch (error) { toast(`播放失败：${String(error)}`) } }
function goPage(next: number) { page.value = Math.max(1, Math.min(totalPages.value, next)) }
function setPageSize(value: string) { pageSize.value = Number(value); page.value = 1 }
</script>

<template>
  <div class="fnmusic-app fnmusic-page">
    <div class="fnmusic-page-head">
      <div class="fnmusic-page-title"><span class="fnmusic-page-icon"><Music2/></span><div><div class="fnmusic-eyebrow">官方插件 · fnmusic</div><h1>飞牛音乐</h1><p>从飞牛音乐同步远程曲库，随时开始播放。</p></div></div>
      <div class="fnmusic-page-actions"><button type="button" class="fnmusic-btn ghost" @click="openSettings"><Settings2/><span>连接设置</span></button><button type="button" class="fnmusic-btn ghost" :disabled="!music.tracks.value.length" @click="music.shuffle()"><Shuffle/><span>随机播放</span></button><button type="button" class="fnmusic-btn primary" :disabled="music.busy.value" @click="sync"><RefreshCw :class="{spinning: music.busy.value}"/><span>{{music.busy.value ? '同步中…' : '同步音乐库'}}</span></button></div>
    </div>
    <div class="fnmusic-status"><span class="fnmusic-status-light" :class="{offline: !music.connected.value}"/><b>{{music.connected.value ? '飞牛音乐已连接' : music.configured.value ? '尚未连接' : '尚未配置'}}</b><span v-if="music.address.value">·</span><span v-if="music.address.value">{{music.address.value.replace(/^https?:\/\//, '')}}</span><span class="fnmusic-status-tail"><Cloud/>已同步 {{music.syncedAt.value}} · {{music.tracks.value.length}} 首歌曲</span></div>
    <div v-if="syncMessage || syncError" class="fnmusic-sync-feedback" :class="{error: !!syncError}"><RefreshCw v-if="!syncError" class="spinning"/><span>{{syncError || syncMessage}}</span><button v-if="syncError" type="button" @click="sync">重试</button></div>
    <div class="fnmusic-layout">
      <section class="fnmusic-library-card">
        <div class="fnmusic-now-strip" :class="{playing: music.playing.value, empty: !music.current.value}">
          <template v-if="music.current.value">
            <div class="fnmusic-now-art" :class="`cover-${music.current.value.cover}`" aria-hidden="true"><Music2/><i/></div>
            <div class="fnmusic-now-main">
              <div class="fnmusic-now-meta-line"><span class="fnmusic-now-status"><i class="fnmusic-eq" :class="{active: music.playing.value}"><b/><b/><b/><b/></i>{{music.playing.value ? '正在播放' : '已暂停'}}</span><span class="fnmusic-now-quality" :class="{plain: music.current.value.quality === '标准'}">{{music.current.value.quality}}</span></div>
              <div class="fnmusic-now-title"><b :title="music.current.value.title">{{music.current.value.title}}</b><span :title="`${music.current.value.artist} · ${music.current.value.album}`">{{music.current.value.artist}}<i>·</i>{{music.current.value.album}}</span></div>
              <div class="fnmusic-now-progress"><div class="fnmusic-now-wave" role="img" :aria-label="`播放进度 ${Math.round(music.progress.value)}%`"><i v-for="n in 36" :key="n" :style="{height: `${24 + ((n * 37) % 68)}%`}" :class="{passed: n <= Math.round(music.progress.value / 100 * 36)}"/></div><div class="fnmusic-now-time"><span>{{music.currentTime}}</span><span>{{music.current.value.duration}}</span></div></div>
            </div>
            <div class="fnmusic-now-controls">
              <div class="fnmusic-now-transport"><button type="button" aria-label="上一首" title="上一首" @click="music.previous"><SkipBack/></button><button type="button" class="fnmusic-now-play" :aria-label="music.playing.value ? '暂停' : '播放'" :title="music.playing.value ? '暂停' : '播放'" @click="music.toggle"><Pause v-if="music.playing.value"/><Play v-else/></button><button type="button" aria-label="下一首" title="下一首" @click="music.next"><SkipForward/></button></div>
              <div class="fnmusic-now-utility"><button type="button" class="fnmusic-now-mode" :aria-label="`播放模式：${playModeLabel}`" :title="`播放模式：${playModeLabel}`" @click="music.cyclePlayMode"><Repeat v-if="music.playMode.value === 'list'"/><Shuffle v-else-if="music.playMode.value === 'shuffle'"/><Repeat1 v-else/><span>{{playModeLabel}}</span></button><div class="fnmusic-now-volume"><Volume2/><input :value="music.volume.value" type="range" min="0" max="100" aria-label="音量" @input="music.setVolume(Number(($event.target as HTMLInputElement).value))"></div></div>
            </div>
          </template>
          <div v-else class="fnmusic-now-placeholder"><div class="fnmusic-now-art fnmusic-now-art-empty" aria-hidden="true"><Music2/></div><div class="fnmusic-now-placeholder-copy"><b>尚未播放歌曲</b><span>同步曲库后双击列表中的歌曲开始播放</span></div><span class="fnmusic-now-placeholder-hint"><Play/>等待播放</span></div>
        </div>
      <div class="fnmusic-toolbar"><div class="fnmusic-segments" role="tablist"><button v-for="item in [{id:'all',label:'全部歌曲',count:music.tracks.value.length},{id:'recent',label:'最近添加',count:Math.min(12,music.tracks.value.length)},{id:'hires',label:'Hi-Res',count:music.tracks.value.filter(track => track.quality === 'Hi-Res').length}]" :key="item.id" type="button" role="tab" :aria-selected="filter === item.id" :class="{active: filter === item.id}" @click="filter = item.id as typeof filter">{{item.label}} <small>{{item.count}}</small></button></div><label class="fnmusic-search"><Search/><input v-model="query" type="search" autocomplete="off" placeholder="搜索歌名、歌手或专辑" aria-label="搜索歌名、歌手或专辑"></label><button class="fnmusic-icon-btn" type="button" aria-label="列表设置" title="列表设置"><SlidersHorizontal/></button></div>
        <div class="fnmusic-table-head"><span>#</span><span>歌曲</span><span>专辑</span><span>音质</span><span>时长</span><span/></div>
        <div v-if="music.busy.value" class="fnmusic-sync-progress-card"><div class="fnmusic-sync-progress-head"><RefreshCw class="spinning"/><b>正在同步音乐库</b><span>{{music.tracks.value.length}} 首已读取</span></div><p>{{syncMessage || '正在连接飞牛音乐…'}}</p><div class="fnmusic-sync-bar"><i :style="{width: music.tracks.value.length ? Math.min(92, Math.max(8, music.tracks.value.length / 100)) + '%' : '8%'}"/></div></div>
        <div class="fnmusic-track-list"><button v-for="(track, index) in pagedTracks" :key="track.id" type="button" class="fnmusic-track" :class="{playing: track.id === music.current.value?.id}" title="双击播放" @dblclick="play(track)"><span class="fnmusic-track-number">{{String((page - 1) * pageSize + index + 1).padStart(2, '0')}}</span><span class="fnmusic-track-name"><i class="fnmusic-cover" :class="`cover-${track.cover}`"><Music2/></i><span><b>{{track.title}}</b><small>{{track.artist}}</small></span></span><span class="fnmusic-album">{{track.album}}</span><span class="fnmusic-quality" :class="{plain: track.quality === '标准'}">{{track.quality}}</span><span class="fnmusic-duration">{{track.duration}}</span><span class="fnmusic-track-state"><Pause v-if="track.id === music.current.value?.id && music.playing.value"/><Play v-else/></span></button><div v-if="!filtered.length && !music.busy.value" class="fnmusic-empty"><Search/><b>{{music.tracks.value.length ? '没有匹配的歌曲' : '尚未同步音乐库'}}</b><span>{{music.tracks.value.length ? '试试歌名、歌手或专辑名称' : '填写连接信息后点击同步音乐库'}}</span></div></div>
        <div class="fnmusic-list-footer"><span class="fnmusic-footer-count">显示 {{filtered.length ? (page - 1) * pageSize + 1 : 0}}–{{Math.min(page * pageSize, filtered.length)}} / {{filtered.length}} 首歌曲</span><div class="fnmusic-footer-tools"><div class="fnmusic-page-size"><span>每页</span><FnMusicSelect :model-value="String(pageSize)" :options="pageSizeOptions" aria-label="每页显示歌曲数量" @update:model-value="setPageSize"/></div><div class="fnmusic-pagination" v-if="totalPages > 1"><button type="button" aria-label="上一页" :disabled="page === 1" @click="goPage(page - 1)">‹</button><button v-for="item in pageNumbers" :key="item" type="button" :class="{active: page === item}" @click="goPage(item)">{{item}}</button><button type="button" aria-label="下一页" :disabled="page === totalPages" @click="goPage(page + 1)">›</button></div><button type="button" class="fnmusic-footer-refresh" @click="sync"><RefreshCw/><span>刷新远程曲库</span></button></div></div>
      </section>
    </div>
    <div v-if="settingsOpen" class="fnmusic-dialog-backdrop" @click.self="settingsOpen = false"><section class="fnmusic-dialog" role="dialog" aria-modal="true" aria-label="飞牛音乐连接设置"><header><div><div class="fnmusic-eyebrow">飞牛音乐</div><h2>连接设置</h2></div><button type="button" aria-label="关闭" @click="settingsOpen = false"><X/></button></header><p>配置飞牛音乐服务地址后，XStar 会通过本地安全连接访问你的远程曲库。</p><label>服务地址<input v-model="addressDraft" type="url"></label><label>用户名<input v-model="usernameDraft" type="text" autocomplete="username"></label><label>密码<div class="fnmusic-password"><input v-model="passwordDraft" :type="passwordVisible ? 'text' : 'password'" autocomplete="current-password"><button type="button" @click="passwordVisible = !passwordVisible">{{passwordVisible ? '隐藏' : '显示'}}</button></div></label><div class="fnmusic-connection-ok" v-if="music.connected.value"><Check/> <span><b>连接正常</b><small>飞牛音乐账号验证成功</small></span></div><div class="fnmusic-connection-ok fnmusic-connection-wait" v-else><span><b>尚未验证连接</b><small>填写以上信息后即可测试，无需先保存</small></span></div><footer><button type="button" class="fnmusic-btn ghost" :disabled="testing" @click="testConnection">{{testing ? '测试中…' : '测试连接'}}</button><button type="button" class="fnmusic-btn primary" @click="saveSettings">保存设置</button></footer></section></div>
  </div>
</template>
