import type { Bootstrap, CompanionSnapshot } from '@deepseek/contracts';
import { Icon } from './OceanDesign';
import { BondDimensions, MoodDisplay } from './RelationshipDisplay';
import { rhythmLabel } from './RhythmCard';
import { ChatScene, type ChatSceneProps } from './LivingScene';

export function CompanionRail({boot, data, scene}: {boot: Bootstrap | null; data: CompanionSnapshot | null; scene: ChatSceneProps}) {
  const persona = boot?.personas.find(item => item.id === boot.active_persona_id);
  const affection = data?.relationship.affection;
  const mood = data?.mood;
  const moodStarted = mood?.started_at_ms == null ? undefined : new Date(mood.started_at_ms);
  const life = data?.life;
  const rhythm = life?.rhythm;
  const activity = scene.view.status === '最近生活记录' && !scene.view.focus
    ? `${scene.view.activity} · 最近记录` : scene.view.activity;

  return <section className="companion-panel companion-rail" aria-label="当前人格资料" tabIndex={0}>
    <ChatScene {...scene}/>
    <div className="companion-overview">
      <h2>{persona?.name ?? 'DeepSeek娘'}</h2>
      <div className="affection-line">
        <span><Icon name="bond"/>好感度</span>
        {affection !== undefined && <progress aria-label="当前好感度" value={affection} max={100000}/>}
        <strong>{affection === undefined ? '—' : (affection / 1000).toFixed(1) + ' / 100'}</strong>
      </div>
      <dl>
        <div><dt><Icon name={rhythm?.phase === 'sleeping' ? 'moon' : 'sun'}/>清醒状态</dt><dd>{rhythm ? rhythmLabel(rhythm) : '—'}</dd></div>
        <div><dt><Icon name="pulse"/>精力</dt><dd>{rhythm?.energy == null ? '—' : rhythm.energy + ' / 100'}</dd></div>
        <div><dt><Icon name="star"/>当前活动</dt><dd>{activity}</dd></div>
      </dl>
    </div>
    <section className="companion-rail-details" aria-label="心情与关系">
      <MoodDisplay data={data} persona={persona}/>
      {mood && <div className="rail-mood-record">
        <p>心情强度 <strong>{(mood.intensity_milli / 10).toFixed(0)}%</strong></p>
        <p className="field-help">
          {moodStarted && <><time dateTime={moodStarted.toISOString()}>{moodStarted.toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit', hour12: false })}</time> · </>}
          {mood.source}
        </p>
      </div>}
      <BondDimensions bond={data?.relationship}/>
    </section>
  </section>;
}
