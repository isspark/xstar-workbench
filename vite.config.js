import vue from '@vitejs/plugin-vue'
import {defineConfig} from 'vite'
import {copyFileSync,cpSync,mkdirSync} from 'node:fs'
import {resolve} from 'node:path'

// Share the original artwork, styles and studio, without shipping the demo runtime.
const assets=resolve('.tools/desktop')
mkdirSync(assets,{recursive:true})
for(const file of ['ui.css','shared.js','studio.css','studio.js','card-align.js','walls.js','sky.js'])
  copyFileSync(`prototype/${file}`,`${assets}/${file}`)
copyFileSync('apps/desktop/src/studio-host.js',`${assets}/studio-host.js`)
cpSync('prototype/assets',`${assets}/assets`,{recursive:true})
export default defineConfig({root:'apps/desktop',publicDir:assets,plugins:[vue()],server:{port:5173,strictPort:true},build:{outDir:resolve('dist'),emptyOutDir:true,rollupOptions:{input:[resolve('apps/desktop/index.html'),resolve('apps/desktop/bar.html'),resolve('apps/desktop/dock.html'),resolve('apps/desktop/dock-tray.html'),resolve('apps/desktop/dock-popup.html'),resolve('apps/desktop/notification-dock.html'),resolve('apps/desktop/notification-panel.html')]}}})
