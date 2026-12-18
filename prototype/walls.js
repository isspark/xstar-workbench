// Local wallpaper originals and small gallery proofs. No network assets.
const wallNames=['日落星湖','极夜冰原','霓虹海岸','丝绸沙丘','引力边界','潮汐曲面']
const walls=[document.querySelector('canvas')],proofs=[]
function artwork(id){
 const c=document.createElement('canvas'),g=c.getContext('2d');c.width=1920;c.height=1200
 let seed=id*351;const rand=()=> (seed=seed*16807%2147483647)/2147483647
 const gradient=(stops,y=0,end=1200)=>{let a=g.createLinearGradient(0,y,0,end);stops.forEach((v,i)=>a.addColorStop(i/(stops.length-1),v));return a}
 const rect=(color,x=0,y=0,w=1920,h=1200)=>{g.fillStyle=color;g.fillRect(x,y,w,h)}
 function disc(x,y,r,fill){g.beginPath();g.arc(x,y,r,0,7);g.fillStyle=fill;g.fill()}
 function bloom(x,y,r,color){let a=g.createRadialGradient(x,y,0,x,y,r);a.addColorStop(0,color);a.addColorStop(1,color.slice(0,7)+'00');disc(x,y,r,a)}
 function stars(){for(let i=0;i<2500;i++)rect('#ffffff'+(20+Math.floor(rand()*170)).toString(16),rand()*1920,rand()*1100,rand()*2,1.5)}
 if(id===1){
  rect(gradient(['#031328','#06416a','#48adb4','#111e40']));stars()
  g.globalCompositeOperation='screen'
  for(let x=0;x<1920;x++){
   let y=470+90*Math.sin(x/300)+65*Math.cos(x/128)-x*.07
   g.globalAlpha=rand()*.18+.34+.2*Math.sin(x/47)
   rect(gradient(['#406de000','#03ffbd60','#65ffe6','#1af6cc00'],y-460,y+55),x,0,1,900)
  }
  g.globalAlpha=1;g.globalCompositeOperation='source-over'
  for(let n=0;n<6;n++)for(let x=0;x<1920;x++){
   let y=720+n*72-160*Math.abs(x/960-1)+Math.sin(x/120+n)*55+Math.sin(x/39+n)*19+Math.sin(x/9)*3+rand()*4
   rect(['#40788c','#205475','#13355a','#102846','#0b1e36','#071527'][n],x,y,1,850)
  }
 }else if(id===2){
  rect(gradient(['#130b33','#471855','#e6398e','#141039','#0d0928']));stars();bloom(960,650,550,'#ff306a')
  disc(960,620,212,gradient(['#ffe87b','#ff634f','#ff00a6'],420,820))
  for(let i=0;i<14;i++)rect('#bd2462',740,588+i*17,440,i*.86)
  for(let side=0;side<2;side++)for(let x=0;x<865;x+=34){let height=rand()*(600-x*.69)+35,X=side?1880-x:x
   rect('#170e30',X,800-height,42,height);rect('#f449bd',X+(side?0:40),800-height,2,height)
   for(let y=810-height;y<800;y+=9)if(rand()>.4)rect(rand()>.5?'#ff66cb':'#4773da',X+8,y,rand()*26,2)
  }
  rect(gradient(['#621c72','#090623','#110933'],800),0,800);g.strokeStyle='#d936ca99';g.lineWidth=2
  for(let i=-30;i<=30;i++){g.beginPath();g.moveTo(960+i*33,800);g.lineTo(960+i*145,1200);g.stroke()}
  for(let i=0;i<17;i++)rect('#fc69df70',0,800+1.7*i*i,1920,2)
 }else if(id===3){
  rect(gradient(['#482a4a','#fb9563','#ffdb9d','#5d172a']));disc(995,587,97,'#fff5dc');bloom(995,587,250,'#ffefa485')
  for(let n=0;n<7;n++)for(let x=0;x<1920;x++){
   let y=635+90*n+Math.sin(x/320+n*1.7)*65+Math.sin(x/146+n)*28
   rect(gradient([`hsl(${33-n*3} 88% ${81-n*8}%)`,`hsl(358 57% ${42-n*5}%)`],y,y+110+n*8),x,y,1,900)
  }
 }else if(id===4){
  rect('#050814');bloom(970,970,1060,'#224d8c');stars();bloom(1100,560,360,'#ffeecf8c')
  g.shadowColor='#90c8ff';g.shadowBlur=60;disc(960,1270,710,'#cfedff');g.shadowBlur=0
  disc(960,1280,714,gradient(['#3e86cd','#14386a','#090e24','#030614'],564,1070));bloom(1090,566,180,'#defbffbd')
  disc(1160,409,36,'#a1c4eb');disc(1166,404,37,'#101b35')
 }else{
  rect(gradient(['#0d1839','#0e6177','#142249']))
  for(let j=0;j<5;j++)for(let i=0;i<350;i++){
   let offset=i*1.65+j*150;g.beginPath();g.moveTo(0,500+offset);g.bezierCurveTo(550,-800+offset,1250,1550-offset*.25,1920,100+offset*.77)
   g.strokeStyle=`hsla(${155+i/6+j*12},90%,${78-i*.17}%,${i%6===0?.65:.19})`;g.stroke()
  }
 }
 return c
}
function getWall(id){return walls[id]??=artwork(id)}
function proof(id){
 if(!proofs[id]){let c=document.createElement('canvas');c.width=320;c.height=200;c.getContext('2d').drawImage(getWall(id),0,0,320,200);proofs[id]=c.toDataURL('image/jpeg',.88)}
 return proofs[id]
}
