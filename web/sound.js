const cues=['click-light','confirm-choice','control-invalid','control-back'];
let context=null,enabled=true,loading=null,blocked=false;
export function blockSound(value){blocked=value}
const buffers=new Map();
export function setSound(value){enabled=Boolean(value)}
async function prepare(){if(!enabled)return;if(!context)context=new AudioContext();if(context.state==='suspended')await context.resume();loading??=Promise.all(cues.map(async id=>{const response=await fetch(new URL('./sounds/'+id+'.wav',import.meta.url));if(!response.ok)throw Error('Sound asset unavailable');buffers.set(id,await context.decodeAudioData(await response.arrayBuffer()))})).catch(error=>{loading=null;console.warn(error)});await loading}
export async function playSound(id){if(!enabled||blocked)return;try{await prepare();const buffer=buffers.get(id);if(!buffer||!enabled||blocked||context.state!=='running')return;const source=context.createBufferSource(),gain=context.createGain();source.buffer=buffer;gain.gain.value=.12;source.connect(gain).connect(context.destination);source.start()}catch(error){console.warn('Interface sound unavailable',error)}}
