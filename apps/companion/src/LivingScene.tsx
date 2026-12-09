import { useEffect, useId, useRef, useState, type PointerEvent, type ReactNode } from 'react';
import type { Persona } from '@deepseek/contracts';
import { Avatar } from './Avatar';
import { Art, Icon, artUrl } from './OceanDesign';
import type { SceneView } from './living-scene';
import './living-scene.css';

const roomImage = '/branding/life-scenes/room-';
const timeKey = 'deepseek.life.scene';
const motionKey = 'deepseek.life.scene.motion';

export function useSceneAppearance() {
  const [timed, setTimed] = useState(() => localStorage.getItem(timeKey) !== 'off');
  const [motion, setMotion] = useState(() => localStorage.getItem(motionKey) !== 'off');
  return {
    timed, motion,
    changeTime(enabled: boolean) {
      setTimed(enabled);
      localStorage.setItem(timeKey, enabled ? 'on' : 'off');
    },
    changeMotion(enabled: boolean) {
      setMotion(enabled);
      localStorage.setItem(motionKey, enabled ? 'on' : 'off');
    },
  };
}

export type SceneAppearance = ReturnType<typeof useSceneAppearance>;

function Portrait() {
  const source = artUrl('portrait-half');
  return <div className="scene-puppet" aria-hidden="true">
    <img className="scene-puppet-body" src={source} alt="" draggable={false}/>
    <div className="scene-puppet-head">
      <img src={source} alt="" draggable={false}/>
      <span className="scene-eyelid scene-eye-left"/>
      <span className="scene-eyelid scene-eye-right"/>
      <span className="scene-mouth"/>
    </div>
  </div>;
}

export function SceneStage({ view, persona, motion, children }: {
  view: SceneView; persona?: Persona; motion: boolean; children?: ReactNode;
}) {
  const stage = useRef<HTMLDivElement>(null);
  const [onscreen, setOnscreen] = useState(false);
  const [pageVisible, setPageVisible] = useState(() => !document.hidden);
  useEffect(() => {
    const target = stage.current;
    if (!target) return;
    const updateVisibility = () => setPageVisible(!document.hidden);
    const observer = new IntersectionObserver(([entry]) => setOnscreen(entry.isIntersecting));
    observer.observe(target);
    document.addEventListener('visibilitychange', updateVisibility);
    return () => {
      observer.disconnect();
      document.removeEventListener('visibilitychange', updateVisibility);
    };
  }, []);

  function followPointer(event: PointerEvent<HTMLDivElement>) {
    if (!motion || !onscreen || !pageVisible || event.pointerType !== 'mouse') return;
    const target = event.currentTarget;
    const bounds = target.getBoundingClientRect();
    target.style.setProperty('--scene-look-x', ((event.clientX - bounds.left) / bounds.width * 2 - 1).toFixed(3));
    target.style.setProperty('--scene-look-y', ((event.clientY - bounds.top) / bounds.height * 2 - 1).toFixed(3));
  }

  return <div ref={stage} className="life-scene-stage" data-location={view.location} data-light={view.timedLight}
    data-focus={view.focus ?? undefined} data-motion={motion && onscreen && pageVisible ? 'on' : 'off'}
    data-pose={view.pose} onPointerMove={followPointer} onPointerLeave={event => {
      event.currentTarget.style.removeProperty('--scene-look-x');
      event.currentTarget.style.removeProperty('--scene-look-y');
    }}>
    <div className="life-scene-room" aria-hidden="true">
      <img className="life-room-day" src={`${roomImage}day.webp`} alt="" draggable={false}/>
      <img className="life-room-night" src={`${roomImage}night.webp`} alt="" draggable={false}/>
    </div>
    <div className="life-scene-character">
      <div className="life-scene-pose" key={view.pose}>
        {persona?.is_builtin === false ? <Avatar persona={persona}/> :
          view.pose === 'portrait-half' ? <Portrait/> : <Art name={view.pose} eager/>}
      </div>
    </div>
    {children}
  </div>;
}

interface SceneReply { id: string; text: string }

export interface ChatSceneProps {
  view: SceneView;
  persona?: Persona;
  motion: boolean;
  reply: SceneReply | undefined;
  onOpenReply: (id: string) => void;
  onOpenRoom: () => void;
}

export function ChatScene({ view, persona, motion, reply, onOpenReply, onOpenRoom, compact = false, phone }: ChatSceneProps & {
  compact?: boolean;
  phone?: { expanded: boolean; id: string };
}) {
  const [expanded, setExpanded] = useState(true);
  const id = useId();
  return <section className={`chat-character-scene${compact ? ' chat-character-compact' : ''}`}
    aria-label="聊天角色场景" hidden={phone ? !phone.expanded : undefined} id={phone?.id}>
    {compact && !phone && <div className="chat-scene-toolbar">
      <button type="button" aria-expanded={expanded} aria-controls={id} onClick={() => setExpanded(value => !value)}>
        <Icon name="persona"/>角色
      </button>
      <span>{view.activity}{view.status === '最近生活记录' && !view.focus && ' · 最近记录'}</span>
      <button type="button" onClick={onOpenRoom} aria-label="打开生活场景"><Icon name="sofa"/></button>
    </div>}
    <div id={id} hidden={compact && !phone && !expanded}>
      <SceneStage view={view} persona={persona} motion={motion}>
        {(!compact || phone) && <button type="button" className="chat-scene-open" onClick={onOpenRoom} aria-label={phone ? '打开生活场景' : undefined}>
          <Icon name="sofa"/>{!phone && '生活场景'}
        </button>}
        {phone && <span className="chat-scene-activity">{view.activity}{view.status === '最近生活记录' && !view.focus && ' · 最近记录'}</span>}
        {reply?.text ? <button type="button" className="scene-reply" aria-label="查看角色回复原文" onClick={() => onOpenReply(reply.id)}>
          <span>{reply.text}</span>
        </button> : view.focus === 'replying' && <div className="scene-reply scene-reply-wait" aria-label="角色正在回复">
          <span className="typing" aria-hidden="true"><i/><i/><i/></span>
        </div>}
      </SceneStage>
    </div>
  </section>;
}

export function LivingSceneCard({ view, persona, appearance }: { view: SceneView; persona?: Persona; appearance: SceneAppearance }) {
  const time = view.time;
  return <section className="settings-card living-scene-card" aria-label="生活场景">
    <SceneStage view={view} persona={persona} motion={appearance.motion}/>
    <div className="living-scene-information">
      <h1><Icon name="sofa"/>生活场景</h1>
      <div className="scene-current">
        <span>{view.status}</span>
        <strong>{view.activity}</strong>
        <p>{view.place}{time && <> · <time dateTime={new Date(time.utc_ms).toISOString()}>{time.day_period} {time.local_time.slice(0, 5)}</time></>}</p>
      </div>
      <div className="scene-options" aria-label="场景显示">
        <label className="check-row"><input type="checkbox" checked={appearance.motion} onChange={event => appearance.changeMotion(event.currentTarget.checked)}/>角色动效</label>
        <label className="check-row"><input type="checkbox" checked={appearance.timed} onChange={event => appearance.changeTime(event.currentTarget.checked)}/>光线随时段变化</label>
      </div>
    </div>
  </section>;
}
