import { mountArt } from './art.js';
const invoke=window.__TAURI__?.core?.invoke;
const content=document.querySelector('#content'), next=document.querySelector('#next'), back=document.querySelector('#back'), status=document.querySelector('#status'), progress=document.querySelector('#progress');
const permissions=[['microphone','Microphone','Capture your voice'],['accessibility','Accessibility','Insert your words'],['inputMonitoring','Input monitoring','Listen for your shortcut']];
let step=0,busy=false,states={},generation=0,watchTimer;
const art=mountArt(document.querySelector('#art'));
function say(message=''){status.textContent=message}
function stopWatch(){if(watchTimer!==undefined){clearTimeout(watchTimer);watchTimer=undefined}}
function watchPermission(key){stopWatch();const until=Date.now()+120000;const tick=async()=>{watchTimer=undefined;if(step!==1||Date.now()>until||document.hidden)return;await refresh();if(step===1&&states[key]!=='granted'&&Date.now()<until)watchTimer=setTimeout(tick,750)};watchTimer=setTimeout(tick,750)}
function ready(){return permissions.every(([key])=>states[key]==='granted')}
function element(tag,text,cls){const el=document.createElement(tag);el.textContent=text;if(cls)el.className=cls;return el}
function render(animate=false){
 document.querySelector('#step').textContent=(step+1)+' / 6';
 progress.replaceChildren(...Array.from({length:6},(_,i)=>element('span','',i<step?'complete':i===step?'current':'')));
 back.hidden=step===0;back.disabled=busy;next.disabled=busy||(step===1&&!ready())||step===2;
 next.textContent=step===0?'Get started':step===1?'Continue':'Engine not available';
 content.replaceChildren();
 const heading=element('h1',step===0?'Speak. It types.':step===1?'Make it yours.':'Your local engine.');heading.id='heading';heading.tabIndex=-1;content.append(heading);
 if(step===0)content.append(element('p','Your voice, precisely in words.','intro'));
 if(step===1){
  const rows=element('div','','rows');
  for(const [key,label,detail] of permissions){
   const row=element('div','','permission'),copy=element('div',label);copy.append(element('small',detail));row.append(copy);
   if(states[key]==='granted')row.append(element('span','Granted','granted'));else{
    const button=element('button',states[key]==='denied'?'Settings':states[key]==='unknown'?'Check':'Grant','secondary');
    button.disabled=busy||!invoke;button.addEventListener('click',()=>request(key));row.append(button);
   }rows.append(row);
  }content.append(rows);
 }if(step===2)content.append(element('p','Model installation and practice require the dictation runtime. Setup is not complete.','intro'));
 if(animate){content.classList.remove('enter');requestAnimationFrame(()=>content.classList.add('enter'));heading.focus({preventScroll:true});art.setScene(step)}
}
async function refresh(){
 if(!invoke){say('Native permissions require the macOS app.');return}
 const token=++generation;try{const result=await invoke('permission_status');if(token!==generation)return;const changed=permissions.some(([key])=>states[key]!==result[key]);states=result;if(changed)render();if(ready()&&!busy)say('')}catch(error){if(token===generation)say('Could not check permissions. '+(error?.message||String(error)))}
}
async function request(key){
 if(busy||!invoke)return;busy=true;render();say('Waiting for macOS…');
 let failure='';try{await invoke('request_permission',{permission:key,settings:states[key]==='denied'});}catch(error){failure='Permission request failed: '+(error?.message||String(error))}
 finally{busy=false;await refresh();render();if(failure)say(failure);else if(states[key]!=='granted'){say('Allow access in System Settings, then return.');watchPermission(key)}}
}
next.addEventListener('click',async()=>{if(busy||step>=2||(step===1&&!ready()))return;stopWatch();step++;say('');render(true);if(step===1)await refresh()});
back.addEventListener('click',()=>{if(busy||step===0)return;stopWatch();step--;say('');render(true);if(step===1)void refresh()});
window.addEventListener('focus',()=>{if(step===1&&!busy)void refresh()});document.addEventListener('visibilitychange',()=>{if(!document.hidden&&step===1&&!busy)void refresh()});
render();
