<script setup lang="ts">
import {computed,nextTick,onMounted,onUnmounted,ref,watch} from 'vue'
import {invoke} from '@tauri-apps/api/core'
import {listen,type UnlistenFn} from '@tauri-apps/api/event'
import {currentMonitor,getCurrentWindow,primaryMonitor} from '@tauri-apps/api/window'
import {PhysicalPosition} from '@tauri-apps/api/dpi'
import {Pin} from 'lucide-vue-next'
import ProgramIcon from './ProgramIcon.vue'
import {dockLabel,dockMenu,useDockTasks,useThumbnails,useAppNotifications,type DockItem} from './dockTasks'
import {launchProgram,loadIcons,refreshPortable,refreshPrograms,resolvePin} from './programs'

type Theme={color?:string;opacity?:number;blur?:number;radius?:number;border?:number;shadow?:number;style?:number;size?:number;icons?:number;iconRadius?:number;iconInnerSize?:number;iconInnerRadius?:number;iconArtRadius?:number;iconBg?:number;iconBgColor?:string;iconSize?:number;dock?:number;dockDirection?:number;dockLogo?:number;dockSize?:number;dockOpacity?:number;dockBlur?:number;dockBorder?:number;dockShadow?:number;dockGap?:number;dockRadius?:number;dockInset?:number;dockOffset?:number}
type Config={pins:string[];cards:unknown[]|null;theme:Theme;dock_always_on_top?:boolean}
const pins=ref<string[]>([]),theme=ref<Theme>({}),error=ref(''),dragging=ref(''),expanded=ref(''),dockTop=ref(false),shown=ref(false)
const hoveredKey=ref('')
const popupHeld=ref(false)
const limit=ref(0)
const reorderGhost=ref<{item:DockItem;x:number;y:number}|undefined>()
const stops:UnlistenFn[]=[]
const {preview,clear}=useThumbnails()
const {notifications,forItem:notificationsFor}=useAppNotifications()
const POPUP_OWNER='desktop-dock'
let hoverShowTimer=0,popupShown=false,popupMode:''|'hover'|'windows'='',popupKey='',popupSeq=0
const tasksEnabled=ref(false)
const {items,icons,toggle,ready:tasksReady}=useDockTasks(()=>tasksEnabled.value,()=>pins.value,e=>error.value=String(e))
const hoverItem=computed(()=>items.value.find(item=>item.key===hoveredKey.value))
const hoverAlerting=computed(()=>!!hoverItem.value?.windows.some(task=>task.alerting))
const hoverMessages=computed(()=>hoverItem.value?notificationsFor(hoverItem.value).slice(0,6):[])
const hoverOpen=computed(()=>!!hoverItem.value&&!expanded.value&&(hoverAlerting.value||hoverMessages.value.length>0))
const native=getCurrentWindow()
const shared=globalThis as typeof globalThis & {logo?:string;logoVariants?:Record<string,string>}
const logo=shared.logo||shared.logoVariants?.dawn||''
const channel=new BroadcastChannel('xstar-pages')
let suppressClick=false
let revealed=false,revealing:Promise<void>|undefined
let resizeTimer=0,lastMeasured='',placeDock=true,forcePlace=false,lastResizeAt=0,sizeKey=''
let healTimer=0,retryTimer=0,retries=0,frameObserver:ResizeObserver|undefined
type DockDrag={pointerId:number;node:HTMLElement;finish:()=>Promise<void>}
let dragState:DockDrag|undefined
type ReorderState={pointerId:number;key:string;node:HTMLElement;axis:'x'|'y';start:number;previous:string[];move:(e:PointerEvent)=>void;end:(e:PointerEvent)=>void}
let reorderState:ReorderState|undefined

const themeNumber=(value:number|undefined,fallback:number,min:number,max:number)=>typeof value==='number'&&Number.isFinite(value)?Math.min(max,Math.max(min,value)):fallback
const dockSizeValue=computed(()=>Math.round(themeNumber(theme.value.dockSize??theme.value.size,37,22,72)))
const dockOpacity=computed(()=>Math.round(themeNumber(theme.value.dockOpacity??theme.value.opacity,48,0,100)))
const dockClear=computed(()=>dockOpacity.value<=0)
const vars=()=>({
  '--accent':theme.value.color||'#baabff',
  '--dock-size':`${dockSizeValue.value}px`,
  // The Dock's icon and button scale together; desktop app icon size lives in
  // the Appearance tab and no longer silently overrides the Dock size.
  '--icon-size':`${dockSizeValue.value}px`,
  '--icon-radius':`${iconRadius.value}%`,
  '--icon-inner-scale':`${(theme.value.iconInnerSize??72)/100}`,
  '--icon-inner-radius':`${theme.value.iconInnerRadius??50}%`,
  '--icon-art-radius':`${theme.value.iconArtRadius??0}%`,
  '--icon-bg-color':theme.value.iconBgColor||'#ffffff',
  '--dock-opacity':`${dockOpacity.value}%`,
  '--dock-gap':`${Math.round(themeNumber(theme.value.dockGap,6,0,24))}px`,
  '--dock-radius':`${Math.round(themeNumber(theme.value.dockRadius??theme.value.radius,20,0,42))}px`,
  '--dock-blur':`${Math.round(themeNumber(theme.value.dockBlur??theme.value.blur,20,0,48))}px`,
  '--dock-border':`${Math.round(themeNumber(theme.value.dockBorder??theme.value.border,30,0,100))}%`,
  '--dock-shadow':`${Math.round(themeNumber(theme.value.dockShadow??theme.value.shadow,20,0,80))}%`,
  // The Dock grows with its apps, but must stop at the screen edge and scroll
  // instead of running past the work area.
  '--dock-max-width':limit.value?`${limit.value}px`:'none',
})
// Older themes stored 2 (circle) and 3 (square). Both are now the rounded
// square at 50% and 0%, so the saved look survives the picker change.
const iconShape=computed(()=>{
  const value=theme.value.icons??0
  return value===2||value===3?4:value
})
const iconRadius=computed(()=>{
  const value=theme.value.icons??0
  if(value===2)return 50
  if(value===3)return 0
  return theme.value.iconRadius??24
})
const vertical=()=>theme.value.dockDirection===2||(!theme.value.dockDirection&&(theme.value.dock??0)>=2)
const logoPosition=computed(()=>{
  const value=Number(theme.value.dockLogo)
  return Number.isFinite(value)?Math.min(2,Math.max(0,Math.round(value))):0
})
type DockSlot={id:string;kind:'launcher'|'divider'|'items';items:DockItem[]}
const dockSlots=computed<DockSlot[]>(()=>{
  const all=items.value,launcher:DockSlot={id:'launcher',kind:'launcher',items:[]}
  if(!all.length)return [launcher]
  const divider=(id:string):DockSlot=>({id,kind:'divider',items:[]})
  if(logoPosition.value===1){
    const middle=Math.ceil(all.length/2)
    const slots:DockSlot[]=[
      {id:'items-start',kind:'items',items:all.slice(0,middle)},
      divider('divider-start'),
      launcher,
    ]
    if(all.length>middle)slots.push(divider('divider-end'),{id:'items-end',kind:'items',items:all.slice(middle)})
    return slots
  }
  const group:DockSlot={id:'items-all',kind:'items',items:all}
  return logoPosition.value===2?[group,divider('divider'),launcher]:[launcher,divider('divider'),group]
})
function dockSizeKey(){
  const t=theme.value
  // The window list and message card live in their own popup window, so the
  // Dock itself never resizes when one of them opens.
  return [t.dockSize??t.size??37,t.dockGap??6,t.dockDirection??0,t.dock??0,logoPosition.value,vertical()?1:0,items.value.length].join('|')
}
async function resizeNativeDock(delay=0){
  // Resize at most every 60ms while a slider is moving. Only size-affecting
  // theme values reach this path, so colour/opacity edits skip native work.
  clearTimeout(resizeTimer)
  const wait=Math.max(delay,60-(performance.now()-lastResizeAt))
  resizeTimer=window.setTimeout(async()=>{
    if(!revealed)return
    lastResizeAt=performance.now()
    await applyNativeSize()
    // A theme can arrive while the previous native resize is still settling.
    // Reconcile once more so a stale measurement cannot leave a transparent
    // gap around the Dock.
    window.setTimeout(()=>{if(revealed)void applyNativeSize()},180)
  },wait)
}
function dockFrame(){return document.querySelector<HTMLElement>('.dock-frame')}
// CSS pixels map to physical pixels through the WebView's own devicePixelRatio.
// Tauri's window scale factor can report 1 on displays using custom scaling,
// which left the native window at 1/ratio of the content and clipped the pill.
function pixelRatio(){return Math.max(0.5,Math.min(4,window.devicePixelRatio||1))}
// A small transparent margin keeps the fractional-pixel window edge from
// clipping the Dock's border (especially the bottom edge) on scaled displays.
const STAGE_PAD=2
async function measureLimit(){
  try{
    const monitor=await currentMonitor().then(v=>v||primaryMonitor())
    if(!monitor)return
    const unit=pixelRatio()
    const inset=theme.value.dockInset??16
    limit.value=Math.max(260,Math.round(monitor.workArea.size.width/unit-inset*2-STAGE_PAD*2))
  }catch{/* Keep the content size when the monitor cannot be read. */}
}
async function applyNativeSize(force=false){
  if(!revealed&&!force)return
  const frame=dockFrame();if(!frame)return
  const rect=frame.getBoundingClientRect();if(!rect.width||!rect.height)return
  const width=Math.ceil(rect.width)+STAGE_PAD*2,height=Math.ceil(rect.height)+STAGE_PAD*2,measured=`${width}x${height}`
  if(!forcePlace&&measured===lastMeasured&&await windowInSync(width,height))return
  const place=placeDock||forcePlace
  try{
    await invoke('resize_desktop_dock',{width,height,place,scale:pixelRatio()})
    lastMeasured=measured
    retries=0
    if(forcePlace)forcePlace=false
  }
  catch(e){
    error.value=String(e)
    // Never leave the Dock clipped because one native resize lost a race with
    // the window manager: retry a few times with a short backoff.
    if(retries<5){retries++;clearTimeout(retryTimer);retryTimer=window.setTimeout(()=>void applyNativeSize(),250*retries)}
  }
}
// innerWidth alone can lag behind a native resize, so the real window size is
// checked too: comparing the viewport with itself would lock a stale size in.
async function windowInSync(width:number,height:number){
  if(Math.abs(innerWidth-width)>=1||Math.abs(innerHeight-height)>=1)return false
  try{
    const size=await native.innerSize()
    const unit=pixelRatio()
    return Math.abs(size.width/unit-width)<1.5&&Math.abs(size.height/unit-height)<1.5
  }catch{return true}
}
// The window must always match the frame the page just laid out. Apps open and
// close while the Dock is running, so anything that changes the content has to
// reach the native size again: app count, icons that finish loading, a popup,
// or a window manager that restored the Dock at an older size.
let healing=false
async function healNativeSize(){
  if(healing||!revealed)return
  healing=true
  try{
    const frame=dockFrame();if(!frame||!frame.isConnected)return
    const rect=frame.getBoundingClientRect();if(!rect.width||!rect.height)return
    const width=Math.ceil(rect.width)+STAGE_PAD*2,height=Math.ceil(rect.height)+STAGE_PAD*2
    if(await windowInSync(width,height))return
    void resizeNativeDock(0)
  }finally{healing=false}
}
async function load(sync=false){
  if(sync){placeDock=true;forcePlace=true}
  try{
    const cfg=await invoke<Config>('get_config')
    pins.value=Array.isArray(cfg.pins)?cfg.pins:[]
    theme.value=cfg.theme||{}
    dockTop.value=!!cfg.dock_always_on_top
    // Resolve the screen limit before the first measurement so an oversized
    // Dock is already clamped to the work area.
    await measureLimit()
    if(sync&&revealed)await invoke('sync_desktop_dock')
    const programsResult=await Promise.allSettled([refreshPrograms(),refreshPortable(pins.value)])
    if(programsResult[0].status==='fulfilled')await loadIcons(pins.value.map(resolvePin))
    else error.value=`闂傚倸鍊搁崐鎼佸磹閹间礁纾归柟闂寸绾惧綊鏌熼梻瀵割槮缁炬儳缍婇弻鐔兼⒒鐎靛壊妲紒鎯у⒔閹虫捇鈥旈崘顏佸亾閿濆簼绨奸柟鐧哥秮閺岋綁顢橀悙鎼闂傚洤顦甸弻銊モ攽閸♀晜效婵炲瓨鍤庨崐婵嬪蓟閵堝绾ч柟绋块娴犳潙鈹戦纭锋敾婵＄偘绮欓妴浣肝旈崨顓犲姦濡炪倖甯掗崐濠氭儗閹剧粯鐓欑紓浣靛灩閺嬫稓鐥幆褋鍋㈤柡灞炬礃缁绘稖顦查悗姘煎墴瀵悂骞嬮敂瑙ｆ嫼闂佸憡绻傜€氼剟寮冲▎鎾寸厽婵°倐鍋撴俊顐ｇ〒閸掓帗绻濆顒€鍞ㄩ梺闈浤涢崪浣告櫗闂佽娴烽幊鎾寸珶婵犲洤绐楅柡鍥╁Ь婵啿鈹戦悩瀹犲缂佺姵宀搁弻锝夊棘閸喗鍊梺鎶芥敱閸ㄥ灝顫忔繝姘唶闁绘柨澧庣换浣糕攽閳藉棗鐏犻柣妤佹崌瀵鈽夐姀鈥充汗闂佸綊顣﹂悞锕傛偩閼测晝纾藉ù锝嗗灊閸氼偊鏌涚€ｎ剙浠辨鐐叉瀵噣宕煎┑鎰秱闂備線娼х换鍫ュ垂鐠囧弬锝夊炊椤掍讲鎷绘繛杈剧到濠€鍗烇耿娴犲鐓曢柕濞垮妽椤ュ銇勯鐐寸┛妞わ附濞婇弻锝呂旈埀顒勬煀閿濆拋娼栫紓浣股戞刊鎾煕濠靛棗顏╁ù鐘愁焽缁辨捇宕掑姣欍垽鏌ㄩ弴顏勵洭闁告帗甯楃换婵嗩潩椤掆偓閸炪劑鎮峰鍕煉鐎规洜鏁诲鎾閿涘嫬骞堟繝鐢靛仦閸ㄥ爼鏁冮锕€绀夐柣鏂垮悑閻撶喖鏌ｉ弮鍫缂佸妞介弻锛勪沪閻ｅ睗銉︺亜瑜岀欢姘跺蓟濞戙垹绠婚悹铏瑰劋閻庤顪冮妶鍡樼┛缂佹彃澧介幑銏犫攽閸♀晜鍍靛銈嗗坊閸嬫挾鈧鎸稿Λ婵嗩潖濞差亝顥堟繛鎴炴皑椤斿﹥绻濋悽闈涗汗闁稿鎹囧娲传閵夈儰鍝楀┑鐐差槹閻╊垶宕洪悙鍝勭闁挎棁妫勬禍褰掓⒑閼测斁鎷￠柛蹇旂〒閸掓帡鎮介崨濞炬嫼闂佸憡绋戦敃銉╁煕閹扮増鐓熸俊銈勭贰濞堟粎鈧鍠楅悡鈩冧繆閻戣棄鐓涢柛灞绢殕鐎氫粙姊绘担渚劸闁哄牜鍓熼幃鐑藉Ω閳轰胶顦ч柣蹇曞仒閸曟ɑ绂嶅鍕╀簻闁规崘娉涙禒褍顭胯缁嬫帡濡甸崟顖毼╅柨婵嗘噹婵箓鎮楃憴鍕闁稿锕ユ穱濠囨倻閽樺娼婇梺缁樏畷顒勊夊顓犵瘈闁汇垽娼ф禒锕傛煕閵娿儱顣抽柡渚囧枛铻栭柍褜鍓熼崺銏狀吋閸℃瑧鐦堥梺绋挎湰椤ㄥ棝寮埀顒勬⒒娴ｇ懓顕滅紒瀣灩閳ь剚鍑归崣鍐嚕閹剁瓔鏁嗛柛灞绢殔娴滈箖鎮峰▎蹇擃仾缂佲偓閸儲鐓曢柣妯虹－婢х敻鏌曢崱鏇狀槮闁宠棄顦～婊堝幢濡搫鍘為梻浣告惈椤︻垶鎮ч崘顔肩柧婵犲﹤鎳愮粈濠傘€掑锝呬壕濠殿喖锕ら…宄扮暦閹烘垟鏋庨柟瀛樼箓椤姊绘担绛嬪殐闁哥姵鐗犻幃銉╂偂鎼达絾娈鹃梺鍝勬川閸庢劙鎮￠妷鈺傜厱妞ゆ劧绲跨粻姗€鏌ㄥ☉娆戠煀闁宠鍨块幃娆撳级閹寸姳妗撶紓浣哄亾濠㈡绮旈崜浣诡潟闁绘劕鐡ㄩ崕鐔兼煥濠靛棙宸濋柨娑欑箞濮婅櫣绮欓幐搴㈡嫳闂佺厧缍婄粻鏍春閳ь剚銇勯幒宥囧妽闁稿﹥鍔楅埀顒冾潐濞叉﹢宕濋弽顓勫洭鎮ч崼鐔峰妳闂佹寧绻傚ú銊╁礉鐠鸿　鏀介柣鎰摠鐏忎即鏌涢埡浣告殻鐎规洘鍨块獮妯肩磼濡櫣妾繝鐢靛█濞佳兠洪姀锛勵洸婵犲﹤鐗婇悡娑氣偓骞垮劚閸燁偅淇婃總鍛婄厱闁靛牆楠告晶鎾煛瀹€瀣М妤犵偞甯掗濂稿炊閳哄啫骞嗛梻鍌欑閹碱偆鎮锕€绀夐柟杈剧畱缁犳牠鏌曡箛瀣偓鏇熷閻樼粯鐓曢柡鍥╁枎閻忕喖鏌涢妸銊ュ惞婵″弶鍔欓獮鎺懳旀担闀愭睏闁诲氦顫夊ú鏍洪妶澶婄厱闁割偁鍎查埛鎴︽煟閻斿憡绶茬紒鐙欏洦鐓欐い鏃傚帶閳ь剙娼￠悰顕€宕橀褎鈻岄柣搴ゎ潐濞叉粓宕㈣閸╃偤骞嬮敃鈧柋鍥煏韫囧ň鍋撻搹顐ゅ讲闂傚倸鍊搁崐鎼佸磹閻戣姤鍤勯柛鎾茬閸ㄦ繃銇勯弽顐粶缂佲偓婢舵劖鐓涢柛銉ｅ劚閻忣亪鏌￠崨顔剧疄闁哄本娲樺鍕幢濡崵褰呭┑鈩冾殔閹虫ê顫忓ú顏勫窛濠电姴鍟ˇ鈺呮⒑閸濄儱校鐎光偓閹间礁绠栭柛褎顨呴悞鍨亜閹烘垵顏柍閿嬪灴閺岋綁鎮㈤崨濠勫嚒闂佹娊鏀卞鑽ゆ閹烘挻缍囬柍杞扮劍閻忓牊绻濆▓鍨灀闁稿鎹囧娲箰鎼达絺妲堥柣搴㈠嚬閸ｏ綁銆佸▎鎾冲嵆闁靛繆妾ч幏娲⒑閸涘﹥灏扮憸鏉垮暞缁傚秵绂掔€ｎ偆鍘遍柣搴秵娴滄粓顢旈埡鍌樹簻闁哄浂浜炵粔顔姐亜閵忊€冲摵闁糕斁鍋撳銈嗗笒鐎氼剟鎷戦悢鍏肩厽闁哄啫鍊甸幏锟犳煛娴ｉ潻韬柡宀嬬秮楠炴﹢宕樺顔煎Ψ婵炲瓨绮嶇粙鎺撶┍婵犲洦鍊锋い蹇撳閸嬫捇濡舵径濠傚亶閻熸粎澧楃敮鎺旂矆婢舵劖鐓欓悗娑欘焽缁犳﹢鏌￠崱顓犵暤闁哄矉缍佸顕€宕掑Δ浣哥彵闂備浇妗ㄧ粈浣肝涘┑瀣摕婵炴垶鐭▽顏堟煙鐟欏嫬濮囨い銉︾箓閳规垿鎮欓懠顒€顣堕梺绋块叄娴滃爼宕洪悙鍝勭闁挎棁妫勬禍褰掓⒑閸撹尙鍘涢柛瀣噹琚欓柛鏇ㄥ灡閳锋垹绱掔€ｎ偒鍎ラ柛搴㈠灥閳规垿鎮欓埡浣峰濠碉紕鍋戦崐鎴﹀垂濞差亝鍤屽Δ锝呭暊閳ь剨绠撴俊鎼佸煛娴ｅ摜鐛╂俊鐐€栭悧妤呮偡瑜旈幃宄扳攽鐎ｎ偀鎷绘繛杈剧导鐠€锕傚绩娴煎瓨鐓欐繛鑼额唺缁ㄤ粙鏌嶈閸撶喎顭囪閹矂宕掑鐓庢濡炪倖鍔戦崐鎰板磻閹剧粯鏅查幖绮瑰墲閻忓秹姊虹紒妯诲碍缂佺粯鍔欓垾锔炬崉閵婏箑纾梺缁樺灦閿曗晛螞閳ユ枼鏀介柣鎰级閸ｅ綊鏌熼搹顐㈠婵″弶鍔欓獮鎺懳旈埀顒勬倿閸偁浜滈柟鐑樺灥閳ь剛鏁诲畷鎴﹀箻缂佹ɑ娅滈柟鑲╄ˉ閳ь剝灏欓幐澶娾攽閻愯尙鎽犵紒顔肩Ф閸掓帡骞樼拠鑼舵憰闂佺粯姊婚崢褎瀵奸悩缁樼厱闁哄洢鍔岀敮銊╂煏婢跺棙娅嗛柣鎾存礋閻擃偊宕堕妸锕€鏆楅梺璇茬箺娴滎剛妲愰幒鎾寸秶闁靛鍎抽悷鏌ユ倵閸偅绶查悗姘煎弮楠炲棝寮崼婵愭綂濡炪値鍋掗崗姗€宕戦幘璇茬疀妞ゆ帒顦扮€靛矂姊洪棃娑氬缂併劏鍋愰懞杈ㄧ節濮橆厾鍘遍梺缁樻椤ユ捇骞楅悩鐫酣宕惰闊剛鈧娲栭妶绋款嚕閹绢喗鍊烽柤鐓庣亪閸嬫捇宕归瑙勬杸闁圭儤濞婂畷鎰板箛閺夎法锛涢梺鍦亾閻ｎ亝绂嶅鍕╀簻闁规壋鏅涢悘顏堟煕閻樻垚鎴﹀箞閵婏妇绡€闁告侗鍣禒鈺冪磽娓氬洤鏋熼柣鐔叉櫅閻ｇ柉銇愰幒婵囨櫔闂佸憡渚楅崢鐓庢暜闂傚倸鍊搁崐鐑芥嚄閸洖纾块柣銏㈩焾閻ら箖鏌嶉崫鍕櫣闁搞劌鍊搁湁闁稿繐鍚嬮崕妤呮煛娴ｅ壊鍎旈柡灞诲妼閳规垿宕遍埡鍌傦妇绱撴担鍝勑ョ紒顕呭灦婵＄敻宕熼姘辩潉闂佺鏈〃鍡欌偓姘☉閳规垿鎮欓棃娑樹粯闂佹寧娲︽禍婊堬綖韫囨拋娲敂閸曨収鍞堕梺纭呭閹活亞寰婇崫鍕庯綁宕奸妷锔惧幗闁瑰吋鐣崹褰掑吹椤掑嫭鐓曢柟鎯ь嚟閹冲洦銇?{String(programsResult[0].reason)}`
    tasksEnabled.value=true
    await nextTick()
    if(!revealed)await revealDock()
    else void resizeNativeDock()
  }catch(e){error.value=String(e);tasksEnabled.value=true;await revealDock()}
}
async function revealDock(){
  if(revealed)return
  if(revealing)return revealing
  revealing=(async()=>{
    try{
      // Wait for program names, pinned icons and the first running-window icon
      // pass before the native window is moved on-screen.
      await tasksReady
      await nextTick()
      forcePlace=true;placeDock=true
      await applyNativeSize(true)
      revealed=true
      shown.value=true
    }catch(e){error.value=String(e)}
    finally{revealing=undefined}
  })()
  return revealing
}
let hoverTimer=0
function dockItemNode(key:string){
  return [...document.querySelectorAll<HTMLElement>('.dock-item[data-item-key]')].find(node=>node.dataset.itemKey===key)
}
async function popupAnchor(key:string){
  const node=dockItemNode(key)
  if(!node)return null
  const rect=node.getBoundingClientRect(),scale=pixelRatio()
  if(!rect.width||!rect.height)return null
  // On a horizontal Dock, anchor the card to the outer pill edge so the
  // shadowed card never overlaps the Dock; keep it centered on the item.
  const shell=node.closest<HTMLElement>('.dock-shell')?.getBoundingClientRect()
  const top=!vertical()&&shell?shell.top:rect.top
  const height=!vertical()&&shell?shell.height:rect.height
  const pos=await native.outerPosition()
  return {
    x:Math.round(pos.x+rect.left*scale),
    y:Math.round(pos.y+top*scale),
    width:Math.round(rect.width*scale),
    height:Math.round(height*scale),
    scale,
  }
}
function windowsPayload(item:DockItem){
  return {
    kind:'windows',
    name:item.name,
    alerting:item.windows.some(task=>task.alerting),
    messages:[],
    windows:item.windows,
    accent:theme.value.color||'#baabff',
  }
}
function hoverPayload(item:DockItem){
  const alerting=item.windows.some(task=>task.alerting)
  return {
    kind:'hover',
    name:item.name,
    app:item.name,
    alerting,
    messages:notificationsFor(item).slice(0,6),
    windows:item.windows,
    accent:theme.value.color||'#baabff',
    hint:alerting?'该应用有新消息，点击窗口列表切换':undefined,
  }
}
async function showDockPopup(mode:'hover'|'windows',key:string,payload:unknown){
  const seq=++popupSeq
  try{
    const anchor=await popupAnchor(key)
    if(!anchor||seq!==popupSeq)return
    await invoke('dock_popup_show',{payload,anchor,owner:POPUP_OWNER})
    if(seq===popupSeq){popupShown=true;popupMode=mode;popupKey=key}
    else if(!popupShown&&!expanded.value&&!hoveredKey.value)void invoke('dock_popup_hide').catch(()=>{})
  }catch(e){error.value=String(e)}
}
function hidePopup(mode?:'hover'|'windows'){
  if(!popupShown||(mode&&popupMode!==mode))return
  popupSeq++
  popupShown=false;popupMode='';popupKey=''
  void invoke('dock_popup_hide').catch(e=>{error.value=String(e)})
}
function cancelPendingHoverShow(){
  if(hoverShowTimer){clearTimeout(hoverShowTimer);hoverShowTimer=0}
}
function cancelHoverHide(){
  if(hoverTimer){clearTimeout(hoverTimer);hoverTimer=0}
}
function hideHover(immediate=false){
  cancelHoverHide()
  cancelPendingHoverShow()
  if(immediate||!popupHeld.value){
    hoveredKey.value=''
    hidePopup('hover')
  }
}
function hasHoverDetails(item:DockItem){
  return item.windows.some(task=>task.alerting)||notificationsFor(item).length>0
}
function itemHover(e:MouseEvent,item:DockItem){
  cancelHoverHide()
  if(expanded.value){clear();return}
  hoveredKey.value=item.key
  if(hasHoverDetails(item)){
    clear()
    cancelPendingHoverShow()
    const key=item.key
    hoverShowTimer=window.setTimeout(()=>{
      hoverShowTimer=0
      if(hoveredKey.value!==key||expanded.value)return
      const current=items.value.find(row=>row.key===key)
      if(current)void showDockPopup('hover',key,hoverPayload(current))
    },80)
    return
  }
  cancelPendingHoverShow()
  hidePopup('hover')
  preview(e,item.windows)
}
function itemLeave(){
  cancelPendingHoverShow()
  clear()
  if(expanded.value)return
  cancelHoverHide()
  hoverTimer=window.setTimeout(()=>{
    hoverTimer=0
    if(popupHeld.value)return
    hoveredKey.value=''
    hidePopup('hover')
  },240)
}
function refreshOpenPopup(){
  if(!popupShown)return
  if(popupMode==='windows'&&expanded.value){
    const item=items.value.find(row=>row.key===expanded.value)
    if(!item)expanded.value=''
    else void showDockPopup('windows',item.key,windowsPayload(item))
  }else if(popupMode==='hover'&&hoveredKey.value){
    const item=items.value.find(row=>row.key===hoveredKey.value)
    if(!item||!hasHoverDetails(item)){
      hoveredKey.value=''
      hidePopup('hover')
    }else void showDockPopup('hover',item.key,hoverPayload(item))
  }
}
watch(expanded,value=>{
  cancelPendingHoverShow();cancelHoverHide();clear()
  if(!value){
    if(popupMode==='windows')hidePopup('windows')
    return
  }
  hoveredKey.value=''
  const item=items.value.find(row=>row.key===value)
  if(!item){expanded.value='';return}
  void showDockPopup('windows',value,windowsPayload(item))
})
function click(item:DockItem){
  placeDock=false
  cancelHoverHide();cancelPendingHoverShow();clear()
  if(!item.windows.length){
    hoveredKey.value='';expanded.value='';hidePopup()
    return launchProgram(item.id??item.name).catch(e=>error.value=String(e))
  }
  if(item.windows.length>1){
    hoveredKey.value=''
    expanded.value=expanded.value===item.key?'':item.key
    return
  }
  hoveredKey.value=''
  if(expanded.value)expanded.value=''
  hidePopup('hover')
  const active=item.windows.find(task=>task.active)
  if(active)return toggle(active)
  return toggle(item.windows[0])
}
function menu(item?:DockItem){hideHover(true);expanded.value='';hidePopup();clear();void dockMenu(item).catch(e=>error.value=String(e))}
function openLauncher(){if(!suppressClick)void invoke('bar_action',{action:'start'}).catch(e=>error.value=String(e))}
async function toggleDockTop(){
  const next=!dockTop.value
  try{
    await invoke('set_dock_always_on_top',{enabled:next})
    dockTop.value=next
    channel.postMessage({dockTop:next})
  }catch(e){error.value=String(e)}
}
async function startDockDrag(e:PointerEvent){
  if(e.button!==0||!e.isPrimary||dragState)return
  const target=e.target as Element
  if(target.closest('button,.dock-popup,.dock-window-popup'))return
  e.preventDefault()
  placeDock=false
  const node=e.currentTarget as HTMLElement
  const pointerId=e.pointerId
  const startX=e.screenX,startY=e.screenY
  let origin:PhysicalPosition|undefined
  let deltaX=0,deltaY=0,pending=0
  let stopped=false
  const place=()=>{
    if(!origin)return Promise.resolve()
    return native.setPosition(new PhysicalPosition(Math.round(origin.x+deltaX),Math.round(origin.y+deltaY))).catch(err=>{error.value=String(err)})
  }
  const move=(event:PointerEvent)=>{
    if(event.pointerId!==pointerId)return
    deltaX=(event.screenX-startX)*pixelRatio()
    deltaY=(event.screenY-startY)*pixelRatio()
    if(!origin||pending)return
    pending=requestAnimationFrame(()=>{pending=0;void place()})
  }
  const finish=async()=>{
    if(stopped)return
    stopped=true
    window.removeEventListener('pointermove',move,true)
    window.removeEventListener('pointerup',finish,true)
    window.removeEventListener('pointercancel',finish,true)
    if(pending){cancelAnimationFrame(pending);pending=0}
    try{if(node.hasPointerCapture(pointerId))node.releasePointerCapture(pointerId)}catch{}
    dragState=undefined
    if(origin)await place()
    await saveDockPosition()
  }
  dragState={pointerId,node,finish}
  try{node.setPointerCapture(pointerId)}catch{}
  window.addEventListener('pointermove',move,true)
  window.addEventListener('pointerup',finish,true)
  window.addEventListener('pointercancel',finish,true)
  try{
    origin=await native.outerPosition()
    if(stopped)return
    if((deltaX||deltaY)&&!pending)pending=requestAnimationFrame(()=>{pending=0;void place()})
  }catch(err){error.value=String(err);await finish()}
}
async function saveDockPosition(){
  try{
    const [pos,size]=await Promise.all([native.outerPosition(),native.outerSize()])
    const monitor=await currentMonitor().then(v=>v||primaryMonitor())
    if(!monitor)return
    const work=monitor.workArea
    const distances=[work.size.height-(pos.y+size.height-work.position.y),pos.y-work.position.y,pos.x-work.position.x,work.size.width-(pos.x+size.width-work.position.x)]
    const edge=distances.indexOf(Math.min(...distances))
    const horizontal=edge<2
    const travel=horizontal?work.size.width:work.size.height
    const extent=horizontal?size.width:size.height
    const inset=(theme.value.dockInset??16)*pixelRatio()
    const along=horizontal?pos.x-work.position.x:pos.y-work.position.y
    const offset=Math.max(4,Math.min(96,(along-inset)/Math.max(1,travel-extent-2*inset)*100))
    await invoke('set_dock_position',{edge,offset,x:Math.round(pos.x),y:Math.round(pos.y)})
  }catch(e){error.value=String(e)}
}
function beginReorder(e:PointerEvent,item:DockItem){
  if(e.button!==0||!e.isPrimary||!item.pinned||reorderState)return
  // Keep the browser click gesture alive. The move handler cancels the gesture
  // only after the pointer has crossed the reorder threshold.
  e.stopPropagation()
  const axis=vertical()?'y':'x',start=axis==='x'?e.clientX:e.clientY,node=e.currentTarget as HTMLElement,previous=pins.value.slice()
  const state:ReorderState={pointerId:e.pointerId,key:item.key,node,axis,start,previous,move:()=>{},end:()=>{}}
  const move=(event:PointerEvent)=>{
    if(event.pointerId!==state.pointerId)return
    const current=axis==='x'?event.clientX:event.clientY
    if(!dragging.value&&Math.abs(current-state.start)<7)return
    dragging.value=state.key
    reorderGhost.value={item,x:event.clientX,y:event.clientY}
    const buttons=[...document.querySelectorAll<HTMLElement>('.dock-pinned .dock-item[data-dock-key]')].filter(v=>v.dataset.dockKey!==item.key)
    const target=buttons.find(v=>{const r=v.getBoundingClientRect();return current<(axis==='x'?r.left+r.width/2:r.top+r.height/2)})
    const next=pins.value.filter(v=>v!==state.key);const index=target?next.indexOf(target.dataset.dockKey||''):next.length
    if(index>=0)next.splice(index,0,state.key)
    if(JSON.stringify(next)!==JSON.stringify(pins.value))pins.value=next
    event.preventDefault();event.stopPropagation()
  }
  const end=async(event:PointerEvent)=>{
    if(event.pointerId!==state.pointerId)return
    if(node.hasPointerCapture(state.pointerId))node.releasePointerCapture(state.pointerId)
    window.removeEventListener('pointermove',move,true);window.removeEventListener('pointerup',end,true);window.removeEventListener('pointercancel',end,true);reorderState=undefined;reorderGhost.value=undefined
    const moved=!!dragging.value
    dragging.value=''
    if(moved){suppressClick=true;window.setTimeout(()=>suppressClick=false,0);try{const cfg=await invoke<Config>('get_config');await invoke('save_layout',{pins:pins.value,cards:cfg.cards||[],previous:cfg.cards||[],previousPins:state.previous})}catch(err){error.value=String(err);await load()}}
  }
  state.move=move;state.end=end;reorderState=state;node.setPointerCapture(e.pointerId);window.addEventListener('pointermove',move,true);window.addEventListener('pointerup',end,true);window.addEventListener('pointercancel',end,true)
}
function onWindowBlur(){
  expanded.value=''
  hideHover(true)
  clear()
  hidePopup()
}
onMounted(async()=>{
  const outside=(event:PointerEvent)=>{
    const target=event.target as Element|null
    const item=target?.closest('.dock-item')
    if(expanded.value&&!item)expanded.value=''
    if(hoveredKey.value&&!item&&!popupHeld.value){hoveredKey.value='';hidePopup('hover')}
  }
  window.addEventListener('pointerdown',outside,true)
  window.addEventListener('blur',onWindowBlur)
  window.addEventListener('resize',healNativeSize)
  stops.push(()=>window.removeEventListener('pointerdown',outside,true))
  stops.push(()=>window.removeEventListener('blur',onWindowBlur))
  stops.push(()=>window.removeEventListener('resize',healNativeSize))
  stops.push(await listen<string[]>('bar-pins',e=>{pins.value=e.payload;void refreshPrograms();void refreshPortable(e.payload)}))
  stops.push(await listen<boolean>('desktop-dock-enabled',e=>{
    if(!e.payload){hidePopup();void native.hide();return}
    // Showing the Dock again (desktop restored, Start closed, taskbar back)
    // replays it at whatever size the window kept. Re-anchor it to the current
    // content so it can never come back shorter than its apps.
    placeDock=true;forcePlace=true
    void measureLimit()
    void nextTick(()=>resizeNativeDock(0))
  }))
  stops.push(await listen<{owner?:string|null}>('dock-popup-hidden',event=>{
    const owner=event.payload?.owner
    if(owner&&owner!==POPUP_OWNER)return
    popupShown=false;popupMode='';popupKey='';popupHeld.value=false
    cancelPendingHoverShow();cancelHoverHide()
    hoveredKey.value=''
    if(expanded.value)expanded.value=''
  }))
  stops.push(await listen<{hold?:boolean;owner?:string|null}>('dock-popup-hold',event=>{
    const owner=event.payload?.owner
    if(owner&&owner!==POPUP_OWNER)return
    popupHeld.value=!!event.payload?.hold
    if(popupHeld.value){cancelHoverHide();return}
    if(expanded.value||popupMode!=='hover')return
    cancelHoverHide()
    hoverTimer=window.setTimeout(()=>{
      hoverTimer=0
      if(popupHeld.value||expanded.value)return
      hoveredKey.value=''
      hidePopup('hover')
    },180)
  }))
  stops.push(await listen('desktop-dock-blur',()=>onWindowBlur()))
  channel.onmessage=e=>{
    if(e.data?.themeChanged)void load(true)
    if(e.data?.themePreview){theme.value=e.data.themePreview;void nextTick(resizeNativeDock)}
    if(e.data?.dockTop!==undefined)dockTop.value=!!e.data.dockTop
  }
  channel.postMessage({desktopDockReady:true});stops.push(()=>channel.close())
  await load(false)
  // The frame is the single source of truth for the native window size. Watch
  // it directly so icons that finish loading, a new app appearing, or a theme
  // change always reach the window, whatever else the page is doing.
  const frame=dockFrame()
  if(frame&&typeof ResizeObserver==='function'){
    frameObserver=new ResizeObserver(()=>void resizeNativeDock(80))
    frameObserver.observe(frame)
  }
  healTimer=window.setInterval(healNativeSize,2000)
})
watch([items,theme],()=>{
  const next=dockSizeKey()
  if(next!==sizeKey){
    sizeKey=next
    void nextTick(()=>resizeNativeDock(0))
  }
  refreshOpenPopup()
},{deep:true})
watch(notifications,()=>refreshOpenPopup(),{deep:true})
watch(hoverAlerting,()=>refreshOpenPopup())
 onUnmounted(()=>{
   if(dragState){void dragState.finish()}
   clearTimeout(resizeTimer);clearTimeout(retryTimer);clearInterval(healTimer);clearTimeout(hoverTimer);clearTimeout(hoverShowTimer)
   frameObserver?.disconnect();frameObserver=undefined
   hidePopup()
   clear();stops.forEach(stop=>stop())
 })
</script>
<template>
  <div class="dock-stage" :data-icons="iconShape" :data-icon-bg="theme.iconBg ?? 0" :class="{pending:!shown,popupTop:theme.dock===0,popupBottom:theme.dock===1,popupRight:theme.dock===2,popupLeft:theme.dock===3}" :style="vars()">
    <div class="dock-frame" :class="{vertical:vertical(),popupTop:theme.dock===0,popupBottom:theme.dock===1,popupRight:theme.dock===2,popupLeft:theme.dock===3}" aria-label="Dock" @pointerdown="startDockDrag" @contextmenu.prevent="menu()">
     <div class="dock-shell" :class="{vertical:vertical(),clear:dockClear,'logo-center':logoPosition===1,'logo-end':logoPosition===2}" :data-style="theme.style??0" :data-logo="logoPosition" @pointerdown="startDockDrag">
      <template v-for="slot in dockSlots" :key="slot.id">
        <button v-if="slot.kind==='launcher'" class="dock-launcher" aria-label="打开或关闭开始" title="打开或关闭开始窗口" @click="openLauncher" v-html="logo"/>
        <em v-else-if="slot.kind==='divider'" aria-hidden="true"/>
        <div v-else class="dock-pinned" @wheel="e=>{if(!vertical()){e.preventDefault();(e.currentTarget as HTMLElement).scrollLeft+=e.deltaY}}">
          <div v-for="item in slot.items" :key="item.key" class="dock-entry">
            <button :data-item-key="item.key" :data-dock-key="item.pinned?item.key:undefined" class="dock-item" :class="{running:item.windows.length,foreground:item.windows.some(w=>w.active),attention:item.windows.some(w=>w.alerting),dragging:dragging===item.key}" :title="hoverOpen&&hoverItem?.key===item.key?undefined:dockLabel(item)" :aria-label="dockLabel(item)" @pointerdown.stop="beginReorder($event,item)" @mouseenter="itemHover($event,item)" @mouseleave="itemLeave" @click="suppressClick?suppressClick=false:click(item)" @contextmenu.prevent.stop="menu(item)">
              <ProgramIcon v-if="item.pinned&&item.id" :id="item.id"/><span v-else class="app native-icon"><img v-if="icons.get(item.key)" :src="icons.get(item.key)" alt=""><span v-else class="initial">{{item.name.slice(0,1).toUpperCase()}}</span></span><span v-if="item.windows.length>1" class="window-count">{{item.windows.length}}</span>
            </button>
          </div>
        </div>
      </template>
       <div class="dock-pin-slot"><button type="button" class="dock-pin" :class="{active:dockTop}" :aria-pressed="dockTop" :aria-label="dockTop?'取消 Dock 置顶显示':'Dock 置顶显示'" :title="dockTop?'取消 Dock 置顶显示':'Dock 置顶显示'" @pointerdown.stop @click.stop="toggleDockTop"><Pin/></button></div>
      <output v-if="error" role="alert">{{error}}</output>
    </div>
    <div v-if="reorderGhost" class="dock-reorder-ghost" :style="{left:reorderGhost.x+'px',top:reorderGhost.y+'px','--ghost-size':`${dockSizeValue}px`}"><ProgramIcon v-if="reorderGhost.item.id" :id="reorderGhost.item.id"/><span v-else class="initial">{{reorderGhost.item.name.slice(0,1).toUpperCase()}}</span></div>
    </div>
  </div>
</template>
<style>
 html,body,#dock-root{margin:0;width:100%;height:100%;overflow:hidden;background:transparent}button{font:inherit;color:inherit}.dock-frame{position:relative;display:flex;align-items:center;justify-content:center;gap:10px;width:max-content;height:max-content}.dock-frame.popupTop,.dock-frame.popupBottom{flex-direction:column}.dock-frame.popupTop .dock-popup{order:0}.dock-frame.popupTop .dock-shell{order:1}.dock-frame.popupBottom .dock-popup{order:1}.dock-frame.popupBottom .dock-shell{order:0}.dock-frame.popupRight,.dock-frame.popupLeft{flex-direction:row}.dock-frame.popupRight .dock-popup{order:1}.dock-frame.popupRight .dock-shell{order:0}.dock-frame.popupLeft .dock-popup{order:0}.dock-frame.popupLeft .dock-shell{order:1}.dock-frame.vertical{flex-direction:column}.dock-shell{--base:color-mix(in srgb,#0b0d20 90%,var(--accent));display:flex;align-items:center;justify-content:center;gap:var(--dock-gap);width:max-content;min-width:180px;height:auto;padding:clamp(5px,calc(var(--item-size) * .24),18px);box-sizing:border-box;border:1px solid color-mix(in srgb,var(--accent) var(--dock-border),transparent);border-radius:var(--dock-radius);background:color-mix(in srgb,var(--base) var(--dock-opacity),transparent);backdrop-filter:blur(var(--dock-blur)) saturate(130%);box-shadow:inset 0 0 18px color-mix(in srgb,#030413 var(--dock-shadow),transparent),inset 0 1px 0 #ffffff14;color:white;user-select:none}.dock-shell[data-style='2']{--base:#fff;color:#202542}.dock-shell[data-style='3']{--base:#110920;box-shadow:inset 0 0 18px color-mix(in srgb,var(--accent) var(--dock-shadow),transparent),inset 0 0 21px #ff42ba24}.dock-shell[data-style='4']{background:linear-gradient(135deg,#fff3,transparent 38%,#fff1),color-mix(in srgb,var(--base) var(--dock-opacity),transparent)}.dock-shell[data-style='5']{--base:#111317}.dock-shell[data-style='6']{background:linear-gradient(#ffffff24,#0002),repeating-linear-gradient(0deg,#fff1 0 1px,transparent 1px 3px),color-mix(in srgb,var(--base) var(--dock-opacity),transparent)}.dock-shell[data-style='7']{background:linear-gradient(var(--accent),var(--accent)) top left/34px 3px no-repeat,linear-gradient(var(--accent),var(--accent)) bottom right/34px 3px no-repeat,repeating-linear-gradient(0deg,#6bedff08 0 1px,transparent 1px 4px),color-mix(in srgb,var(--base) var(--dock-opacity),transparent)}.dock-shell.clear{background:transparent!important;box-shadow:none!important;backdrop-filter:none!important}.dock-shell.vertical{flex-direction:column;min-height:180px;width:auto}.dock-shell>button,.dock-shell .dock-item,.dock-system button{display:grid;place-items:center;position:relative;flex:none;padding:0;border:0;border-radius:10px;background:transparent;cursor:pointer}.dock-launcher{width:calc(var(--item-size) + 8px);height:calc(var(--item-size) + 8px);color:var(--accent)}.dock-shell:not(.vertical) .dock-launcher{margin-left:calc(var(--dock-gap) + 5px - clamp(5px,var(--item-size) * .24,18px))}.dock-launcher .logo{width:var(--item-size);height:var(--item-size)}.dock-shell>button:hover,.dock-item:hover,.dock-system button:hover{background:#ffffff1c}.dock-shell>em{display:block;flex:none;width:1px;height:calc(var(--item-size) * .86);background:#ffffff38}.dock-shell.vertical>em{width:calc(var(--item-size) * .86);height:1px}.dock-pinned{display:flex;align-items:center;gap:var(--dock-gap);min-width:0;overflow:visible}.vertical .dock-pinned{flex-direction:column}.dock-entry{display:flex;align-items:center;justify-content:center;width:var(--item-size);height:var(--item-size);flex:none}.dock-item{width:var(--item-size);height:var(--item-size);touch-action:none}.dock-item .app,.dock-item .native-icon{display:grid;place-items:center;width:var(--icon-size);height:var(--icon-size)}.dock-item .initial{display:grid;place-items:center;width:100%;height:100%;border-radius:26%;background:var(--accent);color:#161629;font-weight:600}.dock-item img{object-fit:contain;-webkit-user-drag:none}.dock-item.running:after{content:'';position:absolute;bottom:1px;width:5px;height:4px;border-radius:4px;background:white}.dock-item.foreground:after{width:18px;background:var(--accent)}.dock-item.dragging{opacity:.65;transform:scale(1.08)}.dock-item.attention{animation:dock-attention 1.06s steps(1,end) infinite}.dock-item.attention:after{background:#fbbf24!important;opacity:1!important;width:18px!important;animation:dock-attention-bar 1.06s steps(1,end) infinite}@keyframes dock-attention{0%,49.9%{background:color-mix(in srgb,var(--accent) 34%,transparent);box-shadow:0 0 0 1px color-mix(in srgb,var(--accent) 55%,transparent)}50%,100%{background:transparent;box-shadow:none}}@keyframes dock-attention-bar{0%,49.9%{width:18px!important;background:#fbbf24!important}50%,100%{width:5px!important;background:#fff!important}}@media(prefers-reduced-motion:reduce){.dock-item.attention{animation:none;background:color-mix(in srgb,var(--accent) 26%,transparent);box-shadow:0 0 0 1px color-mix(in srgb,var(--accent) 50%,transparent)}.dock-item.attention:after{animation:none}}.window-count{position:absolute;top:0;right:0;min-width:17px;height:17px;display:grid;place-items:center;border-radius:10px;background:var(--accent);color:#161629;font-size:11px;font-weight:600}.dock-system{position:relative;display:flex;align-items:center;justify-content:center;width:var(--item-size);height:var(--item-size);flex:none}.dock-system button{width:var(--item-size);height:var(--item-size)}.dock-system svg{width:20px}.dock-popup{position:relative;z-index:10;display:grid;box-sizing:border-box;gap:3px;width:220px;padding:10px;border:1px solid #ffffff28;border-radius:14px;background:#181b32f5;backdrop-filter:blur(24px);box-shadow:0 16px 44px #0008}.dock-popup{order:0}.dock-frame.popupBottom{flex-direction:column}.dock-frame.popupBottom .dock-popup{order:2}.dock-frame.popupLeft{flex-direction:row}.dock-frame.popupLeft .dock-popup{order:0}.dock-frame.popupRight{flex-direction:row}.dock-frame.popupRight .dock-popup{order:2}.dock-frame.popupTop{flex-direction:column}.dock-frame.popupTop .dock-popup{order:0}.dock-frame.vertical .dock-popup{width:220px}.dock-popup button{display:flex;align-items:center;justify-content:flex-start;gap:8px;padding:9px;border:0;border-radius:9px;background:none}.dock-popup button:hover{background:#ffffff16}.dock-popup svg{width:17px}.dock-shell output{position:fixed;bottom:100%;padding:7px 10px;border-radius:8px;background:#392445;color:white}
 .dock-entry{position:relative;display:flex;flex:none}.dock-window-popup{order:0;max-height:520px;overflow-y:auto;scrollbar-width:thin}.dock-frame.popupBottom .dock-window-popup{order:2}.dock-frame.popupRight .dock-window-popup{order:1}.dock-frame.popupTop .dock-window-popup,.dock-frame.popupLeft .dock-window-popup{order:0}.dock-window-popup button{display:flex;align-items:center;gap:8px;min-width:0;padding:8px;border:0;border-radius:8px;background:none;color:inherit;text-align:left;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.dock-window-popup button:hover,.dock-window-popup button.active{background:#ffffff16;color:var(--accent)}.dock-window-popup small{margin-left:auto;color:#aeb2ca;font-size:10px}.dock-frame.vertical:not(.popupRight):not(.popupLeft){flex-direction:column}
  .dock-system-popup{display:flex;flex-direction:column;width:min(340px,calc(100vw - 24px));height:max-content;max-height:min(620px);padding:12px;overflow:hidden}.dock-system-popup>.tray-panel{width:100%;max-width:none;min-height:0;padding:0;border:0;border-radius:0;background:transparent;box-shadow:none;backdrop-filter:none}.dock-system-popup>.tray-panel .tray-icon-grid{display:grid;grid-template-columns:repeat(5,1fr);gap:10px;width:100%;padding:4px 1px}.dock-system-popup>.tray-panel .tray-icon-item{display:grid;place-items:center;width:100%;aspect-ratio:1;min-height:0;padding:9px;border:1px solid transparent;border-radius:11px;background:transparent}.dock-system-popup>.tray-panel .tray-icon-item img{display:block;width:100%;height:100%;object-fit:contain}.dock-system-popup>.tray-panel footer{display:none}.dock-system-popup>hr{width:100%;border:0;border-top:1px solid #ffffff1c;margin:10px 0}.dock-system-popup>button{min-height:38px;padding:8px 10px}
 .dock-reorder-ghost{position:fixed;z-index:100;pointer-events:none;width:var(--ghost-size,37px);height:var(--ghost-size,37px);transform:translate(-50%,-50%) scale(1.12);display:grid;place-items:center;border-radius:12px;background:#181b32ee;box-shadow:0 12px 28px #0009;opacity:.94}.dock-reorder-ghost .app,.dock-reorder-ghost img,.dock-reorder-ghost .initial{width:var(--ghost-size,37px);height:var(--ghost-size,37px)}
/* The visible Dock shell stays pinned to its screen edge while the native window
   makes room for the window list, so opening/closing a list never moves the Dock. */
#dock-root{position:relative}
.dock-stage{--item-size:max(var(--dock-size,37px),var(--icon-size,37px));position:relative;display:flex;align-items:center;justify-content:center;width:100%;height:100%;min-width:0;min-height:0;padding:2px;box-sizing:border-box;overflow:visible}
.dock-stage.pending{visibility:hidden;pointer-events:none}
.dock-stage.popupTop{align-items:flex-end}
.dock-stage.popupBottom{align-items:flex-start}
.dock-stage.popupRight{justify-content:flex-start}
.dock-stage.popupLeft{justify-content:flex-end}
.dock-stage .dock-frame{position:relative;flex:none}
/* The shell is sized by its apps. `flex:none` keeps a transiently small native
   window from squeezing the pill until the native resize catches up. */
.dock-shell{flex:none;max-width:var(--dock-max-width,none)}
/* A Dock with more apps than the screen can hold scrolls inside the pill
   instead of growing past the work area and getting clipped. The negative
   margins keep the layout identical for the common case. */
.dock-pinned{padding:10px 2px;margin:-10px -2px;overflow-x:auto;overflow-y:hidden;scrollbar-width:none}
.dock-pinned::-webkit-scrollbar{display:none}
.dock-shell.vertical .dock-pinned{overflow:visible;padding:0;margin:0}
/* Running state sits below the icon instead of covering the artwork. */
.dock-shell .dock-item.running:after{content:'';position:absolute;left:50%;bottom:-7px;width:4px;height:4px;border-radius:999px;background:color-mix(in srgb,var(--accent) 28%,#fff);opacity:.78;box-shadow:0 0 7px color-mix(in srgb,var(--accent) 32%,transparent);transform:translateX(-50%);transition:width .16s ease,background .16s ease,opacity .16s ease,box-shadow .16s ease}
.dock-shell .dock-item.foreground:after{width:14px;height:4px;border-radius:999px;background:var(--accent);opacity:1;box-shadow:0 0 9px color-mix(in srgb,var(--accent) 58%,transparent)}
.dock-shell.vertical .dock-item.running:after{left:auto;right:-7px;top:50%;bottom:auto;transform:translateY(-50%)}
.dock-shell.vertical .dock-item.foreground:after{width:4px;height:14px}
/* Window list popup */
.dock-frame .dock-popup.dock-window-popup,.dock-frame.vertical .dock-popup.dock-window-popup{display:flex;flex-direction:column;gap:6px;box-sizing:border-box;width:252px;max-height:none;padding:8px;border:1px solid color-mix(in srgb,var(--accent,#b9a8ff) 22%,#ffffff24);border-radius:16px;background:linear-gradient(180deg,color-mix(in srgb,#202542 94%,var(--accent,#b9a8ff)) 0%,#12152afa 100%);backdrop-filter:blur(26px) saturate(135%);box-shadow:0 20px 50px #0000008a,inset 0 1px 0 #ffffff16;color:#eef0ff;overflow:hidden}
.dock-window-popup-head{display:flex;align-items:center;gap:8px;min-width:0;padding:3px 5px 5px;border-bottom:1px solid #ffffff10}
.dock-window-popup-mark{display:grid;place-items:center;flex:none;width:22px;height:22px;border-radius:7px;background:color-mix(in srgb,var(--accent,#b9a8ff) 20%,transparent);color:var(--accent,#b9a8ff);font-size:11px;font-weight:700;line-height:1}
.dock-window-popup-head strong{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-size:12px;font-weight:600;letter-spacing:.01em;color:#f4f5ff}
.dock-window-popup-head small{flex:none;margin-left:auto;padding:2px 6px;border-radius:999px;background:#ffffff10;color:#aeb2ca;font-size:10px;line-height:1.25;font-weight:500}
.dock-window-list{display:flex;flex-direction:column;gap:2px;max-height:460px;overflow-x:hidden;overflow-y:auto;scrollbar-width:thin;scrollbar-color:#ffffff2e transparent}
.dock-window-list::-webkit-scrollbar{width:6px}
.dock-window-list::-webkit-scrollbar-thumb{border-radius:999px;background:#ffffff2e}
.dock-window-popup .dock-window-list button{position:relative;display:flex;align-items:center;gap:9px;width:100%;min-width:0;min-height:36px;box-sizing:border-box;padding:7px 8px;border:1px solid transparent;border-radius:10px;background:transparent;color:#dfe2f4;font:inherit;text-align:left;white-space:nowrap;overflow:hidden;cursor:pointer;transition:background .14s,border-color .14s,color .14s}
.dock-window-popup .dock-window-list button:hover,.dock-window-popup .dock-window-list button.active{background:color-mix(in srgb,var(--accent,#b9a8ff) 11%,#ffffff06);border-color:color-mix(in srgb,var(--accent,#b9a8ff) 24%,transparent);color:#fff}
.dock-window-popup .dock-window-list button:active{transform:scale(.985)}
.window-state-dot{flex:none;width:6px;height:6px;border-radius:50%;background:#737a98;box-shadow:0 0 0 2px #ffffff08}
.dock-window-popup button.active .window-state-dot{background:var(--accent,#b9a8ff);box-shadow:0 0 8px color-mix(in srgb,var(--accent,#b9a8ff) 58%,transparent)}
.dock-window-popup button.minimized .window-state-dot{background:transparent;border:1px solid #7f86a6;box-shadow:none}
.window-title{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-size:12.5px;line-height:1.3}
.window-badge{flex:none;padding:1px 5px;border-radius:5px;background:#ffffff0d;color:#9ea4c0;font-size:9.5px;line-height:1.4}
.window-open-glyph{flex:none;width:14px;height:14px;color:#7f86a6;opacity:0;transform:translateX(-3px);transition:opacity .14s,transform .14s,color .14s}
.dock-window-popup button:hover .window-open-glyph,.dock-window-popup button.active .window-open-glyph{opacity:1;transform:none;color:var(--accent,#b9a8ff)}
.dock-frame .dock-popup.dock-hover-popup,.dock-frame.vertical .dock-popup.dock-hover-popup{width:288px;max-height:540px;overflow-y:auto;scrollbar-width:thin;scrollbar-color:#ffffff2e transparent}
.dock-hover-mark{display:grid;place-items:center;flex:none;width:22px;height:22px;border-radius:7px;background:color-mix(in srgb,var(--accent,#b9a8ff) 20%,transparent);color:var(--accent,#b9a8ff);font-size:11px;font-weight:700;line-height:1}
.dock-hover-mark.alerting{animation:dock-attention 1.06s steps(1,end) infinite}
.dock-window-popup-head small.alerting{background:color-mix(in srgb,var(--accent,#b9a8ff) 20%,transparent);color:var(--accent,#b9a8ff)}
.dock-hover-messages{display:flex;flex-direction:column;gap:2px;max-height:300px;overflow-y:auto;scrollbar-width:thin;scrollbar-color:#ffffff2e transparent}
.dock-window-popup .dock-hover-message{display:flex;align-items:flex-start;gap:8px;width:100%;min-width:0;min-height:0;padding:8px;border:1px solid transparent;border-radius:10px;background:transparent;color:#dfe2f4;font:inherit;text-align:left;white-space:normal;overflow:visible;cursor:pointer;transition:background .14s,border-color .14s}
.dock-window-popup .dock-hover-message:hover{background:color-mix(in srgb,var(--accent,#b9a8ff) 11%,#ffffff06);border-color:color-mix(in srgb,var(--accent,#b9a8ff) 24%,transparent)}
.dock-hover-message-mark{display:grid;place-items:center;flex:none;width:28px;height:28px;border-radius:8px;background:#ffffff0d;overflow:hidden}
.dock-hover-message-mark img{width:20px;height:20px;object-fit:contain}
.dock-hover-message-mark>span{font-size:11px;font-weight:650;color:var(--accent,#b9a8ff)}
.dock-hover-message-copy{display:flex;flex:1;min-width:0;flex-direction:column;gap:1px}
.dock-hover-message-copy b{overflow:hidden;font-size:12px;font-weight:600;line-height:1.35;color:#f4f5ff;text-overflow:ellipsis;white-space:nowrap}
.dock-hover-message-copy small{display:-webkit-box;overflow:hidden;margin-left:0;color:#9aa1c0;font-size:10.5px;line-height:1.4;white-space:normal;word-break:break-word;-webkit-box-orient:vertical;-webkit-line-clamp:2}
.dock-hover-message time{flex:none;color:#7f86a6;font-size:9.5px;line-height:1.5}
.window-badge.alert{background:color-mix(in srgb,var(--accent,#b9a8ff) 22%,transparent);color:var(--accent,#b9a8ff)}
.dock-window-list button.alerting .window-state-dot{background:#fbbf24;box-shadow:0 0 8px #fbbf2499}
/* Small pin toggle at the Dock's top-left corner; hidden until the pointer reaches it. */
.dock-shell{position:relative}
.dock-pin-slot{position:absolute;top:3px;left:3px;z-index:5;display:flex;align-items:center;justify-content:center;width:18px;height:18px}
.dock-shell .dock-pin{display:grid;place-items:center;width:18px;height:18px;padding:0;border:0;border-radius:6px;background:transparent;color:#fff;opacity:0;transform:scale(.85);cursor:pointer;transition:opacity .16s ease,transform .16s ease,background .16s ease,color .16s ease}
.dock-shell .dock-pin:hover,.dock-shell .dock-pin:focus-visible{opacity:1;transform:none;background:#ffffff1c}
.dock-shell .dock-pin.active{color:var(--accent)}
.dock-shell .dock-pin.active svg{fill:currentColor}
.dock-shell .dock-pin svg{width:12px;height:12px}
/* Logo can sit at the start, centre or end of the Dock. */
.dock-shell:not(.vertical).logo-center .dock-launcher,.dock-shell:not(.vertical).logo-end .dock-launcher{margin-left:0}
.dock-shell:not(.vertical).logo-end .dock-launcher{margin-right:calc(var(--dock-gap) + 5px - clamp(5px,var(--item-size) * .24,18px))}
 </style>

