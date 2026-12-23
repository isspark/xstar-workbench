<script setup lang="ts">
import {computed} from 'vue'
import {Music2, Pause, Play, Repeat, Repeat1, Shuffle, SkipBack, SkipForward, Volume2} from 'lucide-vue-next'
import {useFnMusic} from './fnmusic'

const music = useFnMusic()
const playModeLabel = computed(() => music.playMode.value === 'list' ? '列表循环' : music.playMode.value === 'shuffle' ? '随机播放' : '单曲循环')
const waves = Array.from({length: 36}, (_, index) => {
  const n = index + 1
  return {n, style: {height: `${24 + ((n * 37) % 68)}%`}}
})
const passedCount = computed(() => Math.round(music.progress.value / 100 * 36))
const progressLabel = computed(() => `播放进度 ${Math.round(music.progress.value)}%`)
</script>

<template>
  <div class="fnmusic-now-strip" :class="{playing: music.playing.value, empty: !music.current.value}">
    <template v-if="music.current.value">
      <div class="fnmusic-now-art" :class="`cover-${music.current.value.cover}`" aria-hidden="true"><Music2/><i/></div>
      <div class="fnmusic-now-main">
        <div class="fnmusic-now-meta-line"><span class="fnmusic-now-status"><i class="fnmusic-eq" :class="{active: music.playing.value}"><b/><b/><b/><b/></i>{{music.playing.value ? '正在播放' : '已暂停'}}</span><span class="fnmusic-now-quality" :class="{plain: music.current.value.quality === '标准'}">{{music.current.value.quality}}</span></div>
        <div class="fnmusic-now-title"><b :title="music.current.value.title">{{music.current.value.title}}</b><span :title="`${music.current.value.artist} · ${music.current.value.album}`">{{music.current.value.artist}}<i>·</i>{{music.current.value.album}}</span></div>
        <div class="fnmusic-now-progress"><div class="fnmusic-now-wave" role="img" :aria-label="progressLabel"><i v-for="wave in waves" :key="wave.n" :style="wave.style" :class="{passed: wave.n <= passedCount}"/></div><div class="fnmusic-now-time"><span>{{music.currentTime}}</span><span>{{music.current.value.duration}}</span></div></div>
      </div>
      <div class="fnmusic-now-controls">
        <div class="fnmusic-now-transport"><button type="button" aria-label="上一首" title="上一首" @click="music.previous"><SkipBack/></button><button type="button" class="fnmusic-now-play" :aria-label="music.playing.value ? '暂停' : '播放'" :title="music.playing.value ? '暂停' : '播放'" @click="music.toggle"><Pause v-if="music.playing.value"/><Play v-else/></button><button type="button" aria-label="下一首" title="下一首" @click="music.next"><SkipForward/></button></div>
        <div class="fnmusic-now-utility"><button type="button" class="fnmusic-now-mode" :aria-label="`播放模式：${playModeLabel}`" :title="`播放模式：${playModeLabel}`" @click="music.cyclePlayMode"><Repeat v-if="music.playMode.value === 'list'"/><Shuffle v-else-if="music.playMode.value === 'shuffle'"/><Repeat1 v-else/><span>{{playModeLabel}}</span></button><div class="fnmusic-now-volume"><Volume2/><input :value="music.volume.value" type="range" min="0" max="100" aria-label="音量" @input="music.setVolume(Number(($event.target as HTMLInputElement).value))"></div></div>
      </div>
    </template>
    <div v-else class="fnmusic-now-placeholder"><div class="fnmusic-now-art fnmusic-now-art-empty" aria-hidden="true"><Music2/></div><div class="fnmusic-now-placeholder-copy"><b>尚未播放歌曲</b><span>同步曲库后双击列表中的歌曲开始播放</span></div><span class="fnmusic-now-placeholder-hint"><Play/>等待播放</span></div>
  </div>
</template>
