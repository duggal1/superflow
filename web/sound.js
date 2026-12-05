// One bounded audio lane. Classic is the exact requested oscillator envelope.
const files={done:'confirm-choice',needs:'control-invalid'};
const cues=new Set(['classic','select','mech','done','needs']);
let context=null,enabled=false,blocked=false,playing=null,serial=0,priority=0,pendingRank=0;
const buffers=new Map();let volume=1;
export function setVolume(value){volume=Math.max(0,Math.min(100,value))/100;if(volume===0)silence()}
export function blockSound(value){blocked=value;if(blocked)silence()}
export function setSound(value){enabled=Boolean(value);if(!enabled)silence()}
function silence(){serial++;if(playing){playing.stop();playing=null}priority=0;pendingRank=0}
async function prepare(){
 if(!context)context=new AudioContext();
 if(context.state==='suspended')await context.resume();
 return context;
}
export function synth(ctx,id){
 const duration=id==='classic'?.015:id==='select'?.045:.035;
 const buffer=ctx.createBuffer(1,Math.ceil(duration*ctx.sampleRate),ctx.sampleRate),out=buffer.getChannelData(0);
 // Original select/mechanical gestures, not extracted Hey Pierro recipes.
 for(let i=0;i<out.length;i++){
  const t=i/ctx.sampleRate,e=Math.max(0,1-t/duration);
  if(id==='classic')out[i]=Math.sin(2*Math.PI*800*t)*.40*e;
  else if(id==='select')out[i]=(.13*Math.sin(2*Math.PI*980*t)+.07*Math.sin(2*Math.PI*1470*t))*Math.min(1,t/.002)*e*e;
  else out[i]=(.12*Math.sin(2*Math.PI*510*t)+.08*Math.sin(2*Math.PI*1770*t))*Math.min(1,t/.001)*e*e*e;
 }
 return buffer;
}
async function bufferFor(ctx,id){
 if(!buffers.has(id)){
  const task=files[id]?fetch(new URL('./sounds/'+files[id]+'.wav',import.meta.url)).then(r=>{if(!r.ok)throw Error('Sound unavailable');return r.arrayBuffer()}).then(b=>ctx.decodeAudioData(b)):Promise.resolve(synth(ctx,id));
  buffers.set(id,task);task.catch(()=>buffers.delete(id));
 }
 return buffers.get(id);
}
export async function unlockSound(){if(!enabled||blocked)return;try{const ctx=await prepare();await Promise.all([...cues].map(id=>bufferFor(ctx,id)))}catch(e){console.warn('Sound preparation failed',e)}}
export async function playSound(id,{preview=false,hover=false}={}){
 if(!cues.has(id)||blocked||(!enabled&&!preview))return;
 const rank=hover?1:preview?3:id==='needs'?4:id==='done'?3:2;
 if(rank<Math.max(priority,pendingRank))return;
 const request=++serial;pendingRank=rank;
 try{
  const ctx=await prepare(),buffer=await bufferFor(ctx,id);
  if(request!==serial||blocked||(!enabled&&!preview)||ctx.state!=='running'||(playing&&rank<priority))return;
  if(playing)playing.stop();
  const source=ctx.createBufferSource(),gain=ctx.createGain();source.buffer=buffer;gain.gain.value=volume*(hover ? .25 : files[id] ? .65 : 1);source.connect(gain).connect(ctx.destination);playing=source;priority=rank;
  source.onended=()=>{if(playing===source){playing=null;priority=0}source.disconnect();gain.disconnect()};source.start();
 }catch(e){if(preview)throw e;console.warn('Interface sound unavailable',e)}finally{if(request===serial)pendingRank=0}
}
