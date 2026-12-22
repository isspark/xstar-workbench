<script setup lang="ts">
import {ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {Bell,ChevronRight,Settings,SlidersHorizontal} from 'lucide-vue-next'
import TrayPanel from './TrayPanel.vue'

const busy=ref(''),error=ref('')
function hideTray(){void invoke('hide_dock_tray').catch(()=>{})}
async function run(action:'quick'|'notifications'|'tray-settings'){
  if(busy.value)return
  busy.value=action;error.value=''
  try{await invoke('bar_action',{action})}
  catch(e){error.value=String(e)}
  finally{busy.value='';hideTray()}
}
</script>

<template>
  <main class="dock-tray-root">
    <TrayPanel compact @activated="hideTray"/>
    <nav class="dock-tray-actions" aria-label="系统快捷操作">
      <button type="button" :disabled="!!busy" aria-label="快速设置" @click="run('quick')">
        <span class="tray-action-icon"><SlidersHorizontal/></span>
        <span class="tray-action-copy"><b>快速设置</b><small>网络、音量与显示</small></span>
        <ChevronRight class="tray-action-arrow" aria-hidden="true"/>
      </button>
      <button type="button" :disabled="!!busy" aria-label="通知中心" @click="run('notifications')">
        <span class="tray-action-icon"><Bell/></span>
        <span class="tray-action-copy"><b>通知中心</b><small>查看系统通知与勿扰模式</small></span>
        <ChevronRight class="tray-action-arrow" aria-hidden="true"/>
      </button>
      <button type="button" :disabled="!!busy" aria-label="任务栏设置" @click="run('tray-settings')">
        <span class="tray-action-icon"><Settings/></span>
        <span class="tray-action-copy"><b>任务栏设置</b><small>打开 Windows 任务栏设置</small></span>
        <ChevronRight class="tray-action-arrow" aria-hidden="true"/>
      </button>
    </nav>
    <p v-if="error" class="dock-tray-error" role="alert">{{error}}</p>
  </main>
</template>

<style>
.dock-tray-root{--accent:#b9a8ff;--ink:#f3f4ff;position:relative;box-sizing:border-box;display:flex;flex-direction:column;gap:10px;width:100%;height:100%;padding:14px;border:1px solid #ffffff22;border-radius:18px;background:linear-gradient(165deg,#1d213af7 0%,#171a30f7 52%,#111427fa 100%);color:#f3f4ff;box-shadow:inset 0 0 18px #04061a80,inset 0 1px 0 #ffffff16;backdrop-filter:blur(28px) saturate(130%);font-family:'Segoe UI','Microsoft YaHei UI','Microsoft YaHei',sans-serif;overflow:hidden}
.dock-tray-root *{box-sizing:border-box}
.dock-tray-root .tray-panel{width:100%;max-width:none;min-height:0;flex:none;gap:10px;padding:0;border:0;border-radius:0;background:transparent;box-shadow:none;backdrop-filter:none}
.dock-tray-root .tray-panel .tray-icon-grid{max-height:202px;overflow-x:hidden;overflow-y:auto;gap:6px;padding:0 2px 0 0;scrollbar-width:thin;scrollbar-color:#ffffff2d transparent}
.dock-tray-root .tray-panel .tray-icon-grid::-webkit-scrollbar{width:5px}
.dock-tray-root .tray-panel .tray-icon-grid::-webkit-scrollbar-thumb{border-radius:999px;background:#ffffff2b}
.dock-tray-root .tray-panel .tray-icon-item{padding:15px;border-radius:14px}
.dock-tray-root .tray-panel footer{display:none}
.dock-tray-actions{display:flex;flex-direction:column;gap:2px;flex:none;margin-top:auto;padding-top:8px;border-top:1px solid #ffffff12}
.dock-tray-actions button{display:flex;align-items:center;gap:10px;width:100%;min-height:40px;padding:5px 7px;border:1px solid transparent;border-radius:11px;background:transparent;color:#e4e7f6;font:inherit;text-align:left;cursor:pointer;transition:background .15s,border-color .15s,color .15s}
.dock-tray-actions button:hover:not(:disabled){border-color:#ffffff10;background:#ffffff0c;color:#fff}
.dock-tray-actions button:disabled{opacity:.55;cursor:default}
.tray-action-icon{display:grid;place-items:center;flex:none;width:28px;height:28px;border-radius:9px;background:color-mix(in srgb,var(--accent) 13%,transparent);color:color-mix(in srgb,var(--accent) 82%,#fff)}
.tray-action-icon svg{width:15px;height:15px}
.tray-action-copy{display:flex;flex:1;flex-direction:column;gap:1px;min-width:0}
.tray-action-copy b{font-size:12.5px;font-weight:600;line-height:1.22;letter-spacing:.01em}
.tray-action-copy small{overflow:hidden;color:#949ab6;font-size:10px;line-height:1.3;text-overflow:ellipsis;white-space:nowrap}
.tray-action-arrow{flex:none;width:14px;height:14px;color:#767e9d;transition:transform .15s,color .15s}
.dock-tray-actions button:hover:not(:disabled) .tray-action-arrow{color:var(--accent);transform:translateX(2px)}
.dock-tray-error{position:absolute;right:14px;bottom:14px;left:14px;z-index:2;margin:0;padding:8px 10px;border:1px solid #f48a9a55;border-radius:10px;background:#2a1b2ef5;color:#ffb3bf;font-size:10.5px;line-height:1.4;box-shadow:0 10px 26px #0007}
</style>
