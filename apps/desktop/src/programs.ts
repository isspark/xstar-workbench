import {invoke} from '@tauri-apps/api/core'
import {computed,reactive,shallowRef} from 'vue'
export const apps=['VS Code','GitHub','Docker','Postman','Git','终端','Chrome','Figma','Notion','Slack','Firefox','Blender']
import {isFileKey,fileByKey,fileLabel} from './fileLibrary'

export type Card={id:string;name:string;apps:string[]}
export type Program={id:string;name:string;target?:string;model?:string}
export const installed=shallowRef<Program[]>([])
export const portables=shallowRef<Program[]>([])
export const catalog=computed(()=>[...installed.value,...portables.value])
const legacy:Record<string,string>={'VS Code':'Visual Studio Code',GitHub:'GitHub Desktop',Docker:'Docker Desktop',Git:'Git Bash',Chrome:'Google Chrome',终端:'Terminal'}
export function resolvePin(id:string){
  if(!apps.includes(id))return id
  const name=legacy[id]??id
  return installed.value.find(p=>p.name===name||p.name===id)?.id??id
}
let portableRequest=0
export async function refreshPortable(pins:string[]){
  const request=++portableRequest
  const list=pins.some(id=>id.startsWith('exe:'))?await invoke<(Program&{icon:string|null})[]>('dock_portables'):[]
  if(request!==portableRequest)return
  for(const p of portables.value)if(!pins.includes(p.id))programIcons.delete(p.id)
  for(const p of list)programIcons.set(p.id,p.icon??'')
  portables.value=list
}
export const programIcons=reactive(new Map<string,string>())
const byId=computed(()=>new Map(catalog.value.map(p=>[p.id,p.name])))
export function programName(id:string){
  if(isFileKey(id)){
    const file=fileByKey.value.get(id)
    return file?fileLabel(file):'文件已移动或删除'
  }
  return byId.value.get(id)??(apps.includes(id)?id:'未找到应用')
}
let reading:Promise<void>|undefined
export function refreshPrograms(){
  return reading??=invoke<Program[]>('programs').then(rows=>{installed.value=rows}).finally(()=>{reading=undefined})
}
// Run icon batches in order so a second caller that awaits loadIcons never
// returns while the first request for the same programs is still in flight.
let iconQueue:Promise<void>=Promise.resolve()
export function loadIcons(values:string[]){
  const ids=[...new Set(values)]
  const task=iconQueue.then(async()=>{
    const missing=ids.filter(id=>/^[a-f0-9]{64}$/.test(id)&&!programIcons.has(id))
    for(let i=0;i<missing.length;i+=48){
      const rows=await invoke<[string,string|null][]>('program_icons',{ids:missing.slice(i,i+48)})
      for(const [id,url] of rows)programIcons.set(id,url??'')
    }
  }).catch(()=>{/* Missing shell icons use the application glyph. */})
  iconQueue=task
  return task
}
const recentKey='xstar-recent-programs'
export function readRecent():string[]{
  try{const ids=JSON.parse(localStorage.getItem(recentKey)??'[]');if(Array.isArray(ids))return ids.filter(id=>typeof id==='string').slice(0,6)}catch{}
  return []
}
export function clearRecent(){localStorage.removeItem(recentKey)}
export async function launchProgram(id:string){
  if(id.startsWith('exe:'))return invoke<void>('dock_executable',{id,pin:false,hwnd:0,pid:0})
  if(isFileKey(id))return invoke<void>('desktop_open',{id:id.slice(5),reveal:false})
  const resolved=resolvePin(id)
  try{
    await invoke('program_open',{id:resolved})
  }catch(error){
    if(!apps.includes(id))throw error
    await invoke('launch_app',{path:id})
  }
  try{localStorage.setItem(recentKey,JSON.stringify([id,...readRecent().filter(v=>v!==id)].slice(0,6)))}catch{/* Launch succeeded even if storage is full. */}
}

// Windows WebView2 ships a pinyin collator. Use the first character of each
// syllable group as a boundary, keeping non-alphabetic names under #.
const pinyin=new Intl.Collator('zh-Hans-u-co-pinyin',{numeric:true,sensitivity:'base'})
const initials=Array.from('ABCDEFGHJKLMNOPQRSTWXYZ')
const boundaries=Array.from('阿八嚓搭蛾发噶哈击喀垃妈拿哦啪期然撒塌挖昔压匝')
export function letter(name:string){
  const ch=name.trim()[0]??''
  if(/\p{Script=Han}/u.test(ch)){
    for(let i=boundaries.length-1;i>=0;i--)if(pinyin.compare(ch,boundaries[i])>=0)return initials[i]
    return 'A'
  }
  const first=ch.normalize('NFKD').toUpperCase()[0]
  return first&&/[A-Z]/.test(first)?first:'#'
}
export const alphabetic=computed(()=>installed.value.map(p=>({...p,letter:letter(p.name)}))
  .sort((a,b)=>a.letter.localeCompare(b.letter,'en')||pinyin.compare(a.name,b.name)))
