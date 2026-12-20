import {computed,ref,shallowRef} from 'vue'
import {invoke} from '@tauri-apps/api/core'

export type DesktopEntry={id:string;name:string;folder:boolean;public:boolean;modified:number}
export const files=shallowRef<DesktopEntry[]>([])
export const icons=ref(new Map<string,string>())
export const fileKey=(id:string)=>'file:'+id
export const isFileKey=(key:string)=>key.startsWith('file:')
export const fileByKey=computed(()=>new Map(files.value.map(f=>[fileKey(f.id),f])))
export const fileLabel=(item:DesktopEntry)=>item.folder?item.name:item.name.replace(/\.lnk$/i,'')
const storageKey='xstar-hidden-desktop-v1'
function readHidden(){
  try{
    const ids=JSON.parse(localStorage.getItem(storageKey)??'[]')
    if(Array.isArray(ids))return new Set<string>(ids.filter(v=>typeof v==='string'))
  }catch{/* Leave desktop items accessible if a preference is damaged. */}
  return new Set<string>()
}
export const hiddenFiles=ref(readHidden())
window.addEventListener('storage',e=>{if(e.key===storageKey)hiddenFiles.value=readHidden()})
export function setFileVisibility(ids:string[],visible:boolean){
  const next=readHidden()
  for(const id of ids)if(visible)next.delete(id);else next.add(id)
  localStorage.setItem(storageKey,JSON.stringify([...next]))
  hiddenFiles.value=next
}
let refreshing:Promise<void>|undefined
export async function refreshFiles(force=false):Promise<void>{
  if(refreshing){
    if(!force)return refreshing
    await refreshing
  }
  return refreshing??=load(force).finally(()=>{refreshing=undefined})
}
async function load(force:boolean){
  const entries=await invoke<DesktopEntry[]>('desktop_entries')
  const old=new Map(files.value.map(f=>[f.id,f.modified]))
  const missing=entries.filter(f=>force||!icons.value.has(f.id)||old.get(f.id)!==f.modified)
  if(missing.length||entries.length!==old.size||force){
    files.value=entries
    const ids=new Set(entries.map(f=>f.id))
    for(const key of icons.value.keys())if(!ids.has(key))icons.value.delete(key)
  }
  for(let i=0;i<missing.length;i+=48){
    const ids=missing.slice(i,i+48).map(f=>f.id)
    const images=await invoke<[string,string|null][]>('desktop_icons',{ids})
    for(const [id,url] of images)icons.value.set(id,url??'')
  }
}
