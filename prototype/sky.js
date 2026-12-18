// Seeded panorama. Draw once, then recolour with the selected palette.
function panorama(){
 const c=document.querySelector('canvas'),w=c.width=2400,h=c.height=1500,g=c.getContext('2d');let seed=5432
 const r=()=> (seed=seed*16807%2147483647)/2147483647
 function grad(stops){let f=g.createLinearGradient(0,0,0,h);stops.forEach(([t,col])=>f.addColorStop(t,col));g.fillStyle=f;g.fillRect(0,0,w,h)}
 grad([[0,'#101431'],[.2,'#333467'],[.4,'#805fa6'],[.52,'#e68eae'],[.61,'#ffbf95'],[.64,'#ea91ae'],[.74,'#764d93'],[1,'#181936']])
 function glow(x,y,size,color){let a=g.createRadialGradient(x,y,0,x,y,size);a.addColorStop(0,color);a.addColorStop(1,'transparent');g.fillStyle=a;g.fillRect(x-size,y-size,size*2,size*2)}
 for(let i=0;i<390;i++) {let x=r()*w;glow(x,700-x*.27+(r()-.5)*430,20+r()*210,'#987aff08')}
 for(let i=0;i<2900;i++){let x=r()*w,y=r()*810,s=r()**6*1.8+.35;g.fillStyle=`rgba(245,235,255,${r()*(1-y/850)})`;g.fillRect(x,y,s,s);if(s>2.12)glow(x,y,10,'#efdcff80')}
 for(let [x,y,l] of [[820,265,215],[1530,435,360],[1450,165,120],[370,470,160]]){let a=g.createLinearGradient(x,y,x+l,y-l*.46);a.addColorStop(0,'#fff');a.addColorStop(1,'#ffffff00');g.fillStyle=a;g.beginPath();g.moveTo(x,y);g.lineTo(x+l,y-l*.46);g.lineTo(x,y+2);g.fill();glow(x,y,11,'#ffffff80')}
 glow(1210,885,590,'#ffb175ee');glow(1210,885,230,'#ffdb95');g.fillStyle='#fff4ce';g.beginPath();g.arc(1210,883,66,0,7);g.fill()
 for(let i=0;i<2800;i++){let t=r(),x=1210+(r()-.5)*(140+t*640);g.fillStyle=`rgba(255,220,166,${r()*(1-t)*.65})`;g.fillRect(x,932+t*420,r()*65,1+r()*3)}
 for(let i=0;i<20000;i++){g.fillStyle=i%2?'#16103d16':'#ffd4ff13';g.fillRect(r()*w,930+r()*570,r()*33,r()*2)}
 const colors=['#ab668a','#845480','#624577','#443565','#2d2752','#1c1b3b','#10132a']
 colors.forEach((col,k)=>{
 let arr=[0];for(let n=0;n<12;n++){let b=[];arr.push(0);for(let i=0;i<2**n;i++) b.push(arr[i],(arr[i]+arr[i+1])/2+(r()-.5)*270*.61**n);arr=b}
 let base=942+k*k*9
 for(let x=0;x<w;x++){
 let d=Math.abs(x/w-.51)*2,y=906+k*46-(280+k*11)*d+arr[Math.floor(x*4096/w)]+Math.sin(x/98+k*2)*29
 if(y>=base)continue
 g.fillStyle=col;g.fillRect(x,y,1,base-y+1)
 if(k>=3&&r()<.38){let s=(r()**3+.1)*(k-2)**2*6;for(let j=0;j<s;j+=1){let f=j*.15*r();g.fillRect(x-f,y-s+j,f*2+1,2)}}
 }} )
 for(let y=942;y<1450;y++){let shift=(r()-.5)*(y-930)*.23;g.globalAlpha=.78;g.drawImage(c,0,1883-y,w,1,shift,y,w,1)}g.globalAlpha=1
 // Pine silhouettes on the nearest shore
 g.fillStyle='#0a0e21';for(let x=0;x<w;x++)g.fillRect(x,1550-395*Math.abs(x/w-.5)**3*8,1,500)
 for(let i=0;i<620;i++){let x=r()*w,d=Math.abs(x/w-.5)*2,y=1550-395*d**3,s=d**5*(75+r()**4*320);g.fillStyle='#0a0e21';g.fillRect(x,y-s,3,s+300);for(let j=0;j<s;j+=2){let f=j*(.055+r()*.13);g.fillRect(x-f,y-s+j,2*f,4)}}
}
panorama()
