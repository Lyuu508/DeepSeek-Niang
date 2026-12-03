import type {LifeSnapshot, VirtualRhythm} from '@deepseek/contracts';
import {Icon} from './OceanDesign';

export function lifeDuration(ms:number|null|undefined):string {
 if(ms==null)return '尚无记录';
 const minutes=Math.floor(Math.max(ms,0)/60000);
 const hours=Math.floor(minutes/60);
 return hours ? hours+' 小时 '+minutes%60+' 分钟' : minutes+' 分钟';
}

export function lifeTime(value:number|null|undefined,zone?:string,offset=0):string {
 if(value==null)return '尚无记录';
 const options:Intl.DateTimeFormatOptions={month:'numeric',day:'numeric',hour:'2-digit',minute:'2-digit',hour12:false};
 if(zone==='configured-offset')return new Date(value+offset*60000).toLocaleString('zh-CN',{...options,timeZone:'UTC'});
 return new Date(value).toLocaleString('zh-CN',{...options,timeZone:zone});
}

export function rhythmLabel(rhythm:VirtualRhythm|undefined) {
 switch(rhythm?.phase){
  case 'sleeping':return '虚拟睡眠';
  case 'briefly_awake':return '聊天后短暂醒来';
  case 'awake':return '清醒';
  default:return '等待开始';
 }
}

export function RhythmCard({life,compact=false,scene=false}:{life:LifeSnapshot;compact?:boolean;scene?:boolean}) {
 const rhythm=life.rhythm;
 if(!rhythm)return null;
 const {time,active_sleep:sleep}=rhythm;
 const date=(value:number|null|undefined)=>lifeTime(value,time.zone,time.utc_offset_minutes);
 const period=time.local_minute<360||time.local_minute>=1260?'night':time.local_minute>=1020?'evening':'day';
 return <section className={compact?'rhythm-card rhythm-compact':'settings-card rhythm-card'} data-scene={scene?period:undefined} aria-label="虚拟生物钟">
  <header className="rhythm-header">
   <span className="rhythm-icon"><Icon name={sleep?'moon':'sun'}/></span>
   <div>
    <h2>{rhythmLabel(rhythm)}</h2>
    <time dateTime={new Date(time.utc_ms).toISOString()}>{time.local_date} · {time.day_period} {time.local_time.slice(0,5)}</time>
   </div>
   <span className="badge">{life.host_online?'执行节点在线':'最近记录'}</span>
  </header>
  {sleep?<p className="rhythm-summary">已睡 {lifeDuration(rhythm.slept_ms)} · 预计 {date(sleep.expected_end_at_ms)} 起床</p>:
   <p className="rhythm-summary">{life.current?.state==='running'?life.current.label:rhythm.phase==='awake'?'空闲 · 清醒 '+lifeDuration(rhythm.awake_ms):'运行后会记录虚拟作息'}</p>}
  {rhythm.energy!=null&&<div className="rhythm-meters">
   {([['精力',rhythm.energy],['疲劳',rhythm.fatigue],['困倦',rhythm.drowsiness]] as const).map(([label,value])=><div key={label}><span>{label} <strong>{value??'—'}</strong></span><progress aria-label={'虚拟'+label} value={value??0} max={100}/></div>)}
  </div>}
  {!compact&&rhythm.phase!=='unstarted'&&<dl className="rhythm-history">
   <div><dt>今日起床</dt><dd>{date(rhythm.woke_today_at_ms)}</dd></div>
   <div><dt>上次入睡</dt><dd>{date(rhythm.last_sleep_started_at_ms)}</dd></div>
   <div><dt>最近一次睡眠</dt><dd>{lifeDuration(rhythm.last_sleep_ms)}</dd></div>
   <div><dt>{sleep?'预计起床':'预计再评估休息'}</dt><dd>{date(sleep?sleep.expected_end_at_ms:rhythm.consider_rest_at_ms)}</dd></div>
  </dl>}
 </section>;
}
