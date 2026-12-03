import {useEffect,useState} from 'react';
import type {ChatFailure,LifeDiary,LifeSnapshot,LifeTimelineEvent} from '@deepseek/contracts';
import {failure,native} from './native';
import {lifeDuration,lifeTime} from './RhythmCard';

const labels:Record<string,string>={virtual_activity:'虚拟活动',virtual:'虚拟作息',inferred:'离线推算',tool:'实际工具记录',chat:'聊天',diary:'日记',share:'主动分享',memory:'记忆'};
const actionLabels:Record<string,string>={chat:'查看来源聊天',diary:'查看这篇日记',tool:'打开视频中心',share:'查看主动消息',memory:'查看相关记忆'};

export function LifeTimeline({life,personaId,onError,onSource}:{life:LifeSnapshot;personaId:string;onError:(e:ChatFailure|null)=>void;onSource?:(entry:LifeTimelineEvent)=>void}){
 const today=life.rhythm?.time.local_date??(life.diary&&new Date(life.diary.day*86400000).toISOString().slice(0,10));
 const yesterday=life.rhythm?.time.yesterday??(life.diary&&new Date((life.diary.day-1)*86400000).toISOString().slice(0,10));
 const [date,setDate]=useState('');
 const [saved,setSaved]=useState<{date:string;diary:LifeDiary}|null>(null);
 const [failedDate,setFailedDate]=useState('');
 useEffect(()=>{
  if(!date||date===today)return;
  let current=true;
  const day=Math.floor(Date.parse(date+'T00:00:00Z')/86400000);
  void native.lifeDiary(personaId,day).then(diary=>{
   if(current){setSaved({date,diary});setFailedDate('');}
  },error=>{if(current){setFailedDate(date);onError(failure(error));}});
  return()=>{current=false;};
 },[date,today,personaId,onError]);
 const diary=!date||date===today?life.diary:saved?.date===date?saved.diary:undefined;
 const events=diary?.timeline??diary?.events??[];
 const when=(value:number)=>lifeTime(value,diary?.zone,diary?.timezone_offset_minutes);
 return <section className="settings-card" aria-label="生活时间轴">
  <div className="card-heading"><h2>生活时间轴</h2><span className="badge">{diary?.zone==='configured-offset'?'本地时区':diary?.zone??'本地记录'}</span></div>
  <div className="life-date-controls">
   <button aria-pressed={!date||date===today} onClick={()=>setDate('')}>今天</button>
   <button aria-pressed={Boolean(date&&date===yesterday)} disabled={!yesterday} onClick={()=>setDate(yesterday??'')}>昨天</button>
   <input aria-label="生活时间轴日期" type="date" max={today} value={date||today||''} onChange={event=>setDate(event.target.value)}/>
  </div>
  {diary?events.length?<ol className="life-timeline">{events.map(entry=><li key={entry.id}>
   <time dateTime={new Date(entry.at_ms).toISOString()}>{when(entry.at_ms)}</time>
   <details>
    <summary><span className="badge">{labels[entry.source_kind]??'记录'}</span>{entry.text}</summary>
    {entry.recorded_at_ms!=null&&entry.recorded_at_ms!==entry.at_ms&&<p>写入于 {when(entry.recorded_at_ms)}</p>}
    {actionLabels[entry.source_kind]&&onSource&&<button onClick={()=>onSource(entry)}>{actionLabels[entry.source_kind]}</button>}
    <small>记录编号 {entry.source_id}</small>
   </details>
  </li>)}</ol>:<p>这一天还没有记录。</p>:<p role="status">{date&&failedDate===date?'读取该日期失败。':date?'正在读取这一天…':'尚无生活记录。'}</p>}
  {!!life.rhythm?.history.length&&<details><summary>近七次睡眠记录</summary><ul className="evidence-list">{life.rhythm.history.map(sleep=><li key={sleep.id}>
   <time dateTime={new Date(sleep.started_at_ms).toISOString()}>{lifeTime(sleep.started_at_ms,life.rhythm?.time.zone,life.rhythm?.time.utc_offset_minutes)}</time>
   <p>{sleep.kind==='nap'?'虚拟午睡':'虚拟睡眠'} · {sleep.ended_at_ms==null?'尚未结束':lifeDuration(sleep.ended_at_ms-sleep.started_at_ms)}{sleep.end_reason==='inferred'?' · 离线推算':''}</p>
  </li>)}</ul></details>}
 </section>;
}
