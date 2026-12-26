import {invoke} from '@tauri-apps/api/core'

// All pages live in one shell window. Switching tabs only changes the content,
// so the frame stays stable across the entire session.
const frame:[number,number]=[1040,760]
// CSS pixels become physical pixels through the WebView's own devicePixelRatio.
// Tauri's window scale factor can report 1 on displays using custom scaling,
// which made panels open at a fraction of their designed size there.
function pixelRatio(){return Math.max(0.5,Math.min(4,window.devicePixelRatio||1))}

export function usePageWindow(){
  let serial=0
  async function present(monitor?:string){
    const request=++serial
    if(request!==serial)return
    await invoke('present_panel',{bounds:[-2147483648,-2147483648,...frame],scale:pixelRatio(),monitor:monitor||null})
  }
  return {present}
}
