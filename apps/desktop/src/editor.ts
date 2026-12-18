import { invoke } from '@tauri-apps/api/core'
declare const s:{theme:unknown}
declare function studio():void
declare function validatePack(v:unknown):unknown
declare const draft:unknown
declare function toast(text:string):void
declare let leave:(apply:boolean)=>void
async function init(){
 const active=await invoke('read_theme')
 if(active)s.theme=validatePack({version:1,theme:active})
 let busy=false
 leave=async apply=>{
  if(busy)return
  busy=true
  try{if(apply)await invoke('apply_theme',{theme:validatePack({version:1,theme:draft})});await invoke('dismiss_editor')}
  catch(e){toast(String(e));busy=false}
 }
 studio()
}
init().catch(e=>{document.body.textContent=String(e)})
