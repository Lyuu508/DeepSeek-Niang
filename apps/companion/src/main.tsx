import {listen} from '@tauri-apps/api/event';
import {invoke} from '@tauri-apps/api/core';
import {extractVideoFrames} from './video-media';
import {PetSettingsCard} from './desktop-pet/PetSettingsCard';
import {notifyShare} from './notifications';
import {Component,StrictMode,type ReactNode,useCallback,useEffect,useId,useLayoutEffect,useMemo,useRef,useState} from 'react';
import {createRoot} from 'react-dom/client';
import type {Bootstrap,ChatEvent,ChatFailure,ChatMessage,Diagnostics,CompanionSnapshot,LifeTimelineEvent} from '@deepseek/contracts';
import {failure,native,nativeAvailable,rememberDeviceClock,runtimeMode} from './native';
import {previewSettings} from './defaults';
import './design-tokens.css';
import './style.css';
import './interface.css';
import './ocean.css';
import './release-ui.css';
import './button-motion.css';
import { Art, Icon, PageHeader, WhaleMark, type IconName } from './OceanDesign';
import { AboutPage, AppearanceSettings, MessageText, useAppearance, type AppearanceControl } from './OceanPages';
import {installButtonMotion} from './button-motion';
import {FontSettings,useFontScale,type FontScale} from './appearance';
import {ChatComposer} from './ChatComposer';
import {ImageGeneratorSettings} from './ImageGeneratorSettings';
import {PreviousVideoResults} from './VideoPanel';
import {ChatImagePreview,type ChatImage} from './ChatAttachment';
import {PluginManager} from './plugins/PluginManager';
import {useReminders} from './plugins/useReminders';
import {Avatar} from './Avatar';
import {SyncPanel} from './SyncPanel';
import {MobileNav} from './MobileNav';
import {syncAPI} from './sync-native';
import {PersonaManager} from './PersonaManager';
import {CompanionPanel} from './CompanionPanel';
import {CompanionRail} from './CompanionRail';
import {ChatScene,useSceneAppearance} from './LivingScene';
import {describeScene,type SceneFocus} from './living-scene';
import {MemoryPanel} from './MemoryPanel';
import {brandingReady} from './branding';
import {VoiceControls,VoiceSettings} from './voice/VoiceControls';
import {CloudVoiceSettings} from './voice/CloudVoiceSettings';
import {useVoice,type VoiceController} from './voice/useVoice';
import {messageParts, USER_FRAGMENT_SEPARATOR} from './chat-rhythm';

const terminal=(m:ChatMessage)=>['complete','failed','interrupted'].includes(m.state);
function merge(rows:ChatMessage[],incoming:ChatMessage):ChatMessage[]{
 const old=rows.find(m=>m.id===incoming.id);
 if(old&&(old.revision>incoming.revision||(terminal(old)&&!terminal(incoming))))return rows;
 // Regeneration only deselects old replies. A delayed read cannot select one again.
 if(old&&!old.selected&&incoming.role==='assistant'&&incoming.selected)incoming={...incoming,selected:false};
 return old?rows.map(m=>m.id===incoming.id?incoming:m):[...rows,incoming];
}
function time(value:number|null){return value===null?'早期记录':new Intl.DateTimeFormat(undefined,{month:'short',day:'numeric',hour:'2-digit',minute:'2-digit'}).format(value);}
type AppPage = 'chat' | 'settings' | 'personas' | 'companion' | 'plugins' | 'about';
type RoomPanel = 'history' | 'status';
const navigation: { page: AppPage; label: string; icon: IconName }[] = [
 {page:'chat',label:'聊天',icon:'chat'}, {page:'personas',label:'人格管理',icon:'persona'},
 {page:'companion',label:'关系与日常',icon:'bond'},
 {page:'plugins',label:'插件管理',icon:'plugin'}, {page:'settings',label:'设置',icon:'settings'},
 {page:'about',label:'关于',icon:'about'},
];

type SettingsSection = 'appearance' | 'api' | 'voice' | 'pet' | 'memory' | 'sync';

function SettingsPanel({boot,onRefresh,onError,voice,font,appearance,section,onSection,mobile,onSource,initialDiary}:{
 section:SettingsSection;onSection:(value:SettingsSection)=>void;mobile:boolean;appearance:AppearanceControl;
 boot:Bootstrap|null;voice:VoiceController;font:FontScale;onRefresh:()=>Promise<void>;onError:(e:ChatFailure|null)=>void;
 onSource:(id:string)=>void;initialDiary?:LifeTimelineEvent;
}){
 const [key,setKey]=useState('');const [busy,setBusy]=useState(false);const [notice,setNotice]=useState('');
 const items: [SettingsSection,string,IconName][] = [['appearance','外观','sun'],['api','API 配置','key']];
 items.push(['voice','语音','voice']);
 if (boot?.platform === 'windows') items.push(['pet','桌宠','pet']);
 items.push(['memory','记忆','book'],['sync','同步','sync']);
 const current = items.some(([id])=>id===section)?section:'appearance';
 const hidden = (section:SettingsSection)=>current!==section;
 async function perform(work:()=>Promise<string>){setBusy(true);setNotice('');onError(null);try{setNotice(await work());await onRefresh();}catch(e){onError(failure(e));}finally{setBusy(false);setKey('');}}
 return <div className="settings-content settings-page">
  <PageHeader title="设置" icon="settings" art="wave" scene="scene-settings"
   description="管理外观、语音、记忆与设备连接。"/>
  <div className="settings-workbench">
  <nav className="settings-index" aria-label="设置分类">
   {items.map(([id,label,icon]) =>
    <button type="button" key={id} aria-current={current===id?'location':undefined} aria-controls={`setting-${id}`}
     onClick={()=>{onSection(id);setNotice('');}}><Icon name={icon}/><span>{label}</span></button>)}
  </nav>
  <div className="settings-workbench-body">
  <div id="setting-appearance" data-setting="appearance" hidden={hidden('appearance')}><AppearanceSettings control={appearance}/><FontSettings font={font}/></div>
  {boot?.platform==='windows'&&<div id="setting-pet" data-setting="pet" hidden={hidden('pet')}><PetSettingsCard/></div>}
  <div id="setting-voice" data-setting="voice" hidden={hidden('voice')}>
   {current==='voice'&&boot?.active_persona_id&&<CloudVoiceSettings persona={boot.active_persona_id} voice={voice}/>}
   {voice.enabled&&<details className="settings-card"><summary>本机语音输入与播放</summary><VoiceSettings voice={voice} platform={boot?.platform??''}/></details>}
   {current==='voice'&&voice.enabled&&<VoiceControls voice={voice}/>}
  </div>
  {notice&&<div className="notice" role="status">{notice}</div>}
  <section className="settings-card" id="setting-api" data-setting="api" hidden={hidden('api')}><div className="card-heading"><span className="card-icon"><Icon name="key"/></span><div><h2>DeepSeek API</h2><p>直接连接官方服务。</p></div><span className={`badge ${boot?.key_status.configured?'success':''}`}>{boot?.key_status.configured?'已配置密钥':'未配置密钥'}</span></div>
   <div className="storage-status"><span>本机存储</span><strong>{boot?.key_status.backend??'原生安全存储未连接'}</strong></div>
   {boot?.key_status.error&&<p className="inline-error">{boot.key_status.error.message}</p>}
   <form onSubmit={e=>{e.preventDefault();void perform(async()=>{await native.setKey(key.trim());return runtimeMode==='mock'?'模拟测试：已更新配置标记，未保存真实凭据。':'密钥已保存并通过系统存储读取核对。';});}}>
    <label htmlFor="api-key">API Key</label><div className="key-row"><input id="api-key" type="password" value={key} onChange={e=>setKey(e.target.value)} disabled={!nativeAvailable||busy} autoComplete="off" autoCapitalize="none" spellCheck={false} placeholder={runtimeMode==='mock'?'只输入 fixture- 开头的测试文本，勿填真实密钥':'输入或替换本机 DeepSeek API Key'}/><button className="primary" disabled={!nativeAvailable||busy||!key.trim()}>保存密钥</button></div>
    <p className="field-help">本设备的所有人格共用这份密钥；不会写入聊天数据库或普通同步日志。电脑出码、手机主动扫码时，可通过加密连接交接 DeepSeek 和豆包语音配置。已有冲突配置由本机保留。保存后输入框会清空。</p>
   </form>
   <div className="button-row"><button disabled={!nativeAvailable||busy||!boot?.key_status.configured} onClick={()=>void perform(async()=>{await native.deleteKey();return '本机密钥已删除。';})}>删除密钥</button><button disabled={!nativeAvailable||busy} onClick={()=>void perform(async()=>{const backend=await native.selfTestVault();return runtimeMode==='mock'?'模拟测试完成；未验证 Windows 或 Android 安全存储。':`${backend} 写入、读取、删除自测通过。`;})}>验证安全存储</button><small>替换或删除密钥会先停止正在生成的回复。</small></div>
  </section>
  {current==='api'&&<ImageGeneratorSettings/>}
  <div id="setting-memory" data-setting="memory" hidden={hidden('memory')}>
   {current==='memory'&&<StoragePanel personaId={boot?.active_persona_id??''} onError={onError} onRefresh={onRefresh} onSource={onSource} initialDiary={initialDiary}/>}
  </div>
  <div id="setting-sync" data-setting="sync" hidden={hidden('sync')}>
   {current==='sync'&&<SyncPanel mobile={mobile} onPaired={onRefresh}/>}
  </div>
  </div>
  </div>
 </div>;
}
function StoragePanel({personaId,onError,onRefresh,onSource,initialDiary}:{personaId:string;onError:(e:ChatFailure|null)=>void;onRefresh:()=>Promise<void>;onSource:(id:string)=>void;initialDiary?:LifeTimelineEvent}){
 const [diag,setDiag]=useState<Diagnostics>();
 const [backup,setBackup]=useState('');
 const [backupState,setBackupState]=useState<'idle'|'saving'|'failed'>('idle');
 const refresh=useCallback(async()=>{if(!nativeAvailable)return;try{setDiag(await native.diagnostics());}catch(e){onError(failure(e));}},[onError]);
 useEffect(()=>{void refresh();},[refresh]);
 async function saveBackup(){
  setBackupState('saving');
  setBackup('');
  try{
   setBackup(await invoke<string>('backup_local_database'));
   setBackupState('idle');
  }catch{
   setBackupState('failed');
  }
 }
 return <div className="settings-memory-content"><MemoryPanel personaId={personaId} onError={onError} onRefresh={onRefresh} onSource={onSource} initialDiary={initialDiary}/>
  {runtimeMode==='native'&&personaId&&<PreviousVideoResults key={personaId} personaId={personaId}/>}
  <section className="settings-card">
   <div className="card-heading"><h2>数据库诊断</h2><button disabled={!nativeAvailable} onClick={()=>void refresh()}>刷新</button></div>
   {diag?<dl><dt>SQLite / 迁移版本</dt><dd>{diag.sqlite_version} / {diag.schema_version}</dd><dt>完整性</dt><dd>{diag.integrity}</dd><dt>整个本地档案：消息 / 记忆 / 事件</dt><dd>{diag.message_count} / {diag.memory_count} / {diag.event_count}</dd></dl>:<p>请通过原生客户端读取本地数据库。</p>}
   <button disabled={runtimeMode!=='native'||backupState==='saving'} onClick={()=>void saveBackup()}>{backupState==='saving'?'正在备份…':'创建本机数据库备份'}</button>
   {backup&&<p className="field-help" role="status" style={{overflowWrap:'anywhere'}}>备份已写入 {backup}</p>}
   {backupState==='failed'&&<p className="inline-error" role="alert">备份未完成。请检查本机磁盘空间和目录权限。</p>}
  </section>
 </div>;
}
function App(){
 const [boot,setBoot]=useState<Bootstrap|null>(null);
 const [companion,setCompanion]=useState<CompanionSnapshot|null>(null);
 const [page,setPage]=useState<AppPage>('chat');
 const [settingsSection,setSettingsSection]=useState<SettingsSection>('appearance');
 const [editingPersona,setEditingPersona]=useState<string>();
 const [roomPanel,setRoomPanel]=useState<RoomPanel|null>(null);
 const roomHistoryId=useId();
 const roomStatusId=useId();
 const readingShares=useRef(new Set<string>());
 const notifyingShares=useRef(new Set<string>());
 useEffect(()=>{
  if(!companion||companion.persona_id!==boot?.active_persona_id||runtimeMode!=='native')return;
  const room=boot.personas.find(p=>p.id===boot.active_persona_id)?.is_builtin;
  function updateShares(){
   if(!companion)return;
   const reading=page==='chat'&&(!room||roomPanel==='history')&&document.visibilityState==='visible'&&document.hasFocus();
   for(const share of companion.life.proactive_messages){
    if(share.state!=='delivered'||share.read_at_ms)continue;
    const key=companion.persona_id+'/'+share.id;
    if(reading&&!readingShares.current.has(key)){
     readingShares.current.add(key);
     void native.shareReceipt(companion.persona_id,share.id,true,share.notification_state??'pending')
      .catch(()=>readingShares.current.delete(key));
    }else if(!reading&&companion.preferences.notifications_enabled&&!notifyingShares.current.has(key)){
     notifyingShares.current.add(key);
     void notifyShare(companion,share.id,'DeepSeek娘 · 新分享').catch(()=>notifyingShares.current.delete(key));
    }
   }
  }
  updateShares();
  window.addEventListener('focus',updateShares);
  document.addEventListener('visibilitychange',updateShares);
  return()=>{window.removeEventListener('focus',updateShares);document.removeEventListener('visibilitychange',updateShares);};
 },[companion,page,boot,roomPanel]);

 const [allMessages,setAllMessages]=useState<Record<string,ChatMessage[]>>({});
 const [sourceMessage,setSourceMessage]=useState<string|null>(null);
 const [timelineDiary,setTimelineDiary]=useState<LifeTimelineEvent>();
 const burst=useRef<{conversation:string;parts:string[];first:number;timer:number}|null>(null);
 const [drafts,setDrafts]=useState<Record<string,string>>({});
 const [waitingNotes,setWaitingNotes]=useState<Record<string,{text:string;after:string}>>({});
 const [spotlight,setSpotlight]=useState<{conversation:string;message:string}|null>(null);
 const [images,setImages]=useState<Record<string,ChatImage[]>>({});
 const [videoDraft,setVideoDraft]=useState<{persona:string;file:File}|undefined>();
 const [videoStatus,setVideoStatus]=useState('');
 const [localImages,setLocalImages]=useState<Record<string,string[]>>({});
 const [copied,setCopied]=useState('');
 const [collected,setCollected]=useState('');
 const [error,setError]=useState<ChatFailure|null>(null);const [loading,setLoading]=useState(false);
 const [active,setActive]=useState<{request:string;conversation:string;started:boolean;detached?:boolean}|null>(null);
 const activeRef=useRef(active);const initialized=useRef(false);const refreshSequence=useRef(0);const switchLock=useRef(false);const eventEpoch=useRef<Record<string,number>>({});
 const [imeOpen,setImeOpen]=useState(false);
 useEffect(()=>{
  const ime=(event:Event)=>setImeOpen((event as CustomEvent<boolean>).detail===true);
  window.addEventListener('companion-ime',ime);
  return()=>window.removeEventListener('companion-ime',ime);
 },[]);
 const [drawer,setDrawer]=useState(false);const [switching,setSwitching]=useState(false);
 const appearance=useAppearance();const {dark}=appearance;const [showHistory,setShowHistory]=useState(false);
 const sceneAppearance=useSceneAppearance();
 const bottom=useRef<HTMLDivElement>(null);const scroll=useRef<HTMLDivElement>(null);const nearBottom=useRef(true);const input=useRef<HTMLTextAreaElement>(null);
 const font=useFontScale(boot?.font_scale,scroll,e=>setError(failure(e)));
 const settings=boot?.settings??previewSettings;
 const persona=boot?.personas.find(p=>p.id===boot.active_persona_id);
 const hasCharacterRoom=persona?.is_builtin??(runtimeMode==='preview');
 const conversation=persona?.main_conversation_id??'';
 const currentThread=useRef(conversation);
 currentThread.current=conversation;
 useEffect(()=>()=>{if(burst.current)window.clearTimeout(burst.current.timer);},[]);
 useEffect(()=>{
  if(!conversation||runtimeMode!=='native')return;
  let current=true;
  void invoke<string[]>('chat_image_ids',{conversationId:conversation}).then(ids=>{
   if(current)setLocalImages(old=>({...old,[conversation]:ids}));
  }).catch(()=>{});
  return()=>{current=false;};
 },[conversation]);
 const reminders=useReminders(persona?.id??'',runtimeMode==='native');
 const voice=useVoice(persona?.id??'',runtimeMode==='native' ? boot?.platform??'' : '',page,text=>{
  setDrafts(old=>{
   const existing=old[conversation]??'';
   return {...old,[conversation]:(existing+(existing?'\n':'')+text).slice(0,8000)};
  });
 });
 const refresh=useCallback(async()=>{
  if(!nativeAvailable)return;const sequence=++refreshSequence.current;const data=await native.bootstrap();if(sequence!==refreshSequence.current)return;setBoot(data);
  const job=activeRef.current;
  if(job&&!data.personas.some(p=>p.main_conversation_id===job.conversation)){activeRef.current=null;setActive(null);}
  const companionData=await native.companion(data.active_persona_id);if(sequence!==refreshSequence.current)return;setCompanion(companionData);
  if(!initialized.current){initialized.current=true;if(data.active_request&&data.active_conversation){const restored={request:data.active_request,conversation:data.active_conversation,started:true,detached:true};activeRef.current=restored;setActive(restored);}}
 },[]);
 useEffect(()=>{
  const clock=()=>void rememberDeviceClock().catch(()=>{});
  void rememberDeviceClock().catch(()=>{}).then(refresh).catch(e=>setError(failure(e)));
  window.addEventListener('focus',clock);
  return()=>window.removeEventListener('focus',clock);
 },[refresh]);
 useEffect(()=>{
  if(runtimeMode!=='native')return;let stopped=false;let last='';
  const timer=setInterval(()=>{void syncAPI.status().then(async status=>{
   const digest=JSON.stringify(status.peers.map(p=>[p.id,p.last_success_ms,p.pending,p.progress.state,p.progress.error,p.api_configuration]));
   if(!last){last=digest;return;}if(digest===last)return;last=digest;
   const epoch=eventEpoch.current[conversation]??0;await refresh();
   if(conversation&&!activeRef.current){const messages=await native.messages(conversation);if(!stopped&&epoch===(eventEpoch.current[conversation]??0))setAllMessages(old=>({...old,[conversation]:messages}));}
  }).catch(()=>{});},3000);return()=>{stopped=true;clearInterval(timer);};
 },[conversation,refresh]);
 useEffect(()=>{
  if(runtimeMode!=='native'||boot?.platform!=='android'||!boot.active_persona_id)return;
  const update=()=>{void native.companion(boot.active_persona_id).catch(()=>{});};
  document.addEventListener('visibilitychange',update);
  return()=>document.removeEventListener('visibilitychange',update);
 },[boot?.platform,boot?.active_persona_id]);
 useEffect(()=>{if(runtimeMode!=='native')return;let closed=false;const timer=setInterval(()=>{const epoch=eventEpoch.current[conversation]??0;void refresh().then(async()=>{if(conversation&&!activeRef.current){const messages=await native.messages(conversation);if(!closed&&epoch===(eventEpoch.current[conversation]??0))setAllMessages(old=>({...old,[conversation]:messages}));}}).catch(()=>{});},15000);return()=>{closed=true;clearInterval(timer);};},[conversation,refresh]);
 useEffect(()=>{const viewport=window.visualViewport;const resize=()=>document.documentElement.style.setProperty('--viewport-height',`${viewport?.height??window.innerHeight}px`);resize();viewport?.addEventListener('resize',resize);window.addEventListener('resize',resize);return()=>{viewport?.removeEventListener('resize',resize);window.removeEventListener('resize',resize);};},[]);
 useEffect(()=>{
  if(!conversation||!nativeAvailable)return;let stale=false;const epoch=eventEpoch.current[conversation]??0;setLoading(true);nearBottom.current=true;setShowHistory(false);
  void native.messages(conversation).then(rows=>{if(!stale)setAllMessages(old=>({...old,[conversation]:epoch===(eventEpoch.current[conversation]??0)?rows:(old[conversation]??[]).reduce(merge,rows)}));}).catch(e=>{if(!stale)setError(failure(e));}).finally(()=>{if(!stale)setLoading(false);});return()=>{stale=true;};
 },[conversation]);
 const rows=allMessages[conversation]??[];const visible=useMemo(()=>rows.filter(m=>m.role==='user'||m.selected||showHistory),[rows,showHistory]);
 useEffect(()=>{
  if(!spotlight)return;
  const timer=window.setTimeout(()=>setSpotlight(null),10000);
  return()=>window.clearTimeout(timer);
 },[spotlight]);
 useLayoutEffect(()=>{if(nearBottom.current)bottom.current?.scrollIntoView({block:'end'});},[visible,loading,roomPanel]);
 useEffect(()=>{
  if(!active?.detached)return;let stale=false;const job=active;
  const poll=async()=>{
   try{
    const data=await native.bootstrap();
    if(stale||activeRef.current?.request!==job.request)return;
    if(!data.personas.some(p=>p.main_conversation_id===job.conversation)){
     activeRef.current=null;setActive(null);await refresh();return;
    }
    const messages=await native.messages(job.conversation);
    if(stale||activeRef.current?.request!==job.request)return;
    setAllMessages(old=>({...old,[job.conversation]:messages}));
    if(data.active_request!==job.request){activeRef.current=null;setActive(null);await refresh();}
   }catch(e){if(!stale&&activeRef.current?.request===job.request)setError(failure(e));}
  };
  void poll();const timer=setInterval(()=>void poll(),1000);return()=>{stale=true;clearInterval(timer);};
 },[active?.request,active?.detached,refresh]);
 const voiceContext={voice,persona:boot?.active_persona_id,conversation,page};
 const latestVoice=useRef(voiceContext);latestVoice.current=voiceContext;
 const requestIsActive=(id:string)=>activeRef.current?.request===id;
 const updateActive=(value:typeof active)=>{activeRef.current=value;setActive(value);};
 const onEvent=(event:ChatEvent,fromPet=false)=>{
  const thread=event.type==='started'?event.request.conversation_id:event.conversation_id;
  eventEpoch.current[thread]=(eventEpoch.current[thread]??0)+1;
  if(event.type==='started'){
   setAllMessages(old=>{let list=(old[event.request.conversation_id]??[]).map(m=>m.user_message_id===event.request.user_message_id?{...m,selected:false}:m);list=merge(merge(list,event.user),event.message);return {...old,[event.request.conversation_id]:list};});
   if(event.request.conversation_id===latestVoice.current.conversation)setSpotlight(null);
   if(activeRef.current?.request===event.request.request_id)updateActive({...activeRef.current,started:true});
   else if(fromPet&&!activeRef.current)updateActive({request:event.request.request_id,conversation:event.request.conversation_id,started:true});
  }else if(event.type==='delta'){
   setAllMessages(old=>({...old,[event.conversation_id]:(old[event.conversation_id]??[]).map(m=>m.id===event.message_id&&m.revision<=event.revision&&!terminal(m)?{...m,content:event.content,revision:event.revision,state:'generating'}:m)}));
  }else{
   if(event.type==='finished'){
    setAllMessages(old=>({...old,[event.conversation_id]:merge(old[event.conversation_id]??[],event.message)}));
    if (runtimeMode==='native') {
     void invoke<string[]>('chat_image_ids',{conversationId:event.conversation_id}).then(ids=>{
      setLocalImages(old=>({...old,[event.conversation_id]:ids}));
     }).catch(()=>{});
    }
    const context=latestVoice.current;
    if(event.conversation_id===context.conversation&&event.message.state==='complete'&&event.message.content.trim()){
     setSpotlight({conversation:event.conversation_id,message:event.message.id});
    }
    if(event.conversation_id===context.conversation&&context.page==='chat'&&event.message.finish_reason==='image'&&event.message.state==='complete'){
     nearBottom.current=true;setRoomPanel('history');
    }
    if(!fromPet&&event.message.finish_reason!=='image'&&runtimeMode==='native'&&requestIsActive(event.request_id)&&event.message.state==='complete'
      &&context.persona&&context.page==='chat'&&context.conversation===event.conversation_id){
     void invoke<boolean>('cloud_voice_auto',{persona:context.persona}).then(enabled=>{
      const current=latestVoice.current;
      if(enabled&&current.persona===context.persona&&current.conversation===context.conversation
        &&current.page==='chat'&&current.voice.phase==='idle'&&!activeRef.current){
        void current.voice.play(event.message.content);
      }
     }).catch(()=>{});
    }
   }
   if(event.type==='failed')setError(event.error);else if(event.error&&event.error.code!=='CANCELLED')setError(event.error);
   if(activeRef.current?.request===event.request_id)updateActive(null);void refresh().catch(e=>setError(failure(e)));
  }
 };
 const petChatHandler=useRef(onEvent);
 petChatHandler.current=onEvent;
 useEffect(()=>{
  if(runtimeMode!=='native'||boot?.platform!=='windows')return;
  const unlistenChat=listen<ChatEvent>('desktop-pet:chat',event=>petChatHandler.current(event.payload,true));
  const unlistenOpen=listen('desktop-pet:open-chat',()=>{setPage('chat');setDrawer(false);});
  const listeners=[unlistenChat,unlistenOpen];listeners.forEach(listener=>void listener.catch(()=>{}));
  return()=>listeners.forEach(listener=>void listener.then(unlisten=>unlisten()).catch(()=>{}));
 },[boot?.platform]);
 async function switchPersona(id:string,toSettings=false){
  if(switchLock.current)return;switchLock.current=true;setSwitching(true);setError(null);
  setRoomPanel(null);
  voice.stop();
  try{await native.selectPersona(id);await refresh();setEditingPersona(toSettings?id:undefined);setPage(toSettings?'personas':'chat');setDrawer(false);}catch(e){setError(failure(e));}finally{switchLock.current=false;setSwitching(false);}
 }
 async function sendVideo(file:File,draft:string){
  const question=draft.trim()||'请根据抽取的画面概述这段视频，并注明关键时间点。';
  if(question.length>1000){setError({code:'VIDEO_QUESTION_LIMIT',message:'视频提问最多支持 1000 字。',retryable:false});return;}
  const request=crypto.randomUUID(), selected=conversation;
  setError(null);nearBottom.current=true;updateActive({request,conversation:selected,started:false});
  try{
   setVideoStatus('正在本机提取视频画面');
   const {media,images:frames}=await extractVideoFrames(file);
   if(currentThread.current!==selected||!requestIsActive(request))return;
   await rememberDeviceClock().catch(()=>{});
   if(currentThread.current!==selected||!requestIsActive(request))return;
   const text='【视频提问 · 抽取画面】\n'+question;
   const result=await native.startChat({request_id:request,conversation_id:selected,text,regenerate_user_id:null},onEvent,frames,true,media);
   setVideoDraft(old=>old?.file===file?undefined:old);
   setDrafts(old=>({...old,[selected]:old[selected]===draft?'':old[selected]}));
   setLocalImages(old=>({...old,[selected]:[...new Set([...(old[selected]??[]),result.user_message_id])]}));
  }catch(error){
   setError(error instanceof Error
    ?{code:'VIDEO_WEBVIEW_DECODE',message:error.message,retryable:true}:failure(error));
   if(requestIsActive(request))updateActive(null);
  }finally{
   setVideoStatus('');
   if(currentThread.current!==selected&&requestIsActive(request)&&!activeRef.current?.started)updateActive(null);
  }
 }
 async function send(regenerateUserId?:string,imageConsent=false,videoConsent=false,queuedText?:string,generateImage=false){
  if(!conversation||activeRef.current||!boot?.key_status.configured||switching)return;
  const pictures=regenerateUserId||queuedText?undefined:images[conversation];
  const draft=queuedText??drafts[conversation]??'';
  if(!generateImage && !queuedText && !regenerateUserId && videoDraft && videoDraft.persona===boot?.active_persona_id){
   if(videoConsent && !pictures?.length)await sendVideo(videoDraft.file,draft);
   return;
  }
  const text=draft.trim()?draft:pictures?.length?(imageConsent?'请描述我发的图片。':'［发送了本机图片附件，请等我描述画面。］'):'';
  if(!regenerateUserId&&!text.trim())return;
  if(generateImage&&(pictures?.length||videoDraft?.persona===boot?.active_persona_id))return;
  if (!generateImage && !queuedText && !regenerateUserId && !pictures?.length && text.length<=500 && !text.includes(USER_FRAGMENT_SEPARATOR)) {
   const now=performance.now();
   const previous=burst.current;
   if(previous?.conversation===conversation)window.clearTimeout(previous.timer);
   const parts=[...(previous?.conversation===conversation?previous.parts:[]),text];
   const first=previous?.conversation===conversation?previous.first:now;
   const flush=()=>{
    if(burst.current?.conversation===conversation)burst.current=null;
    if(currentThread.current!==conversation||activeRef.current){
     setDrafts(old=>({...old,[conversation]:[...parts,old[conversation]].filter(Boolean).join('\n')}));
     return;
    }
    void send(undefined,false,false,parts.join(USER_FRAGMENT_SEPARATOR));
   };
   setDrafts(old=>({...old,[conversation]:''}));
   burst.current={conversation,parts,first,timer:window.setTimeout(flush,parts.length>=3?0:Math.max(0,Math.min(600,first+1050-now)))};
   return;
  }
  const request=crypto.randomUUID();const selected=conversation;setError(null);nearBottom.current=true;updateActive({request,conversation:selected,started:false});
  if(!regenerateUserId&&!queuedText)setDrafts(old=>({...old,[selected]:''}));
  try{
   await rememberDeviceClock().catch(()=>{});
   const result=await native.startChat({request_id:request,conversation_id:selected,text:regenerateUserId?null:text,regenerate_user_id:regenerateUserId??null},onEvent,pictures,imageConsent,undefined,generateImage);
   if(pictures?.length){
    setImages(old=>({...old,[selected]:old[selected]===pictures?[]:old[selected]}));
    setLocalImages(old=>({...old,[selected]:[...new Set([...(old[selected]??[]),result.user_message_id])]}));
   }
  }
  catch(e){setError(failure(e));if(requestIsActive(request)){updateActive(null);if(!regenerateUserId)setDrafts(old=>({...old,[selected]:[draft.split(USER_FRAGMENT_SEPARATOR).join('\n'),old[selected]].filter(Boolean).join('\n')}));}}
 }
 async function stopCurrent(){const job=activeRef.current;if(!job)return;try{await native.stop(job.request);const list=await native.messages(job.conversation);setAllMessages(old=>({...old,[job.conversation]:list}));if(activeRef.current?.request===job.request)updateActive(null);await refresh();}catch(e){setError(failure(e));}}
 const lastUser=[...rows].reverse().find(m=>m.role==='user');const variants=rows.filter(m=>m.role==='assistant'&&!m.selected).length;
 const mobile=boot?.platform==='android'||(!boot&&/Android/i.test(navigator.userAgent))||(runtimeMode!=='native'&&matchMedia('(pointer:coarse)').matches);
 const connected=nativeAvailable&&!!boot;const canSend=connected&&!!conversation&&boot.key_status.configured&&!active&&!loading&&!switching;
 const title=page==='chat'?persona?.name??'DeepSeek娘':navigation.find(item=>item.page===page)?.label;
 const currentCompanion=companion?.persona_id===boot?.active_persona_id?companion:null;
 const replying=active?.conversation===conversation&&active.started;
 const recentReply=spotlight?.conversation===conversation?rows.find(row=>row.id===spotlight.message&&row.selected):undefined;
 const sceneFocus:SceneFocus=voice.phase==='playing'?'speaking':replying?'replying':recentReply?'chatting':null;
 const scene=describeScene(currentCompanion,sceneFocus,sceneAppearance.timed);
 const sceneMessage=replying?rows.filter(row=>row.role==='assistant'&&row.selected&&!terminal(row)).at(-1):recentReply;
 const reply=sceneMessage?{id:sceneMessage.id,text:messageParts('assistant',sceneMessage.content).at(-1)?.trim().slice(0,360)??''}:undefined;
 const waitingNote=waitingNotes[conversation];
 const deferUntil=hasCharacterRoom&&canSend&&!waitingNote&&!burst.current&&drafts[conversation]?.trim()&&!images[conversation]?.length
  &&videoDraft?.persona!==persona?.id&&currentCompanion?.life?.host_online?scene.busyUntil:null;
 function removeWaitingNote(){
  setWaitingNotes(old=>Object.fromEntries(Object.entries(old).filter(([id])=>id!==conversation)));
 }
 function sendWaitingNote(){
  if(!waitingNote||!canSend||activeRef.current||burst.current||switchLock.current||currentThread.current!==conversation)return;
  removeWaitingNote();
  void send(undefined,false,false,waitingNote.text);
 }
 useEffect(()=>{
  if(page!=='chat'||!waitingNote||!scene.readyForNote||scene.busyUntil===waitingNote.after||!canSend||voice.phase!=='idle')return;
  const deliver=()=>{if(!document.hidden)sendWaitingNote();};
  deliver();
  document.addEventListener('visibilitychange',deliver);
  return()=>document.removeEventListener('visibilitychange',deliver);
 },[page,conversation,waitingNote,scene.readyForNote,scene.busyUntil,canSend,voice.phase]);
 const navigate=(destination:AppPage)=>{setTimelineDiary(undefined);setEditingPersona(undefined);setRoomPanel(null);if(destination==='settings')setSettingsSection('appearance');setPage(destination);setDrawer(false);};
 const openSettings=(section:SettingsSection)=>{setTimelineDiary(undefined);setSettingsSection(section);setPage('settings');setDrawer(false);};
 const openSource=(id:string)=>{nearBottom.current=false;setSourceMessage(id);navigate('chat');setRoomPanel('history');};
 const toggleRoomPanel=(next:RoomPanel)=>{
  if(roomPanel===next){setRoomPanel(null);return;}
  input.current?.blur();
  if(next==='history'){nearBottom.current=true;setSourceMessage(null);}
  setRoomPanel(next);
 };
 const openLifeSource=(entry:LifeTimelineEvent)=>{
  if(entry.source_kind==='chat'||entry.source_kind==='share'){openSource(entry.source_id);return;}
  openSettings('memory');
  if(entry.source_kind==='diary')setTimelineDiary(entry);
 };
 useLayoutEffect(()=>{
  if(page!=='chat'||!sourceMessage||loading)return;
  const item=document.querySelector(`[data-message-id="${CSS.escape(sourceMessage)}"]`);
  if(item instanceof HTMLElement){item.scrollIntoView({block:'center'});item.focus({preventScroll:true});}
 },[page,sourceMessage,visible,loading,roomPanel]);
 async function copyMessage(id:string,content:string){
  try{await navigator.clipboard.writeText(content);setCopied(id);}
  catch{setError({code:'CLIPBOARD_UNAVAILABLE',message:'无法复制到系统剪贴板。可以选中文字后手动复制。',retryable:true});}
 }
 async function collectSharedMemory(id:string){
  if(!persona||!nativeAvailable)return;
  try{await native.collectSharedMemory(persona.id,id);setCollected(id);await refresh();}
  catch(e){setError(failure(e));}
 }
 const historyExpanded=roomPanel==='history';
 const statusExpanded=roomPanel==='status';
 const affection=currentCompanion?.relationship.affection;
 const unread=currentCompanion?.life.proactive_messages.some(item=>item.state==='delivered'&&!item.read_at_ms);
 return <div className="app" data-theme={dark?'dark':'light'} data-palette={appearance.value.palette} data-platform={mobile?'android':'desktop'} data-page={page}
  data-room={page==='chat'&&hasCharacterRoom} data-ime={imeOpen}>
  <header>
   <button className="menu-toggle" aria-label="打开侧栏" aria-expanded={drawer} onClick={()=>setDrawer(true)}>
    <span className="desktop-menu-symbol"><Icon name="more"/></span>
    <span className="phone-menu-avatar"><Avatar persona={persona} small/></span>
   </button>
   <div className="header-title"><strong>{title}</strong></div>
   <div className="header-actions">
    {runtimeMode==='native'&&boot?.platform==='windows'&&<button className="desktop-pet-entry" onClick={()=>openSettings('pet')}><Icon name="pet"/>桌宠</button>}
    <span className={`connection-badge ${boot?.key_status.configured?'ready':''}`}><i/>{boot?.key_status.configured?'密钥已配置':'待配置密钥'}</span>
    <button className="icon-button" aria-label="切换深浅色" onClick={()=>appearance.update({mode:dark?'light':'dark'})}><Icon name={dark?'sun':'moon'}/></button>
   </div>
  </header>
  <div className="workspace-body">
  {drawer&&<button className="drawer-backdrop" aria-label="关闭侧栏" onClick={()=>setDrawer(false)}/>}
  <aside className={drawer?'open':''}>
   <a className="brand" href="#" onClick={event=>{event.preventDefault();navigate('chat');}}><WhaleMark/><span>DeepSeek娘<small>你的本地 AI 伙伴</small></span></a>
   <nav className="persona-list" aria-label="人格切换">{boot?.personas.map(p=>
    <button key={p.id} data-persona-id={p.id} aria-current={boot.active_persona_id===p.id?'true':undefined} disabled={switching}
     className={boot.active_persona_id===p.id?'selected':''} onClick={()=>void switchPersona(p.id)}>
      <Avatar persona={p} small/><span>{p.name}</span>{active?.conversation===p.main_conversation_id&&<i className="working-dot"/>}
    </button>)}</nav>
   <button className="add-persona mobile-add-persona" disabled={!connected} onClick={()=>navigate('personas')}><Icon name="add"/>新增人格</button>
   <nav className="sidebar-bottom" aria-label="主要页面">
    {navigation.filter(item=>runtimeMode==='native'||item.page!=='plugins').map(item=>
     <button key={item.page} aria-label={item.label} aria-current={page===item.page?'page':undefined}
      className={(item.page==='companion'?'sidebar-companion-nav ':'')+(page===item.page?'selected':'')}
      onClick={()=>navigate(item.page)}><Icon name={item.icon}/>{item.label}</button>)}
   </nav>
   <div className="sidebar-end">
    <Art name="sleeping" className="sidebar-art"/>
    <div className="sidebar-profile"><Icon name="shield"/><div>本地个人空间<small>{boot?.version??'本地开发版'}</small></div></div>
   </div>
  </aside>
  <main>
   {import.meta.env.VITE_COMPANION_TEST_PACKAGE==='1'&&<div className="test-build-banner notice" role="status">{mobile?'独立测试版 · 不覆盖正式版数据':'独立测试版 · 与正式版数据隔离，不用于覆盖正式版。请使用合成测试资料验收。'}</div>}
   {runtimeMode==='mock'&&<div className="mode-banner mock" role="status">模拟验收模式 · 无真实 DeepSeek API、SQLite 或系统密钥存储 · 请勿输入真实密钥</div>}
   {runtimeMode==='preview'&&<div className="mode-banner" role="status">浏览器外观预览 · 原生功能未连接，请通过 Windows 或 Android 应用聊天</div>}
   {!brandingReady&&<div className="branding-pending">已指定海滩角色图；原始 PNG 文件待导入，暂不使用替代人物图标。</div>}
   {error&&<div className="error-banner" role="alert"><span>{error.message}<small>{error.code}</small></span><button aria-label="关闭错误提示" onClick={()=>setError(null)}>×</button></div>}
   {reminders.reminder&&<div className="notice plugin-reminder" role="status"><span>提醒 · {reminders.reminder.label}</span><button onClick={()=>void reminders.dismiss(reminders.reminder!.id).catch(e=>setError(failure(e)))}>知道了</button></div>}
   {page==='about'?<div className="page-scroll"><AboutPage version={boot?.version}/></div>:page==='plugins'?<div className="page-scroll"><PluginManager key={persona?.id} persona={persona?.id??''} name={persona?.name??''}/></div>:page==='companion'?<div className="page-scroll"><CompanionPanel key={boot?.active_persona_id} data={currentCompanion} persona={persona} scene={scene} appearance={sceneAppearance} onRefresh={refresh} onError={setError} onMemories={()=>openSettings('memory')} onLifeSource={openLifeSource}/></div>:page==='settings'?<div className="page-scroll"><SettingsPanel key={boot?.active_persona_id??'loading'} boot={boot} voice={voice} font={font} appearance={appearance} section={settingsSection} onSection={setSettingsSection} mobile={mobile} onRefresh={refresh} onError={setError} onSource={openSource} initialDiary={timelineDiary}/></div>:page==='personas'?<div className="page-scroll"><PersonaManager boot={boot} onSwitch={switchPersona} onRefresh={refresh} onError={setError} editing={editingPersona} onEditCurrent={()=>setEditingPersona(boot?.active_persona_id)} onCloseEditor={()=>setEditingPersona(undefined)} onErased={threads=>{
      setAllMessages(old=>Object.fromEntries(Object.entries(old).filter(([id])=>!threads.includes(id))));
      setDrafts(old=>Object.fromEntries(Object.entries(old).filter(([id])=>!threads.includes(id))));
      setWaitingNotes(old=>Object.fromEntries(Object.entries(old).filter(([id])=>!threads.includes(id))));
      setImages(old=>Object.fromEntries(Object.entries(old).filter(([id])=>!threads.includes(id))));
      setLocalImages(old=>Object.fromEntries(Object.entries(old).filter(([id])=>!threads.includes(id))));
     }}/></div>:<div className="chat-layout"><section className="chat-main" data-character-room={hasCharacterRoom}
     onKeyDown={event=>{if(event.key==='Escape'&&!event.nativeEvent.isComposing&&roomPanel)setRoomPanel(null);}}>
    {!hasCharacterRoom&&<div className="chat-scenery" aria-hidden="true"/>}
    {hasCharacterRoom&&<ChatScene view={scene} motion={sceneAppearance.motion} reply={reply}
       onOpenReply={openSource} onOpenRoom={()=>navigate('companion')}
       history={{id:roomHistoryId,expanded:historyExpanded,toggle:()=>toggleRoomPanel('history'),unread}}
       status={<div className="room-status">
        <button type="button" aria-label="角色状态" aria-expanded={statusExpanded} aria-controls={roomStatusId} onClick={()=>toggleRoomPanel('status')}>
         <Icon name="bond"/><span>好感度</span><strong>{affection==null?'—':(affection/1000).toFixed(1)}</strong><Icon name="arrow"/>
        </button>
        <div id={roomStatusId} className="room-status-float" hidden={!statusExpanded}>
         {statusExpanded&&<CompanionRail boot={boot} data={currentCompanion} scene={scene}/>}
        </div>
       </div>}/>}
    <div className={hasCharacterRoom?'message-scroll room-transcript':'message-scroll'}
     id={hasCharacterRoom?roomHistoryId:undefined} hidden={hasCharacterRoom&&!historyExpanded} ref={scroll}
     onScroll={()=>{const n=scroll.current;if(n)nearBottom.current=n.scrollHeight-n.scrollTop-n.clientHeight<100;}}>
     {hasCharacterRoom&&<div className="room-transcript-heading"><h2>聊天记录</h2><button type="button" aria-label="收起聊天记录"
      onClick={()=>setRoomPanel(null)}><Icon name="close"/></button></div>}
     {!visible.length&&!loading&&(
      hasCharacterRoom?<p className="room-history-empty">还没有聊天记录</p>:
       <div className="welcome"><Avatar persona={persona}/><h1>和{persona?.name??'DeepSeek娘'}，接着聊</h1><div className="suggestions">{['聊聊今天的小事','一起想一个新点子','今天想学点什么？'].map(s=><button key={s} disabled={!connected} onClick={()=>{setDrafts(old=>({...old,[conversation]:s}));input.current?.focus();}}>{s}<span>↗</span></button>)}</div></div>
     )}
     {loading&&<div className="loading-history" role="status"><Art name="waiting"/>正在读取人格时间线…</div>}
     <div className="messages" aria-label="永久聊天时间线">{visible.flatMap(message=>{
      const parts=messageParts(message.role,message.content);
      const user=message.role==='user';
      return parts.map((part,index)=>{
       const id=index===0?message.id:`${message.id}-${index}`;
       const finalPart=index===parts.length-1;
       const source=sourceMessage===message.id&&index===0;
       return <article className={`message ${user?'user':'assistant'} ${!message.selected?'old-variant':''}`} key={id} data-message-id={id} data-message-group={message.id} data-state={message.state} data-source-highlight={source||undefined} tabIndex={source?-1:undefined}>
        {!user&&<Avatar persona={persona} small/>}
        <div className="message-body">
         <div className="message-meta"><strong>{user?'你':persona?.name??settings.character_name}</strong><time>{time(message.created_at_ms)}</time>{!message.selected&&<span>历史回复</span>}</div>
         <div className={`bubble ${message.state==='failed'?'failed':''}`}>
          {part?<MessageText text={part}/>:message.state==='sending'||message.state==='generating'?<span className="typing" aria-label="正在等待回复"><i/><i/><i/></span>:message.state==='failed'?'本次未收到回复。':'生成已中断，尚未收到正文。'}
          {finalPart&&message.state==='generating'&&<span className="stream-caret"/>}
          {finalPart&&localImages[conversation]?.includes(message.id)&&<ChatImagePreview conversation={conversation} id={message.id}
           openInitially={message.finish_reason==='image'&&message.user_message_id===lastUser?.id}
           onImageLoad={message.finish_reason==='image'?()=>{if(nearBottom.current)bottom.current?.scrollIntoView({block:'end'});}:undefined}/>}
         </div>
         <div className="message-foot">
          {finalPart&&(message.state==='sending'?'发送中 · 等待模型':message.state==='generating'?'正在生成':message.state==='interrupted'?(message.error_code==='APP_RESTARTED'?'应用退出时中断':'已停止 / 中断'):message.state==='failed'?'生成失败':'已保存本地')}
          {finalPart&&message.finish_reason==='length'&&<span> · 达到输出 Token 上限</span>}
          {voice.enabled&&!user&&terminal(message)&&!!part.trim()&&<button type="button" disabled={!voice.prefs||switching||['starting','recording','transcribing'].includes(voice.phase)} onClick={()=>void voice.play(part)} title="朗读"><Icon name="speaker"/>朗读</button>}
          {finalPart&&!user&&message.selected&&message.user_message_id===lastUser?.id&&terminal(message)&&message.finish_reason!=='image'&&<button disabled={!!active||!boot?.key_status.configured} onClick={()=>void send(message.user_message_id!)}><Icon name="sync"/> {message.state==='failed'?'重试':'重新生成'}</button>}
          {part&&terminal(message)&&<button type="button" aria-label="复制消息" title="复制消息" onClick={()=>void copyMessage(id,part)}><Icon name="copy"/>{copied===id?'已复制':'复制'}</button>}
          {finalPart&&user&&nativeAvailable&&terminal(message)&&<button type="button" disabled={collected===message.id} onClick={()=>void collectSharedMemory(message.id)}>{collected===message.id?'已收录':'收录共同回忆'}</button>}
         </div>
        </div>
        {user&&<span className="user-avatar" aria-label="你的头像"><Icon name="persona"/></span>}
       </article>;
      });
     })}</div>
     {variants>0&&<button className="variant-toggle" onClick={()=>setShowHistory(!showHistory)}>{showHistory?'收起历史回复':`查看历史回复（${variants}）`}</button>}<div ref={bottom}/>
    </div>
    <ChatComposer key={conversation} field={input} draft={drafts[conversation]??''} name={persona?.name} personaId={persona?.id} images={images[conversation]??[]}
     videoFile={videoDraft?.persona===boot?.active_persona_id?videoDraft?.file:undefined} videoStatus={videoStatus}
     onRemoveVideo={()=>setVideoDraft(undefined)}
     onImages={images=>setImages(old=>({...old,[conversation]:images}))}
     onVideo={file=>{if(boot?.active_persona_id&&!videoStatus)setVideoDraft({persona:boot.active_persona_id,file});}}
     connected={connected} disabled={!connected||!conversation||loading||switching||!!videoStatus} configured={!!boot?.key_status.configured}
     canSend={canSend} mobile={mobile} voice={voice} recording={!switching}
     generation={active?{started:active.started,elsewhere:active.conversation!==conversation}:undefined}
     onEdit={text=>setDrafts(old=>({...old,[conversation]:text}))} onSend={(imageConsent,videoConsent)=>void send(undefined,imageConsent,videoConsent)}
     onDefer={deferUntil?()=>{
      setWaitingNotes(old=>({...old,[conversation]:{text:drafts[conversation],after:deferUntil}}));
      setDrafts(old=>({...old,[conversation]:''}));
     }:undefined}
     waitingNote={waitingNote?{text:waitingNote.text,sendNow:sendWaitingNote,restore:()=>{
      if(drafts[conversation]?.trim())return;
      setDrafts(old=>({...old,[conversation]:waitingNote.text}));
      removeWaitingNote();
     }}:undefined}
     onGenerateImage={()=>void send(undefined,false,false,undefined,true)} onStop={()=>void stopCurrent()} onConfigure={()=>openSettings('api')} onSettings={()=>openSettings('voice')}/>
   </section>{!mobile&&!hasCharacterRoom&&<CompanionRail boot={boot} data={currentCompanion} scene={scene}/>}</div>}
  </main>
  </div>
  <MobileNav page={page} onSelect={destination=>{if(destination==='more'){setDrawer(v=>!v);return;}navigate(destination);}}/>
 </div>;
}
class AppErrorBoundary extends Component<{children:ReactNode},{failed:boolean}> {
 state={failed:false};
 static getDerivedStateFromError(){return {failed:true};}
 render(){
  if(this.state.failed){
   return <main className="settings-content"><section className="settings-card" role="alert">
    <h1>聊天界面暂时无法显示</h1>
    <p>重新载入界面后可以继续使用已保存的聊天。</p>
    <button onClick={()=>window.location.reload()}>重新载入</button>
   </section></main>;
  }
  return this.props.children;
 }
}
installButtonMotion();
createRoot(document.getElementById('root')!,{onCaughtError:()=>{}}).render(<StrictMode><AppErrorBoundary><App/></AppErrorBoundary></StrictMode>);
