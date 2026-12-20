// Common vocabulary for the preview and the native Vue desktop's theme studio.
const $=q=>document.querySelector(q), icon=n=>`<i data-lucide="${n}"></i>`, btn=(action,text,title='',cls='')=>`<button class="${cls}" data-action="${action}" ${title?`title="${title}" aria-label="${title}"`:''}>${text}</button>`
const themes=['暮光紫','冰川蓝','松石绿','琥珀金','月光灰'], colors=['#baabff','#85d9ff','#85f6c4','#ffc181','#e4e9fa'],filters=['none','hue-rotate(-46deg)','hue-rotate(-99deg)','hue-rotate(134deg) saturate(.8)','grayscale(.95)'],layouts=['双翼','镜像','聚焦'],styles=['流光玻璃','深空终端','云雾白瓷']
const logoVariants={
  star:`<svg class="logo" viewBox="0 0 40 40" role="img" aria-label="XStar"><path fill="currentColor" d="M20 1 24.6 14.3 39 11l-10.5 9L39 29l-14.4-3.3L20 39l-4.6-13.3L1 29l10.5-9L1 11l14.4 3.3L20 1Z"/><path fill="#171635" d="m20 7 2.8 10.2L33 15l-7.8 6.7L33 25l-10.2-2.2L20 33l-2.8-10.2L7 25l7.8-6.7L7 15l10.2 2.2L20 7Z"/></svg>`,
  orbit:`<svg class="logo" viewBox="0 0 40 40" role="img" aria-label="XStar"><circle cx="20" cy="20" r="15" fill="none" stroke="currentColor" stroke-width="5"/><path fill="#171635" d="M4 14 36 26 31 32 9 8Z"/><circle cx="20" cy="20" r="4" fill="currentColor"/></svg>`,
  prism:`<svg class="logo" viewBox="0 0 40 40" role="img" aria-label="XStar"><path fill="currentColor" d="m20 1 17 9.5v19L20 39 3 29.5v-19L20 1Z"/><path fill="#171635" d="m20 7 10.5 6v14L20 33 9.5 27V13L20 7Zm0 6-5 2.8v8.4l5 2.8 5-2.8v-8.4L20 13Z"/></svg>`,
  comet:`<svg class="logo" viewBox="0 0 40 40" role="img" aria-label="XStar"><path fill="currentColor" d="M7 31C7 16 15 7 31 7c-5 5-8 10-8 16 0 3 1 6 3 10-5-2-9-2-13 0-2-1-4-1-6-2Z"/><path fill="#171635" d="M14 28c2-8 7-14 15-17-6 6-9 11-8 17-2-1-4-1-7 0Z"/><circle cx="30" cy="10" r="3" fill="currentColor"/></svg>`
}
logoVariants.dawn=`<svg class="logo" viewBox="0 0 100 100" role="img" aria-label="XStar"><circle cx="50" cy="50" r="16" fill="currentColor"/><circle cx="50" cy="50" r="34" fill="none" stroke="currentColor" stroke-width="6"/><path d="M50 7v17M50 76v17M7 50h17M76 50h17M20 20l12 12M68 68l12 12M80 20 68 32M32 68 20 80" stroke="currentColor" stroke-width="6" stroke-linecap="round"/><circle cx="50" cy="50" r="7" fill="#171426"/></svg>`
const logo=logoVariants.dawn
globalThis.logoVariants=logoVariants
const dlg=$('dialog'),esc=v=>v.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('"','&quot;')
let draft,timer
function toast(text){$('output').textContent=text;clearTimeout(timer);timer=setTimeout(()=>$('output').textContent='',2600)}
function modal(title,content){dlg.innerHTML=`<h2>${title}${btn('close',icon('x'),'关闭')}</h2>${content}`;if(!dlg.open)dlg.showModal();lucide.createIcons({root:dlg})}
