import vue from '@vitejs/plugin-vue'
import {defineConfig} from 'vite'
import {copyFileSync,cpSync,mkdirSync} from 'node:fs'
import {resolve} from 'node:path'

// Publish only the theme editor and its static dependencies, never node_modules.
const assets=resolve('.tools/editor')
mkdirSync(assets,{recursive:true})
for(const file of ['ui.js','ui.css','studio.css','studio.js','walls.js','sky.js'])
  copyFileSync(`prototype/${file}`,`${assets}/${file}`)
cpSync('prototype/assets',`${assets}/assets`,{recursive:true})
export default defineConfig({root:'apps/desktop',publicDir:assets,plugins:[vue()],server:{port:5173,strictPort:true},build:{outDir:resolve('dist'),emptyOutDir:true,rollupOptions:{input:[resolve('apps/desktop/index.html'),resolve('apps/desktop/editor.html')]}}})
