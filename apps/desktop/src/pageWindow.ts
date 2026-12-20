import {invoke} from '@tauri-apps/api/core'

const defaults={launcher:[760,672],group:[838,624],metrics:[570,430],ai:[560,540],windows:[570,438],plugins:[856,700],settings:[816,642],studio:[900,720]}
type Page=keyof typeof defaults
function bounds(page:Page){
  return [-2147483648,-2147483648,...defaults[page]]
}

// Every page opens at its canonical frame. Movement and resizing are only
// temporary for the current open window and are discarded on the next open.
export function usePageWindow(){
  let serial=0
  async function present(page:Page){
    const request=++serial
    if(request!==serial)return
    await invoke('present_panel',{bounds:bounds(page)})
  }
  return {present}
}
