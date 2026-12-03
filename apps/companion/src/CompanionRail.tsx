import type { Bootstrap, CompanionSnapshot } from '@deepseek/contracts';
import { Art, Icon } from './OceanDesign';
import { Avatar } from './Avatar';
import { rhythmLabel } from './RhythmCard';

export function CompanionRail({boot, data}: {boot: Bootstrap | null; data: CompanionSnapshot | null}) {
  const persona = boot?.personas.find(item => item.id === boot.active_persona_id);
  const affection = data?.relationship.affection;
  const life = data?.life;
  const rhythm = life?.rhythm;
  const activity = rhythm?.phase === 'sleeping'
    ? '虚拟睡眠'
    : life?.host_online && life.current?.state === 'running'
      ? life.current.label
      : life?.host_online ? '空闲' : '等待状态更新';

  return <section className="companion-panel companion-rail" aria-label="当前人格资料">
    <div className="companion-showcase">
      {persona?.is_builtin !== false
        ? <Art name="portrait-half" className="showcase-portrait" eager/>
        : <div className="showcase-custom"><Avatar persona={persona}/></div>}
    </div>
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
  </section>;
}
