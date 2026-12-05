// One measured envelope; display refresh never invents voice activity.
export function meter(){
 const canvas=document.createElement('canvas');canvas.className='meter';canvas.setAttribute('aria-label','Microphone level');canvas.setAttribute('role','img');
 const ctx=canvas.getContext('2d'),motion=matchMedia('(prefers-reduced-motion: reduce)');
 let level=0,shown=0,frame=0,disposed=false,w=1,h=1,scale=1,last=0;
 function schedule(){if(!frame&&!disposed&&!document.hidden)frame=requestAnimationFrame(draw)}
 function draw(time){
  frame=0;if(disposed||!canvas.isConnected||!ctx)return;
  const dt=last?Math.min(64,time-last):16.7;last=time;
  shown=motion.matches?level:shown+(level-shown)*(1-Math.exp(-dt/(level>shown?22:72)));
  ctx.clearRect(0,0,w,h);
  const pitch=Math.round(5*scale),pixel=Math.round(3*scale),count=Math.max(1,Math.min(49,Math.floor((w-32*scale)/pitch)));
  const x0=Math.round((w-(count-1)*pitch-pixel)/2);
  for(let i=0;i<count;i++){const envelope=.22+.78*Math.sin(Math.PI*i/Math.max(1,count-1));const n=Math.max(1,Math.min(11,Math.round(shown*56*envelope)));
   ctx.fillStyle=n===1?'#32445d':'#5498ff';
   for(let j=0;j<n;j++)ctx.fillRect(x0+i*pitch,Math.round((h-pixel)/2+(j-(n-1)/2)*pitch),pixel,pixel);
  }
  if(Math.abs(level-shown)>.0002&&!motion.matches)schedule();else last=0
 }
 const resize=new ResizeObserver(entries=>{const rect=entries[0].contentRect;scale=Math.min(devicePixelRatio||1,2);w=Math.max(1,Math.round(rect.width*scale));h=Math.max(1,Math.round(rect.height*scale));canvas.width=w;canvas.height=h;schedule()});resize.observe(canvas);
 const visible=()=>{if(document.hidden){cancelAnimationFrame(frame);frame=0;last=0}else schedule()};document.addEventListener('visibilitychange',visible);
 return {canvas,set(value){const next=Number.isFinite(value)?Math.min(1,Math.max(0,value)):0;if(next!==level){level=next;schedule()}},destroy(){disposed=true;resize.disconnect();cancelAnimationFrame(frame);document.removeEventListener('visibilitychange',visible)}};
}
