// Shared desktop-card alignment: smart guides between every visible card
// (Todo widgets, app groups, monitor, AI, Pomodoro, music, ...).
(function(){
  if(window.xstarCardAlign)return

  const THRESHOLD=8
  const EDGE_MARGIN=8
  const GUIDE_PADDING=8
  // Rounded positions can leave a half-pixel difference on centre alignment.
  const MATCH_EPSILON=0.51
  const EPSILON=1e-9
  const CARD_SELECTOR='#desk .todo-widget[data-widget-card], #desk section[data-card]'
  const STYLE_ID='xstar-card-align-style'

  const clamp=(value,min,max)=>Math.min(Math.max(value,min),Math.max(min,max))
  const anchors=(start,size)=>[start,start+size/2,start+size]
  const axisStart=(rect,axis)=>axis==='x'?rect.x:rect.y
  const axisSize=(rect,axis)=>axis==='x'?rect.w:rect.h
  const crossStart=(rect,axis)=>axis==='x'?rect.y:rect.x
  const crossEnd=(rect,axis)=>axis==='x'?rect.y+rect.h:rect.x+rect.w

  function pickBest(best,next){
    if(!best||next.distance<best.distance-EPSILON)return next
    if(Math.abs(next.distance-best.distance)<=EPSILON&&next.priority<best.priority)return next
    return best
  }

  function closestMoveSnap(start,size,others,axis,threshold){
    const own=anchors(start,size)
    let best=null
    for(const other of others){
      const target=anchors(axisStart(other,axis),axisSize(other,axis))
      for(let ownIndex=0;ownIndex<own.length;ownIndex++){
        for(let targetIndex=0;targetIndex<target.length;targetIndex++){
          const delta=target[targetIndex]-own[ownIndex]
          const distance=Math.abs(delta)
          if(distance>threshold+EPSILON)continue
          // When two candidates are equally close, prefer card edges over centres.
          const priority=(ownIndex===1?1:0)+(targetIndex===1?1:0)
          best=pickBest(best,{delta,anchorIndex:ownIndex,distance,priority})
        }
      }
    }
    return best
  }

  function closestResizeSnap(start,size,others,axis,threshold){
    const own=anchors(start,size)
    let best=null
    for(const other of others){
      const target=anchors(axisStart(other,axis),axisSize(other,axis))
      for(let ownIndex=1;ownIndex<own.length;ownIndex++){
        // The trailing edge follows the pointer 1:1; the centre moves half as fast.
        const factor=ownIndex===1?0.5:1
        for(let targetIndex=0;targetIndex<target.length;targetIndex++){
          const delta=(target[targetIndex]-own[ownIndex])/factor
          const distance=Math.abs(delta)
          if(distance>threshold+EPSILON)continue
          best=pickBest(best,{delta,anchorIndex:ownIndex,distance,priority:ownIndex===1?1:0})
        }
      }
    }
    return best
  }

  function guideAlongAxis(rect,others,axis,snap,viewport){
    const position=anchors(axisStart(rect,axis),axisSize(rect,axis))[snap.anchorIndex]
    const matched=others.filter(other=>anchors(axisStart(other,axis),axisSize(other,axis)).some(anchor=>Math.abs(anchor-position)<=MATCH_EPSILON))
    if(!matched.length)return null
    const limit=axis==='x'?viewport.height:viewport.width
    let from=crossStart(rect,axis),to=crossEnd(rect,axis)
    for(const other of matched){
      from=Math.min(from,crossStart(other,axis))
      to=Math.max(to,crossEnd(other,axis))
    }
    return {axis,position,from:clamp(Math.round(from-GUIDE_PADDING),0,limit),to:clamp(Math.round(to+GUIDE_PADDING),0,limit)}
  }

  function collectGuides(rect,others,viewport,snapX,snapY){
    const guides=[]
    if(snapX){
      const guide=guideAlongAxis(rect,others,'x',snapX,viewport)
      if(guide)guides.push(guide)
    }
    if(snapY){
      const guide=guideAlongAxis(rect,others,'y',snapY,viewport)
      if(guide)guides.push(guide)
    }
    return guides
  }

  function snapMovedCard(raw,others,viewport,options={}){
    const threshold=options.threshold??THRESHOLD
    const margin=options.margin??EDGE_MARGIN
    const w=Math.round(raw.w),h=Math.round(raw.h)
    const maxX=Math.max(margin,viewport.width-w-margin)
    const maxY=Math.max(margin,viewport.height-h-margin)
    const x=clamp(Math.round(raw.x),margin,maxX)
    const y=clamp(Math.round(raw.y),margin,maxY)
    const snapX=closestMoveSnap(x,w,others,'x',threshold)
    const snapY=closestMoveSnap(y,h,others,'y',threshold)
    const rect={
      x:clamp(snapX===null?x:Math.round(x+snapX.delta),margin,maxX),
      y:clamp(snapY===null?y:Math.round(y+snapY.delta),margin,maxY),
      w,h,
    }
    return {rect,guides:collectGuides(rect,others,viewport,snapX,snapY)}
  }

  function snapResizedCard(raw,others,viewport,min,options={}){
    const threshold=options.threshold??THRESHOLD
    const margin=options.margin??EDGE_MARGIN
    const x=Math.round(raw.x),y=Math.round(raw.y)
    const maxW=Math.max(min.w,viewport.width-x-margin)
    const maxH=Math.max(min.h,viewport.height-y-margin)
    let w=clamp(Math.round(raw.w),min.w,maxW)
    let h=clamp(Math.round(raw.h),min.h,maxH)
    const snapX=closestResizeSnap(x,w,others,'x',threshold)
    const snapY=closestResizeSnap(y,h,others,'y',threshold)
    if(snapX)w=clamp(Math.round(w+snapX.delta),min.w,maxW)
    if(snapY)h=clamp(Math.round(h+snapY.delta),min.h,maxH)
    const rect={x,y,w,h}
    return {rect,guides:collectGuides(rect,others,viewport,snapX,snapY)}
  }

  function visibleCards(active){
    const cards=[]
    document.querySelectorAll(CARD_SELECTOR).forEach(el=>{
      if(el===active)return
      const rect=el.getBoundingClientRect()
      if(rect.width<1||rect.height<1)return
      const style=getComputedStyle(el)
      if(style.visibility==='hidden'||style.display==='none')return
      cards.push({x:rect.left,y:rect.top,w:rect.width,h:rect.height})
    })
    return cards
  }

  function ensureStyle(){
    if(document.getElementById(STYLE_ID))return
    const style=document.createElement('style')
    style.id=STYLE_ID
    style.textContent=`
.xstar-align-layer{position:fixed;inset:0;z-index:60;overflow:hidden;pointer-events:none}
.xstar-align-guide{position:absolute;display:block;pointer-events:none;border-radius:999px;background:color-mix(in srgb,var(--accent,#818cf8) 72%,white);box-shadow:0 0 0 1px color-mix(in srgb,var(--accent,#818cf8) 26%,transparent),0 0 12px color-mix(in srgb,var(--accent,#818cf8) 62%,transparent);animation:xstar-align-in .12s ease-out}
.xstar-align-guide[hidden]{display:none}
.xstar-align-guide::before,.xstar-align-guide::after{content:'';position:absolute;width:5px;height:5px;border-radius:50%;background:inherit}
.xstar-align-guide.is-x{width:1px;transform:translateX(-.5px)}
.xstar-align-guide.is-x::before{left:-2px;top:-2px}
.xstar-align-guide.is-x::after{left:-2px;bottom:-2px}
.xstar-align-guide.is-y{height:1px;transform:translateY(-.5px)}
.xstar-align-guide.is-y::before{left:-2px;top:-2px}
.xstar-align-guide.is-y::after{right:-2px;top:-2px}
@keyframes xstar-align-in{from{opacity:0}to{opacity:1}}`
    document.head.appendChild(style)
  }

  let layer=null,xLine=null,yLine=null,activeCard=null

  function ensureLayer(){
    if(layer&&layer.isConnected)return layer
    ensureStyle()
    layer=document.createElement('div')
    layer.className='xstar-align-layer'
    layer.setAttribute('aria-hidden','true')
    for(const axis of ['x','y']){
      const line=document.createElement('span')
      line.className=`xstar-align-guide is-${axis}`
      line.hidden=true
      layer.appendChild(line)
      if(axis==='x')xLine=line
      else yLine=line
    }
    document.body.appendChild(layer)
    return layer
  }

  function paint(line,guide){
    if(!guide){
      line.hidden=true
      return
    }
    const length=Math.max(0,guide.to-guide.from)
    line.hidden=false
    line.style.left=guide.axis==='x'?guide.position+'px':guide.from+'px'
    line.style.top=guide.axis==='x'?guide.from+'px':guide.position+'px'
    line.style.width=guide.axis==='x'?'':length+'px'
    line.style.height=guide.axis==='x'?length+'px':''
  }

  function render(guides){
    if(!guides.length){
      clearGuides()
      return
    }
    ensureLayer()
    paint(xLine,guides.find(guide=>guide.axis==='x'))
    paint(yLine,guides.find(guide=>guide.axis==='y'))
  }

  function clearGuides(){
    if(layer){layer.remove();layer=null;xLine=null;yLine=null}
  }

  function begin(el){
    activeCard=el||null
    clearGuides()
  }

  function end(el){
    if(el&&activeCard&&el!==activeCard)return
    activeCard=null
    clearGuides()
  }

  function move(el,raw,options){
    const active=el||activeCard
    const viewport={width:innerWidth,height:innerHeight}
    const result=snapMovedCard(raw,visibleCards(active),viewport,options)
    render(result.guides)
    return result
  }

  function resize(el,raw,min,options){
    const active=el||activeCard
    const viewport={width:innerWidth,height:innerHeight}
    const result=snapResizedCard(raw,visibleCards(active),viewport,min,options)
    render(result.guides)
    return result
  }

  window.xstarCardAlign={begin,end,move,resize,snapMovedCard,snapResizedCard}
})()
