import {createApp} from 'vue'
import App from './App.vue'
import './app.css'
import './workshop.css'
import './todo.css'
import './pomodoro.css'
import './fnmusic.css'
import './fnmusic-fixes.css'

// Small confirmation and naming dialogs stay with their owner. Keep their
// title reachable even when the native window is resized during a drag.
function positionDialog(dialog:HTMLDialogElement,x:number,y:number){
  const left=Math.max(0,Math.min(x,innerWidth-dialog.offsetWidth))
  const top=Math.max(0,Math.min(y,innerHeight-dialog.offsetHeight))
  Object.assign(dialog.style,{margin:'0',left:`${left}px`,top:`${top}px`})
}
document.addEventListener('pointerdown',e=>{
  if(!e.isPrimary||e.button!==0||!(e.target instanceof Element)||e.target.closest('button'))return
  const title=e.target.closest<HTMLElement>(':is(.file-action,#studio-dialog) h2')
  const dialog=title?.closest('dialog')
  if(!title||!dialog)return
  const {left,top}=dialog.getBoundingClientRect()
  const move=(event:PointerEvent)=>{
    if(event.pointerId===e.pointerId)positionDialog(dialog,left+event.clientX-e.clientX,top+event.clientY-e.clientY)
  }
  title.setPointerCapture(e.pointerId)
  title.addEventListener('pointermove',move)
  title.addEventListener('lostpointercapture',()=>title.removeEventListener('pointermove',move),{once:true})
})
window.addEventListener('resize',()=>{
  const dialog=document.querySelector<HTMLDialogElement>(':is(.file-action,#studio-dialog)[open]')
  if(dialog)positionDialog(dialog,dialog.offsetLeft,dialog.offsetTop)
})
document.addEventListener('close',e=>{
  if(e.target instanceof HTMLDialogElement&&e.target.matches('.file-action,#studio-dialog'))e.target.removeAttribute('style')
},true)
createApp(App).mount('#desk')
