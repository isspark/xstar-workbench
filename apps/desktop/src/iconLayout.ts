import {onMounted,onUnmounted,ref,watch,type Ref} from 'vue'
import {scopedStorageGet,scopedStorageKey,scopedStorageSet} from './monitorScope'

type Point={x:number;y:number}
type PositionMap=Record<string,Point>
type Box={left:number;top:number;width:number;height:number}
// Each secondary desktop window stores its own icon grid; the primary window
// keeps the historical unscoped key.
const storageKey=()=>scopedStorageKey('xstar-desktop-positions-v1')
const snapKey=()=>scopedStorageKey('xstar-snap')
const clamp=(v:number,min:number,max:number)=>Math.max(min,Math.min(max,v))
function load():PositionMap{
  try{
    const raw=JSON.parse(scopedStorageGet(storageKey())||'{}')
    return Object.fromEntries(Object.entries<Point>(raw).filter(([,p])=>p&&Number.isFinite(p.x)&&Number.isFinite(p.y)))
  }catch{return {}}
}
function bounds(el:Element){const {left,top,width,height}=el.getBoundingClientRect();return {left,top,width,height}}
function intersects(a:Box,b:Box){return a.left<b.left+b.width&&a.left+a.width>b.left&&a.top<b.top+b.height&&a.top+a.height>b.top}
const nodes=()=>[...document.querySelectorAll<HTMLElement>('.desktop-entry')]
const blocked=()=>[...document.querySelectorAll('#desk section,#clock time,#desk footer,.fallback')].filter(el=>getComputedStyle(el).visibility!=='hidden').map(bounds)

export function useIconLayout(entries:Ref<{id:string}[]>,notify:(text:string)=>void){
  const selected=ref(new Set<string>()),snap=ref(scopedStorageGet(snapKey())!=='off')
  const positions=ref(load()),marquee=ref<Box>(),dragging=ref(false)
  const pending=ref<PositionMap>({})
  let anchor='',down:Point|undefined,source='',original:PositionMap={},baseline=new Set<string>(),collapse=false
  let lastDrag=0
  const positionsKey=(id:string)=>pending.value[id]??positions.value[id]
  function style(id:string){
    const p=positionsKey(id)
    if(p)return {position:'fixed' as const,left:`clamp(4px,${p.x}px,100vw - 90px)`,top:`clamp(4px,${p.y}px,100vh - 94px)`,zIndex:dragging.value&&selected.value.has(id)?'6':'2'}
  }
  function save(){scopedStorageSet(storageKey(),JSON.stringify(positions.value))}
  function reset(){positions.value={};save()}
  function toggleSnap(){snap.value=!snap.value;scopedStorageSet(snapKey(),snap.value?'on':'off')}
  function select(id:string,add=false,range=false){
    const list=entries.value.map(v=>v.id)
    const start=list.indexOf(anchor),end=list.indexOf(id)
    if(range&&start>=0&&end>=0){selected.value=new Set(list.slice(Math.min(start,end),Math.max(start,end)+1));return}
    if(add){if(selected.value.has(id))selected.value.delete(id);else selected.value.add(id)}
    else selected.value=new Set(id?[id]:[])
    anchor=id
  }
  function start(e:PointerEvent){
    if(!e.isPrimary||e.button!==0||document.querySelector('dialog[open],body.editing'))return
    const el=e.target as HTMLElement
    if(el.closest('button:not(.desktop-entry),section,footer,.desktop-menu,input,dialog,#clock'))return
    const item=el.closest<HTMLElement>('.desktop-entry')
    source=item?.dataset.file??''
    collapse=!!source&&selected.value.has(source)&&!e.ctrlKey&&!e.shiftKey
    if(source&&!collapse)select(source,e.ctrlKey,e.shiftKey)
    if(!source&&!e.ctrlKey)select('')
    baseline=new Set(selected.value)
    down={x:e.clientX,y:e.clientY}
    original={}
    for(const node of nodes()){
      const id=node.dataset.file!
      if(selected.value.has(id)){const {left,top}=bounds(node);original[id]={x:left,y:top}}
    }
  }
  function translate(dx:number,dy:number){
    const first=original[source]
    if(!first)return
    if(snap.value){
      dx=Math.round((first.x+dx-12)/88)*88+12-first.x
      dy=Math.round((first.y+dy-60)/93)*93+60-first.y
    }
    const points=Object.values(original)
    dx=clamp(dx,4-Math.min(...points.map(p=>p.x)),innerWidth-90-Math.max(...points.map(p=>p.x)))
    dy=clamp(dy,4-Math.min(...points.map(p=>p.y)),innerHeight-94-Math.max(...points.map(p=>p.y)))
    pending.value=Object.fromEntries(Object.entries(original).map(([id,p])=>[id,{x:p.x+dx,y:p.y+dy}]))
  }
  function move(e:PointerEvent){
    if(!down||!e.isPrimary)return
    const dx=e.clientX-down.x,dy=e.clientY-down.y
    if(!dragging.value&&Math.hypot(dx,dy)<5)return
    dragging.value=true
    if(source){translate(dx,dy);return}
    const box={left:Math.min(down.x,e.clientX),top:Math.min(down.y,e.clientY),width:Math.abs(dx),height:Math.abs(dy)}
    marquee.value=box
    const next=new Set(baseline)
    for(const node of nodes()){
      const rect=bounds(node)
      if(intersects(box,rect)&&(node.style.position==='fixed'||intersects(bounds(node.closest('.desktop-grid')!),rect)))next.add(node.dataset.file!)
    }
    selected.value=next
  }
  function commit(){
    const obstacles=blocked()
    for(const node of nodes())if(!selected.value.has(node.dataset.file!))obstacles.push(bounds(node))
    if(Object.values(pending.value).some(p=>obstacles.some(b=>intersects({left:p.x+4,top:p.y+4,width:76,height:80},b)))){
      notify('此位置已有图标或组件，请移动到空白处');return
    }
    Object.assign(positions.value,pending.value);save()
  }
  function cancel(){down=undefined;dragging.value=false;pending.value={};marquee.value=undefined}
  function end(e:PointerEvent){
    if(!down||!e.isPrimary)return
    if(dragging.value){lastDrag=performance.now();if(source)commit()}
    else if(collapse)select(source)
    cancel()
  }
  function nudge(key:string){
    original={}
    for(const el of nodes())if(selected.value.has(el.dataset.file!)){
      const {left,top}=bounds(el);original[el.dataset.file!]={x:left,y:top}
    }
    source=Object.keys(original)[0]
    translate((key==='ArrowRight'?1:key==='ArrowLeft'?-1:0)*(snap.value?88:8),(key==='ArrowDown'?1:key==='ArrowUp'?-1:0)*(snap.value?93:8))
    commit();cancel()
  }
  function transfer(oldId:string,newId:string){
    if(positions.value[oldId]){positions.value[newId]=positions.value[oldId];delete positions.value[oldId];save()}
    select(newId)
  }
  watch(entries,rows=>{const ids=new Set(rows.map(r=>r.id));for(const id of selected.value)if(!ids.has(id))selected.value.delete(id)})
  onMounted(()=>{
    window.addEventListener('pointerdown',start);window.addEventListener('pointermove',move)
    window.addEventListener('pointerup',end);window.addEventListener('pointercancel',cancel);window.addEventListener('blur',cancel)
  })
  onUnmounted(()=>{
    window.removeEventListener('pointerdown',start);window.removeEventListener('pointermove',move)
    window.removeEventListener('pointerup',end);window.removeEventListener('pointercancel',cancel);window.removeEventListener('blur',cancel)
  })
  return {selected,snap,marquee,style,select,reset,toggleSnap,cancel,nudge,transfer,dragging,canOpen:()=>performance.now()-lastDrag>300}
}
