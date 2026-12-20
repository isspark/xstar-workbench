<script setup lang="ts">
import {File,Folder} from 'lucide-vue-next'
import {isFileKey,fileByKey,icons} from './fileLibrary'
import AppIcon from './AppIcon.vue'
import {apps} from './dockTasks'
import {programIcons,programName} from './programs'
defineProps<{id:string}>()
</script>
<template>
  <AppIcon v-if="apps.includes(id)" :index="apps.indexOf(id)"/>
  <span v-else-if="isFileKey(id)" class="app native-icon"><img v-if="icons.get(id.slice(5))" :src="icons.get(id.slice(5))" alt="" draggable="false"><component v-else :is="fileByKey.get(id)?.folder?Folder:File"/></span>
  <span v-else class="app native-icon"><img v-if="programIcons.get(id)" :src="programIcons.get(id)" alt="" draggable="false"><span v-else class="initial">{{programName(id).slice(0,1).toUpperCase()}}</span></span>
</template>
