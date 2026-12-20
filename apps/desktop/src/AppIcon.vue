<script setup lang="ts">
import { Terminal } from 'lucide-vue-next'
defineProps<{index:number}>()
const files=['vscode','github','docker','postman','git','','chrome','figma','notion','slack','firefox','blender']
</script>
<template>
  <span :class="['app', 'a'+index]">
    <img v-if="files[index]" :src="`/assets/${files[index]}.svg`" alt="" draggable="false">
    <Terminal v-else/>
  </span>
</template>
