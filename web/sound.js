const cues=['click-light','confirm-choice','control-invalid','control-back'];
let context=null,enabled=true,loading=null,blocked=false,playing=null;
const buffers=new Map();
function silence(){if(playing){const source=playing;playing=null;source.stop()}}
export function blockSound(value){blocked=value;if(blocked)silence()}
export function setSound(value){enabled=Boolean(value);if(!enabled)silence()}
async function prepare(){if(!context)context=new AudioContext();if(context.state==='suspended')await context.resume();loading??=Promise.all(cues.map(async id=>{const response=await fetch(new URL('./sounds/'+id+'.wav',import.meta.url));if(!response.ok)throw Error('Sound unavailable');buffers.set(id,await context.decodeAudioData(await response.arrayBuffer()))})).catch(error=>{loading=null;throw error});await loading}
export async function playSound(id,{preview=false}={}){
 if(!cues.includes(id)||blocked||(!enabled&&!preview))return;
 try{await prepare();if(blocked||(!enabled&&!preview)||context.state!=='running')return;const buffer=buffers.get(id);if(!buffer)throw Error('Sound unavailable');silence();const source=context.createBufferSource(),gain=context.createGain();source.buffer=buffer;gain.gain.value=.18;source.connect(gain).connect(context.destination);playing=source;source.onended=()=>{if(playing===source)playing=null;source.disconnect();gain.disconnect()};source.start()}catch(error){if(preview)throw error;console.warn('Interface sound unavailable',error)}
}
