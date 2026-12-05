// Draw a pixel meter from measured RMS. No clock-driven fake speech.
export function meter(){
 const canvas=document.createElement('canvas');canvas.className='meter';canvas.setAttribute('aria-label','Microphone level');canvas.setAttribute('role','img');
 let level=0,shown=0,frame=0,disposed=false;
 const motion=matchMedia('(prefers-reduced-motion: reduce)');
 function draw(){
  frame=0;if(disposed||!canvas.isConnected)return;
  const scale=Math.min(devicePixelRatio||1,2),w=Math.max(1,Math.round(canvas.clientWidth*scale)),h=Math.max(1,Math.round(canvas.clientHeight*scale));
  if(canvas.width!==w||canvas.height!==h){canvas.width=w;canvas.height=h}
  const ctx=canvas.getContext('2d');ctx.clearRect(0,0,w,h);
  shown=motion.matches?level:shown+(level-shown)*(level>shown?.68:.23);
  const pitch=Math.round(5*scale),pixel=Math.round(3*scale),count=Math.max(13,Math.min(49,Math.floor((w-32*scale)/pitch)));
  const x0=Math.round((w-(count-1)*pitch-pixel)/2);
  for(let i=0;i<count;i++){const envelope=.22+.78*Math.sin(Math.PI*i/(count-1));const n=Math.max(1,Math.min(11,Math.round(shown*56*envelope)));
   ctx.fillStyle=n===1?'#32445d':'#5498ff';
   for(let j=0;j<n;j++)ctx.fillRect(x0+i*pitch,Math.round((h-pixel)/2+(j-(n-1)/2)*pitch),pixel,pixel);
  }
  if(Math.abs(level-shown)>.0002&&!motion.matches)frame=requestAnimationFrame(draw)
 }
 const resize=new ResizeObserver(()=>{if(!frame)frame=requestAnimationFrame(draw)});resize.observe(canvas);
 return {canvas,set(value){level=Number.isFinite(value)?Math.min(1,Math.max(0,value)):0;if(!frame)frame=requestAnimationFrame(draw)},destroy(){disposed=true;resize.disconnect();cancelAnimationFrame(frame)}};
}
