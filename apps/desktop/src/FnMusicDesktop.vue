<script setup lang="ts">
import {computed, onMounted, ref} from 'vue'
import {ArrowUpRight, Captions, Music2, Pause, Play, Repeat, Repeat1, Shuffle, SkipBack, SkipForward} from 'lucide-vue-next'
import {useFnMusic} from './fnmusic'

const props = defineProps<{quiet: boolean}>()
const emit = defineEmits<{openPage: []}>()
const music = useFnMusic()
const track = computed(() => music.current.value)
const showLyrics = ref(false)
const playModeLabel = computed(() => music.playMode.value === 'list' ? '列表循环' : music.playMode.value === 'shuffle' ? '随机播放' : '单曲循环')
const waves = Array.from({length: 36}, (_, index) => {
  const n = index + 1
  return {n, style: {height: `${22 + ((n * 37) % 64)}%`}}
})
// Keep template dependencies coarse: timeupdate fires ~4x/s, but the progress
// strip only needs to repaint when a bar or the rounded percentage changes.
const passedCount = computed(() => Math.round(music.progress.value / 100 * 36))
const progressLabel = computed(() => `播放进度 ${Math.round(music.progress.value)}%`)
onMounted(() => { void music.loadConfig().catch(() => {}) })
</script>

<template>
  <section class="fnmusic-app fnmusic-card desk-card-scale" :class="{quiet: props.quiet, playing: music.playing.value}" data-card="fnmusic" data-title="音乐" aria-label="音乐桌面卡片">
    <div class="card-fill">
    <h3 class="fnmusic-widget-head">
      <span class="fnmusic-title-icon"><Music2/></span>
      <span class="fnmusic-card-title">音乐</span>
      <span v-if="track" class="fnmusic-card-status"><i class="fnmusic-eq" :class="{active: music.playing.value}"><b/><b/><b/><b/></i>{{music.playing.value ? '正在播放' : '已暂停'}}</span>
      <button type="button" class="fnmusic-card-lyrics-toggle" :aria-label="showLyrics ? '显示封面' : '显示歌词'" :title="showLyrics ? '显示封面' : '显示歌词'" @click="showLyrics = !showLyrics"><Captions v-if="!showLyrics"/><Music2 v-else/></button>
      <button type="button" class="fnmusic-card-open" aria-label="打开音乐管理" title="打开音乐管理" @click="emit('openPage')"><ArrowUpRight/></button>
    </h3>
    <template v-if="track">
      <div v-if="!showLyrics" class="fnmusic-card-main">
        <div class="fnmusic-card-art" :class="`cover-${track.cover}`" aria-hidden="true"><Music2/><i/></div>
        <div class="fnmusic-card-copy">
          <b :title="track.title">{{track.title}}</b>
          <small :title="`${track.artist} · ${track.album}`">{{track.artist}}<i>·</i>{{track.album}}</small>
          <div class="fnmusic-card-meta"><span class="fnmusic-card-quality" :class="{plain: track.quality === '标准'}">{{track.quality}}</span><span class="fnmusic-card-time">{{music.currentTime}} / {{track.duration}}</span></div>
        </div>
      </div>
      <div v-else class="fnmusic-card-lyrics"><template v-if="music.lyrics.value"><p v-for="(line, index) in music.lyrics.value.split(/\r?\n/).filter(Boolean).slice(0, 4)" :key="index" :class="{current: index === 0}">{{line}}</p></template><span v-else>暂无歌词</span></div>
      <div class="fnmusic-card-wave" role="img" :aria-label="progressLabel"><i v-for="wave in waves" :key="wave.n" :style="wave.style" :class="{passed: wave.n <= passedCount}"/></div>
      <div class="fnmusic-card-actions">
        <button type="button" class="fnmusic-card-mode" :aria-label="`播放模式：${playModeLabel}`" :title="`播放模式：${playModeLabel}`" @click="music.cyclePlayMode"><Repeat v-if="music.playMode.value === 'list'"/><Shuffle v-else-if="music.playMode.value === 'shuffle'"/><Repeat1 v-else/></button>
        <div class="fnmusic-card-transport">
          <button type="button" aria-label="上一首" title="上一首" @click="music.previous"><SkipBack/></button>
          <button type="button" class="fnmusic-play" :aria-label="music.playing.value ? '暂停' : '播放'" :title="music.playing.value ? '暂停' : '播放'" @click="music.toggle"><Pause v-if="music.playing.value"/><Play v-else/></button>
          <button type="button" aria-label="下一首" title="下一首" @click="music.next"><SkipForward/></button>
        </div>
        <span class="fnmusic-card-spacer" aria-hidden="true"/>
      </div>
    </template>
    <div v-else class="fnmusic-now-empty"><Music2/><b>尚未同步音乐库</b><span>打开音乐管理完成账号连接和同步</span></div>
    <button type="button" class="card-grip" aria-label="调整音乐卡片大小" title="拖动调整卡片大小"/>
    </div>
  </section>
</template>
