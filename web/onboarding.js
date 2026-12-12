import {mountDownloadExperience} from './download.js';
import {mountShader} from './shader.js';
import {playSound,setSound,blockSound,unlockSound,setVolume} from './sound.js';
import {meter} from './waveform.js';
import {pixelIcon} from './icons.js';
import {scrubber,picker} from './controls.js';
const native=window.__TAURI__;
const invoke=native?.core?.invoke;
const $=id=>document.getElementById(id);
const shell=document.querySelector('.shell'),content=$('content'),next=$('next'),back=$('back'),status=$('status'),progress=$('progress'),workspace=$('workspace');
const permissions=[['microphone','Microphone'],['accessibility','Accessibility'],['inputMonitoring','Input monitoring']];
const titles=['Speak.\nIt types.','Permissions','Local models','Your shortcut','Try dictation','Ready to flow.'];
let settingsTab='General';
let pendingPermission=null,watchKey=null,permissionNotice='';
let hoverCue='classic';try{if(localStorage.getItem('superflow.hoverCue')==='mech')hoverCue='mech'}catch{}
let lastHover=-Infinity;
let soundVolume=100,volumeSaved=100,volumeWriting=false,volumeWanted=null;
let soundEnabled=true,shortcutPassed=false,shortcutArmed=false;
let step=0,busy=false,states={},generation=0,view='setup',page='Dashboard',runtime={phase:'idle',engine:'missing',error:'',level:0,bytes:0,total:0,model:''},practicePassed=false,activeMeter=null,downloadExperience=null,watchTimer,toastTimer,historyGeneration=0,historyOffset=0,historyQuery='',historyRows=[],historySelectedId=null,toastAnimation=null;
let identityShader=null,workspaceShader=null;
const active=()=>['starting','recording'].includes(runtime.phase);
const processing=()=>['processing','normalizing','inserting'].includes(runtime.phase);
const ready=()=>permissions.every(([key])=>states[key]==='granted');
const formatError=e=>e?.message||String(e);
function el(tag,text='',cls=''){const n=document.createElement(tag);n.textContent=text;if(cls)n.className=cls;return n}
function btn(text,action,cls='secondary'){const n=el('button',text,cls);n.type='button';n.addEventListener('click',action);return n}
function say(message=''){status.textContent=message}
function toast(message,critical=false,glyph=critical?'attention':'complete'){clearTimeout(toastTimer);const node=$('toast');node.replaceChildren(pixelIcon(glyph),document.createTextNode(message));node.dataset.tone=critical?'critical':'normal';node.hidden=false;toastAnimation?.cancel();if(!matchMedia('(prefers-reduced-motion: reduce)').matches){toastAnimation=node.animate([{opacity:0,transform:'translate(-50%,8px) scale(.97)'},{opacity:1,transform:'translate(-50%,0) scale(1)'}],{duration:320,easing:'cubic-bezier(.19,1,.22,1)'})}if(critical)void playSound('needs');toastTimer=setTimeout(()=>node.hidden=true,critical?6000:4000)}
function resetMeter(){activeMeter?.destroy();activeMeter=null}
function appendMeter(parent){resetMeter();activeMeter=meter();parent.append(activeMeter.canvas);activeMeter.set(runtime.level)}
async function call(name,args={}){if(!invoke)throw Error('Open the macOS application to use the local engine.');return invoke(name,args)}
function permissionRows(){
 const rows=el('div','','rows permission-list');
 const labels={granted:'Granted',restricted:'Restricted',inconsistent:'Check settings',denied:'Settings',notGranted:'Settings',notDetermined:'Grant',unknown:'Check settings'};
 for(const [key,label] of permissions){
  const current=states[key]||'unknown';
  const row=el('div','','permission permission-row'),copy=el('div',label,'row-label');
  row.dataset.permission=key;row.dataset.state=current;copy.prepend(pixelIcon(key));row.append(copy);
  if(current==='granted'||current==='restricted'){const badge=el('span',labels[current],'permission-status');row.append(badge)}
  else {const n=btn(pendingPermission===key?'Waiting…':labels[current],()=>request(key),'permission-action');n.disabled=busy||Boolean(pendingPermission)||!invoke;n.setAttribute('aria-label',labels[current]+' '+label);row.append(n)}
  rows.append(row)
 }
 if(permissionNotice){const notice=el('p',permissionNotice,'status-line');notice.setAttribute('role','status');rows.append(notice)}
 return rows
}
function updatePermissionsUI(){
 if(view==='setup'&&step===1){renderSetup();return}
 if(view==='workspace'&&page==='Settings'&&settingsTab==='General'){const existing=document.querySelector('.settings-group .permission-list');if(existing)existing.replaceWith(permissionRows())}
}
function renderSetup(animate=false){
 resetMeter();
 if(downloadExperience){downloadExperience.destroy();downloadExperience=null}
 progress.replaceChildren(...Array.from({length:6},(_,i)=>el('span','',i<step?'complete':i===step?'current':'')));
 back.hidden=step===0;back.disabled=busy||active()||processing();next.classList.toggle('model-download-action',step===2);content.replaceChildren();
 const h=el('h1',titles[step]);h.id='heading';h.tabIndex=-1;content.append(h);
 next.disabled=busy;
 if(step===0){content.append(el('p','Private dictation, processed on this Mac.','setup-subtitle'));next.textContent='Get started'}
 if(step===1){content.append(el('p','Allow the access dictation needs.','setup-subtitle'),permissionRows());next.textContent='Continue';next.disabled=busy||!ready()}
 if(step===2){
  content.append(el('p','Private models. Verified before use.','setup-subtitle'));
  const stage=el('div','','download-mount');content.append(stage);
  downloadExperience=mountDownloadExperience(stage);downloadExperience.update(runtime);
  next.textContent=runtime.engine==='ready'?'Continue':runtime.engine==='preparing'?'Preparing…':runtime.engine==='failed'?'Try again':'Download models';
  next.disabled=busy||runtime.engine==='preparing'||!invoke
 }
 if(step===3){
  content.append(el('p','Use one shortcut from any app.','setup-subtitle'),el('div','⌃  ⌥  Space','key'));
  const note=el('p',shortcutPassed?'Verified':shortcutArmed?'Waiting…':'','status-line');content.append(note);
  next.textContent=shortcutPassed?'Continue':shortcutArmed?'Try shortcut again':'Test shortcut';next.disabled=busy||!invoke
 }
 if(step===4){
  content.append(el('p','One short recording confirms the setup.','setup-subtitle'));
  appendMeter(content);
  const output=el('div',runtime.final_text||runtime.partial||'','practice-output');output.id='practice-output';output.setAttribute('aria-live','polite');content.append(output);
  next.textContent=active()?'Stop recording':processing()?'Cleaning…':practicePassed?'Continue':'Start recording';
  next.disabled=busy||processing()||!invoke||runtime.engine!=='ready'
 }
 if(step===5){content.append(el('p','Your shortcut is ready. Dictation stays on this Mac.','setup-subtitle'),el('div','⌃  ⌥  Space','key'));next.textContent='Open Superflow';next.disabled=busy||!practicePassed||runtime.engine!=='ready'||!shortcutPassed}
 if(animate){content.classList.remove('enter');requestAnimationFrame(()=>content.classList.add('enter'));h.focus({preventScroll:true})}
}
function updateTransfer(){
 downloadExperience?.update(runtime);
}
async function refresh(){
 if(!invoke){say('Native permissions require the macOS app.');return}
 const token=++generation;
 try{
  const result=await call('permission_status');if(token!==generation)return;
  const wasReady=ready(),wasPending=Boolean(pendingPermission),changed=permissions.some(([key])=>states[key]!==result[key]);states=result;
  if(pendingPermission&&states[pendingPermission]==='granted')pendingPermission=null;
  if(watchKey&&states[watchKey]==='granted'){watchKey=null;clearTimeout(watchTimer);permissionNotice=''}
  if(Object.values(states).includes('inconsistent'))permissionNotice='macOS reports conflicting access states. Check Settings; relaunch if needed.';
  else if(Object.values(states).includes('restricted'))permissionNotice='Microphone access is restricted by macOS.';
  else if(watchKey)permissionNotice=`Enable ${permissions.find(([key])=>key===watchKey)?.[1]||'access'} in System Settings, then return.`;
  else if(!pendingPermission)permissionNotice='';
  if(changed||wasPending)updatePermissionsUI();
  if(ready()&&!busy)say('');
  if(view==='workspace'&&!wasReady&&ready()&&runtime.phase!=='recording'&&runtime.phase!=='starting'){
   try{await call('repair_shortcut')}catch(e){toast(formatError(e),true)}
  }
 }catch(e){if(token===generation){say(formatError(e));if(view==='workspace')toast(formatError(e),true)}}
}
function stopWatch(){clearTimeout(watchTimer);pendingPermission=null;watchKey=null;permissionNotice=''}
function watchPermission(key){
 clearTimeout(watchTimer);watchKey=key;const until=Date.now()+120000;
 const tick=async()=>{if(watchKey!==key)return;if(Date.now()>=until){watchKey=null;permissionNotice='Access not granted. Open Settings to try again.';updatePermissionsUI();return}if(!document.hidden)await refresh();if(watchKey===key)watchTimer=setTimeout(tick,750)};
 watchTimer=setTimeout(tick,750)
}
async function request(key){
 if(busy||pendingPermission||!invoke)return;
 busy=true;pendingPermission=key;permissionNotice='';updatePermissionsUI();
 try{
  await call('request_permission',{permission:key,settings:states[key]!=='notDetermined'});
  await refresh();
  if(states[key]!=='granted'){pendingPermission=null;permissionNotice=`Enable ${permissions.find(([permission])=>permission===key)?.[1]||'access'} in System Settings, then return.`;watchPermission(key)}
 }catch(e){pendingPermission=null;permissionNotice=formatError(e);toast(formatError(e),true)}
 finally{busy=false;updatePermissionsUI()}
}
async function record(){
 try{if(active())await call('end_dictation');else if(!processing()){practicePassed=false;await call('begin_dictation',{practice:view==='setup'})}await refreshRuntime()}catch(e){say(formatError(e));toast(formatError(e),true)}
}
async function advance(){
 if(busy)return;
 if(step===1&&!ready())return;
 if(step===2&&runtime.engine!=='ready'){try{await call('prepare_models');await refreshRuntime()}catch(e){say(formatError(e))}return}
 if(step===3&&!shortcutPassed){busy=true;renderSetup();try{await call('arm_shortcut');shortcutArmed=true;say('Hold Control + Option + Space, then release.')}catch(e){say(formatError(e))}finally{busy=false;renderSetup()}return}
 if(step===4&&!practicePassed){await record();return}
 if(step===5){busy=true;renderSetup();try{await call('finish_setup');openWorkspace()}catch(e){say(formatError(e))}finally{busy=false;if(view==='setup')renderSetup()}return}
 stopWatch();step++;say('');renderSetup(true);if(step===1)await refresh();if(step===3){try{shortcutPassed=await call('shortcut_verified');renderSetup()}catch(e){say(formatError(e))}}
}
function soundTarget(target){const b=target instanceof Element?target.closest('button'):null;return b&&!b.disabled&&!b.classList.contains('sound-preview')&&b.id!=='record-button'&&!(step===4&&b===next)&&!active()&&!processing()?b:null}
document.addEventListener('pointerdown',()=>void unlockSound(),{passive:true});
document.addEventListener('pointerover',event=>{
 const b=soundTarget(event.target);if(!b||event.pointerType!=='mouse'||(event.relatedTarget instanceof Node&&b.contains(event.relatedTarget))||performance.now()-lastHover<90)return;
 lastHover=performance.now();void playSound(hoverCue,{hover:true});
},{passive:true});
document.addEventListener('click',event=>{
 const b=soundTarget(event.target);if(!b)return;
 void playSound(b.closest('.nav,.settings-tabs')||b.hasAttribute('aria-pressed')?'select':'classic');
});
next.addEventListener('click',advance);back.addEventListener('click',()=>{if(busy||step===0||active()||processing())return;stopWatch();step--;say('');renderSetup(true);if(step===1)void refresh()});
function statusText(){if(view==='workspace'&&runtime.insertion==='practice')return 'Ready to dictate';if(runtime.error)return runtime.error;if(runtime.phase==='starting')return 'Starting microphone';if(active())return 'Listening';if(processing())return runtime.phase==='normalizing'?'Cleaning transcript':'Processing';if(runtime.phase==='complete')return runtime.insertion==='no_speech'?'No speech':runtime.insertion==='posted_unverified'?'Paste posted · delivery unverified':['blocked','failed_before_delivery'].includes(runtime.insertion)?'Not inserted · text saved':runtime.insertion==='practice'?'Transcript saved':'Dictation saved';return runtime.engine==='ready'?'Ready to dictate':runtime.engine==='preparing'?'Preparing local engine':'Models not ready'}
function applySnapshot(s){
 if((s.seq??0)<(runtime.seq??0))return;
 const old=runtime;runtime=s;blockSound(active()||processing());
 if(s.phase==='complete'&&s.insertion==='practice')practicePassed=true;
 if(old.phase!==s.phase&&s.phase==='complete'&&s.milestone&&!['blocked','failed_before_delivery','posted_unverified'].includes(s.insertion))toast('You reached '+Number(s.milestone).toLocaleString()+' words',false,'milestone');
 activeMeter?.set(s.level);
 if(view==='setup'){
  if(step===2){if(old.engine!==s.engine)renderSetup();else updateTransfer()}
  if(step===4){if(old.phase!==s.phase)renderSetup();const out=$('practice-output');if(out)out.textContent=s.final_text||s.partial||'';say(statusText())}
 }else{
  const live=$('live-status'),transcript=$('live-text');if(live)live.textContent=statusText();if(transcript){transcript.textContent=s.insertion==='practice'?'':s.final_text||s.partial||'';transcript.hidden=!transcript.textContent;}
  const rec=$('record-button');if(rec){const label=active()?'Stop recording':processing()?'Processing…':'Record here';if(rec.textContent!==label){rec.replaceChildren(pixelIcon(active()?'stop':'microphone'),document.createTextNode(label))}rec.disabled=processing()||s.engine!=='ready'}
  const engine=$('settings-engine'),prepare=$('settings-prepare');if(engine)engine.textContent=s.engine==='ready'?'Models ready':s.engine==='preparing'?(s.model||'Preparing')+(s.total?' · '+Math.round(s.bytes/s.total*100)+'%':''):s.error||s.engine;if(prepare)prepare.disabled=['ready','preparing'].includes(s.engine);
  if(old.phase!==s.phase&&['complete','failed'].includes(s.phase)){if(page==='Dashboard'||page==='History'){historyOffset=0;void loadHistory();}if(page==='Dashboard')void loadStats()}
 }
}
async function refreshRuntime(){try{applySnapshot(await call('snapshot'))}catch(e){say(formatError(e))}}
function openWorkspace(){view='workspace';void refresh();resetMeter();if(downloadExperience){downloadExperience.destroy();downloadExperience=null}identityShader?.destroy();identityShader=null;shell.hidden=true;workspace.hidden=false;renderWorkspace()}
function navigate(name){
 if(page===name)return;
 page=name;historyOffset=0;historyQuery='';historyRows=[];historySelectedId=null;
 for(const item of document.querySelectorAll('.nav button'))item.setAttribute('aria-current',String(item.dataset.page===name));
 renderPage();
 const main=document.getElementById('page');if(main)main.scrollTop=0;
}
function renderWorkspace(){
 workspaceShader?.destroy();workspace.replaceChildren();const sidebar=el('aside','','sidebar'),shaderCanvas=el('canvas','','shader-canvas');shaderCanvas.setAttribute('aria-hidden','true');sidebar.append(shaderCanvas);const brand=el('div','','sidebar-brand'),logo=el('img');logo.src='./assets/brand/pixel-panda-on-dark.svg';logo.alt='Pixel panda mascot';brand.append(logo);sidebar.append(brand);workspaceShader=mountShader(shaderCanvas);const nav=el('nav','','nav');nav.setAttribute('aria-label','Workspace');
 for(const name of ['Dashboard','History','Settings']){const n=btn(name,()=>navigate(name),'');n.dataset.page=name;n.prepend(pixelIcon(name));if(page===name)n.setAttribute('aria-current','page');nav.append(n)}
 const shortcut=el('div','⌃ ⌥ Space','shortcut-footer');sidebar.append(nav,shortcut);const main=el('section','','page');main.id='page';workspace.append(sidebar,main);renderPage();window.scrollTo(0,0)
}
function renderPage(){
 resetMeter();const main=$('page');if(!main)return;main.replaceChildren();const head=el('header','','page-head');head.append(el('h1',page));main.append(head);main.classList.remove('page-enter');requestAnimationFrame(()=>{if(main.isConnected)main.classList.add('page-enter')});
 if(page==='Dashboard'){
  const hero=el('section','','hero');hero.setAttribute('aria-label','Dictation overview');const copy=el('div','','hero-copy');copy.append(el('p','YOUR WORK, LOCALLY','eyebrow'),el('h2','Words, kept yours.'),el('p','Private dictation, ready wherever you write.'));const metric=el('div','','hero-metrics');const figure=el('div','—','figure');figure.id='figure';const count=el('div','','hero-metric');count.append(figure,el('span','Dictations','detail'));const time=el('div','—','hero-time');time.id='time-saved';metric.append(count,time);hero.append(copy,metric);appendMeter(hero);const live=el('p',statusText(),'status-line');live.id='live-status';const txt=el('p',runtime.insertion==='practice'?'':runtime.final_text||runtime.partial||'','practice-output');txt.id='live-text';txt.hidden=!txt.textContent;const rec=btn(active()?'Stop recording':processing()?'Processing…':'Record here',record,'primary');rec.prepend(pixelIcon(active()?'stop':'microphone'));rec.id='record-button';rec.disabled=processing()||runtime.engine!=='ready';const controls=el('div','','record-controls');controls.append(live,rec);hero.append(txt,controls);main.append(hero);
  const title=el('div','','section-head');title.append(el('h2','Recent dictations'),btn('View history',()=>navigate('History')));main.append(title);const list=el('div','Loading…','row-list');list.id='history-list';main.append(list);void loadStats();void loadHistory()
 }
 if(page==='History'){
  const layout=el('div','','history-layout'),pane=el('section','','history-list-pane');pane.setAttribute('aria-label','Dictation history');const search=el('input');search.placeholder='Search dictations';search.value=historyQuery;search.setAttribute('aria-label','Search dictations');let timer;search.addEventListener('input',()=>{clearTimeout(timer);timer=setTimeout(()=>{historyQuery=search.value;historyOffset=0;historySelectedId=null;historyRows=[];void loadHistory()},180)});const list=el('div','Loading…','history-list');list.id='history-list';const more=btn('Load more',()=>{historyOffset=historyRows.length;void loadHistory()});more.id='history-more';more.hidden=true;pane.append(search,list,more);const detail=el('section','Select a dictation to read it.','history-detail');detail.id='history-detail';detail.setAttribute('aria-live','polite');layout.append(pane,detail);main.append(layout);void loadHistory()
 }
 if(page==='Settings'){
  const tabs=el('div','','settings-tabs');tabs.setAttribute('aria-label','Settings categories');for(const name of ['General','Engine','Dictionary']){const tab=btn(name,()=>{if(settingsTab===name)return;settingsTab=name;renderPage();$('page').scrollTop=0;document.querySelector('.settings-tabs [aria-pressed=true]')?.focus()},'');tab.setAttribute('aria-pressed',String(settingsTab===name));tabs.append(tab)}main.append(tabs);
  const soundRow=el('div','','sound-control-row');soundRow.append(el('span','Interface sounds'));const sound=btn(soundEnabled?'On':'Off',async()=>{try{const value=!soundEnabled;await call('set_sound',{enabled:value});soundEnabled=value;setSound(value);sound.textContent=value?'On':'Off';sound.setAttribute('aria-pressed',String(value));if(value)void playSound('classic')}catch(e){toast(formatError(e),true)}});sound.setAttribute('aria-pressed',String(soundEnabled));soundRow.append(sound);const group=(title,...children)=>{const section=el('section','','settings-group');section.append(el('h2',title),...children);const tab=title==='Dictionary'?'Dictionary':title==='Local engine'?'Engine':'General';if(tab===settingsTab)main.append(section);return section};group('Permissions',permissionRows());const preview=el('div','','sound-previews');for(const [id,label] of [['classic','Click'],['select','Select'],['mech','Mechanical'],['done','Done'],['needs','Needs you']]){const b=btn(label,async()=>{if(active()||processing()){toast('Finish recording to preview sounds');return}b.disabled=true;try{await playSound(id,{preview:true})}catch(e){toast(formatError(e),true)}finally{b.disabled=false}});b.classList.add('sound-preview');b.prepend(pixelIcon('play'));b.setAttribute('aria-label','Preview '+label.toLowerCase()+' sound');preview.append(b)}const hoverRow=el('div','','sound-control-row');hoverRow.append(el('span','Hover sound'));hoverRow.append(picker({label:'Hover sound',value:hoverCue,options:[{id:'classic',label:'Classic'},{id:'mech',label:'Mechanical'}],onChange:id=>{hoverCue=id;try{localStorage.setItem('superflow.hoverCue',id)}catch{};void playSound(id,{preview:true,hover:true})}}));
 const volume=scrubber({label:'Interface volume',value:soundVolume,onInput:v=>{soundVolume=v;setVolume(v)},onCommit:(v,paint)=>{volumeWanted={v,paint};void saveVolume()}});
 const volumeStepper=el('div','','volume-stepper');
 const volumeDown=btn('−',()=>void nudgeVolume(-10),'volume-step');volumeDown.setAttribute('aria-label','Volume down');
 const volumeUp=btn('+',()=>void nudgeVolume(10),'volume-step');volumeUp.setAttribute('aria-label','Volume up');
 volumeStepper.append(volumeDown,volume.root,volumeUp);
 async function nudgeVolume(delta){const value=Math.max(0,Math.min(100,soundVolume+delta));soundVolume=value;setVolume(value);volume.paint(value);try{await call('set_sound_volume',{volume:value});volumeSaved=value}catch(e){toast(formatError(e),true)}}
 group('Sound',soundRow,volumeStepper,hoverRow,preview).classList.add('sound-settings');
  const engine=el('div','','permission');const engineLabel=el('span',runtime.engine==='ready'?'Models ready':runtime.engine);engineLabel.id='settings-engine';const prepare=btn('Prepare',async()=>{try{await call('prepare_models')}catch(e){toast(formatError(e),true)}});prepare.id='settings-prepare';prepare.disabled=['ready','preparing'].includes(runtime.engine);engine.append(engineLabel,prepare);const legacy=el('div','','permission');legacy.append(el('span','Superflow 2 history'),el('span','Checking…','detail'));group('Local engine',engine,legacy);if(settingsTab==='Engine')call('legacy_status').then(v=>legacy.lastChild.textContent=({complete:'Imported',failed:'Import failed · originals safe',not_found:'Not found'})[v]||v).catch(e=>legacy.lastChild.textContent=formatError(e));group('Shortcut',el('div','⌃  ⌥  Space','key'));const words=group('Dictionary');
  const form=el('form','','field-row'),spoken=el('input'),canonical=el('input');spoken.placeholder='Spoken phrase';canonical.placeholder='Preferred spelling';spoken.required=canonical.required=true;spoken.maxLength=canonical.maxLength=128;spoken.setAttribute('aria-label','Spoken phrase');canonical.setAttribute('aria-label','Preferred spelling');const add=el('button','Add','primary');add.type='submit';form.append(spoken,canonical,add);form.addEventListener('submit',async e=>{e.preventDefault();add.disabled=true;try{await call('add_word',{spoken:spoken.value,canonical:canonical.value});form.reset();await loadDictionary();toast('Term saved')}catch(e){toast(formatError(e),true)}finally{add.disabled=false}});words.append(form);const list=el('div','','row-list');list.id='dictionary';words.append(list);if(settingsTab==='Dictionary')void loadDictionary();if(settingsTab==='General')void refresh()
 }
}
async function saveVolume(){
 if(volumeWriting)return;volumeWriting=true;
 try{while(volumeWanted){const {v,paint}=volumeWanted;volumeWanted=null;try{await call('set_sound_volume',{volume:v});volumeSaved=v}catch(e){if(!volumeWanted){soundVolume=volumeSaved;setVolume(volumeSaved);paint(volumeSaved)}toast(formatError(e),true)}}}finally{volumeWriting=false}
}
async function loadStats(){try{const [count,samples]=await call('stats');if($('figure'))$('figure').textContent=Number(count).toLocaleString();if($('time-saved'))$('time-saved').textContent=formatDuration(Number(samples)/16000)+' recorded'}catch(e){toast(formatError(e),true)}}
function formatDuration(seconds){const safe=Math.max(0,Math.floor(seconds));if(safe<60)return `${safe}s`;const minutes=Math.floor(safe/60);if(minutes<60)return `${minutes}m`;return `${Math.floor(minutes/60)}h ${minutes%60}m`}
async function copy(text){try{await call('copy_text',{text});toast('Copied')}catch(e){toast(formatError(e),true)}}
function historyStatus(item){return ({posted_unverified:'Delivery unverified',legacy_import:'Imported',blocked:'Insertion blocked',uncertain:'Delivery uncertain',failed_before_delivery:'Not inserted',recovered:'Recovered',practice:'Practice'})[item.insertion_status]||item.status}
function historyPreview(item){const text=(item.final_text||item.raw_text||'No transcript yet.').replace(/\s+/g,' ').trim();return text.length>84?text.slice(0,84)+'…':text}
function historyRow(item){const row=btn('',()=>{historySelectedId=item.id;for(const candidate of $('history-list').querySelectorAll('.history-row'))candidate.setAttribute('aria-current',String(candidate.dataset.id===item.id));historyDetail(item)},'history-row');row.dataset.id=item.id;row.tabIndex=-1;row.setAttribute('aria-current',String(item.id===historySelectedId));row.setAttribute('aria-label',`${new Date(item.started_at).toLocaleString()}: ${historyPreview(item)}`);const title=el('span',historyPreview(item),'history-row-title'),meta=el('span','','history-row-meta');meta.append(el('span',new Date(item.started_at).toLocaleDateString(undefined,{month:'short',day:'numeric'})),el('span',historyStatus(item)));row.append(title,meta);return row}
function historyDetail(item){const detail=$('history-detail');if(!detail)return;detail.replaceChildren();const head=el('header','','history-detail-head'),heading=el('h2',historyPreview(item),'history-detail-title'),date=el('div',new Date(item.started_at).toLocaleString(),'history-detail-meta');head.append(heading,date);detail.append(head);const meta=el('div','','history-detail-meta');meta.append(el('span',historyStatus(item)),el('span',`${formatDuration(Number(item.samples||0)/16000)} recorded`));detail.append(meta);detail.append(el('p',item.final_text||item.raw_text||'No transcript yet.','history-transcript'));if(item.error)detail.append(el('p',item.error,'history-detail-error'));const actions=el('div','','history-detail-actions');if(item.final_text||item.raw_text)actions.append(btn('Copy',()=>copy(item.final_text||item.raw_text)));if(item.final_text&&item.raw_text&&item.final_text!==item.raw_text){const original=el('p',item.raw_text,'history-transcript');original.hidden=true;const toggle=btn('Show original',()=>{original.hidden=!original.hidden;toggle.textContent=original.hidden?'Show original':'Hide original'});actions.append(toggle);detail.append(original)}if(item.insertion_status!=='legacy_import'&&(item.samples>0||['failed','interrupted'].includes(item.status)))actions.append(btn('Play audio',async()=>{try{await call('play_audio',{id:item.id});toast('Playing recorded audio')}catch(e){toast(formatError(e),true)}}));if(['failed','interrupted'].includes(item.status)&&!item.final_text&&item.insertion_status!=='legacy_import')actions.append(btn('Recover',async()=>{try{await call('recover_session',{id:item.id});toast('Recovering saved audio')}catch(e){toast(formatError(e),true)}}));detail.append(actions)}
function renderHistory(){
 const list=$('history-list');if(!list)return;
 const visible=page==='Dashboard'?historyRows.slice(0,3):historyRows;
 if(page==='Dashboard'){
  list.className='row-list';
  list.replaceChildren(...(visible.length?visible.map(item=>{const row=el('article','','history-item'),head=el('div','','section-head');head.append(el('span',new Date(item.started_at).toLocaleString(),'detail'),el('span',historyStatus(item),'detail'));row.append(head,el('p',historyPreview(item)));return row}):[el('div','No dictations yet. Press Record to make the first one.','empty')]));
  return;
 }
 const selected=historyRows.find(item=>item.id===historySelectedId)||historyRows[0];
 if(selected)historySelectedId=selected.id;
 list.replaceChildren(...(visible.length?visible.map(historyRow):[el('div',historyQuery?`No matches for “${historyQuery}”.`:'No dictations yet.','empty')]));
 for(const row of list.querySelectorAll('.history-row'))row.tabIndex=row.dataset.id===historySelectedId?0:-1;
 list.onkeydown=event=>{
  if(!['ArrowDown','ArrowUp','Home','End'].includes(event.key))return;
  const rows=[...list.querySelectorAll('.history-row')];if(!rows.length)return;
  let index=rows.indexOf(document.activeElement);
  if(index<0)index=rows.findIndex(row=>row.dataset.id===historySelectedId);
  index=event.key==='Home'?0:event.key==='End'?rows.length-1:(index+(event.key==='ArrowDown'?1:-1)+rows.length)%rows.length;
  event.preventDefault();rows[index].focus();rows[index].click();
 };
 if(selected)historyDetail(selected);
 else{const detail=$('history-detail');if(detail)detail.replaceChildren(el('p',historyQuery?'No matches.':'Nothing recorded yet.','empty'))}
}
async function loadHistory(){
 const token=++historyGeneration;
 try{
  const offset=page==='History'?historyOffset:0,query=page==='History'?historyQuery:'';
  const rows=await call('history',{offset,query});
  if(token!==historyGeneration||!$('history-list'))return;
  historyRows=offset?[...new Map(historyRows.concat(rows).map(row=>[row.id,row])).values()]:rows;
  if(!historySelectedId||!historyRows.some(row=>row.id===historySelectedId))historySelectedId=historyRows[0]?.id||null;
  renderHistory();
  if($('history-more'))$('history-more').hidden=rows.length<40;
 }catch(e){
  const list=$('history-list');
  if(list)list.replaceChildren(el('div',formatError(e),'empty'),btn('Try again',()=>void loadHistory()));
 }
}
async function loadDictionary(){try{const rows=await call('dictionary');if(!$('dictionary'))return;$('dictionary').replaceChildren(...(rows.length?rows.map(([a,b])=>{const row=el('div','','permission');row.append(el('span',a),el('span',b,'detail'),btn('Remove',async()=>{try{await call('remove_word',{spoken:a});await loadDictionary()}catch(e){toast(formatError(e),true)}}));return row}):[el('div','No custom terms.','empty')]))}catch(e){toast(formatError(e),true)}}
window.addEventListener('focus',()=>{if(view==='setup'&&step>0||view==='workspace')void refresh()});
document.addEventListener('visibilitychange',()=>{if(!document.hidden&&(view==='setup'&&step>0||view==='workspace'))void refresh()});
identityShader=mountShader($('identity-shader'));
setSound(soundEnabled);
renderSetup();
if(invoke){
 native.event.listen('runtime',event=>applySnapshot(event.payload)).then(()=>refreshRuntime()).catch(e=>say(formatError(e)));
 native.event.listen('shortcut-verified',()=>{shortcutPassed=true;shortcutArmed=false;if(view==='setup'&&step===3){say('');renderSetup()}}).catch(e=>say(formatError(e)));
 call('setup_complete').then(done=>{if(done)openWorkspace()}).catch(e=>say(formatError(e)))
}

if(invoke)call('sound_enabled').then(value=>{soundEnabled=value!==false;setSound(soundEnabled);const toggle=document.querySelector('.sound-control-row button');if(toggle){toggle.textContent=soundEnabled?'On':'Off';toggle.setAttribute('aria-pressed',String(soundEnabled))}}).catch(e=>console.warn(formatError(e)));

if(invoke)call('sound_volume').then(v=>{if(!volumeWriting&&!volumeWanted){soundVolume=volumeSaved=v;setVolume(v);const input=document.querySelector('.pixel-scrubber input');if(input){input.value=String(v);input.dispatchEvent(new Event('input'))}}}).catch(e=>console.warn(formatError(e)));
