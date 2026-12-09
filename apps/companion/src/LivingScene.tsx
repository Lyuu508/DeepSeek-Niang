import { useEffect, useRef, useState, type PointerEvent, type ReactNode } from 'react';
import { Art, Icon, artUrl } from './OceanDesign';
import type { SceneView } from './living-scene';
import './living-scene.css';

const roomImage = '/branding/life-scenes/room-';
const readingImage = '/branding/life-scenes/reading.webp';
const lyingImage = '/branding/life-scenes/lying.webp';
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

function ReadingPose() {
  return <div className="scene-reading" aria-hidden="true">
    <img className="scene-reading-body" src={readingImage} alt="" draggable={false}/>
    <img className="scene-reading-head" src={readingImage} alt="" draggable={false}/>
  </div>;
}

function SceneStage({ view, motion, children }: {
  view: SceneView; motion: boolean; children?: ReactNode;
}) {
  const stage = useRef<HTMLDivElement>(null);
  const frame = useRef(0);
  const heldLook = useRef(0);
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
      cancelAnimationFrame(frame.current);
      clearTimeout(heldLook.current);
      document.removeEventListener('visibilitychange', updateVisibility);
    };
  }, []);

  function followPointer(event: PointerEvent<HTMLDivElement>) {
    if (!motion || !onscreen || !pageVisible) return;
    const target = event.currentTarget;
    const { clientX, clientY } = event;
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      const bounds = target.getBoundingClientRect();
      target.style.setProperty('--scene-look-x', ((clientX - bounds.left) / bounds.width * 2 - 1).toFixed(3));
      target.style.setProperty('--scene-look-y', ((clientY - bounds.top) / bounds.height * 2 - 1).toFixed(3));
    });
  }

  function resetLook() {
    cancelAnimationFrame(frame.current);
    stage.current?.style.removeProperty('--scene-look-x');
    stage.current?.style.removeProperty('--scene-look-y');
  }

  return <div ref={stage} className="life-scene-stage" data-location={view.location} data-light={view.timedLight}
    data-focus={view.focus ?? undefined} data-motion={motion && onscreen && pageVisible ? 'on' : 'off'}
    data-pose={view.pose} onPointerMove={event => {if (event.pointerType === 'mouse') followPointer(event);}}
    onPointerLeave={event => {if (event.pointerType === 'mouse') resetLook();}}
    onPointerDown={event => {
      if (event.pointerType !== 'touch' || (event.target as HTMLElement).closest('button')) return;
      followPointer(event);
      clearTimeout(heldLook.current);
      heldLook.current = window.setTimeout(resetLook, 1500);
    }}>
    <div className="scene-world" aria-hidden="true">
      <div className="life-scene-room">
        <img className="life-room-day" src={`${roomImage}day.webp`} alt="" draggable={false}/>
        <img className="life-room-night" src={`${roomImage}night.webp`} alt="" draggable={false}/>
      </div>
      <div className="life-scene-character">
        <div className="life-scene-pose" key={view.pose}>
          {view.pose === 'portrait-half' ? <Portrait/> : view.pose === 'reading' ? <ReadingPose/> :
            view.pose === 'lying' ? <img className="scene-lying" src={lyingImage} alt="" draggable={false}/> :
              <Art name={view.pose} eager/>}
        </div>
      </div>
    </div>
    {children}
  </div>;
}

interface SceneReply { id: string; text: string }

export interface ChatSceneProps {
  view: SceneView;
  motion: boolean;
  reply: SceneReply | undefined;
  onOpenReply: (id: string) => void;
  onOpenRoom: () => void;
  history: { id: string; expanded: boolean; toggle: () => void; unread?: boolean };
  status: ReactNode;
}

export function ChatScene({ view, motion, reply, onOpenReply, onOpenRoom, history, status }: ChatSceneProps) {
  return <section className="chat-character-scene" aria-label="聊天角色场景">
    <SceneStage view={view} motion={motion}>
      {reply?.text ? <button type="button" className="scene-reply" aria-label="查看角色回复原文" onClick={() => onOpenReply(reply.id)}>
        <span>{reply.text}</span>
      </button> : view.focus === 'replying' && <div className="scene-reply scene-reply-wait" aria-label="角色正在回复">
        <span className="typing" aria-hidden="true"><i/><i/><i/></span>
      </div>}
    </SceneStage>
    <div className="room-hud">
      <nav className="room-hud-actions" aria-label="房间操作">
        <button type="button" aria-label="生活场景" title="生活场景" onClick={onOpenRoom}><Icon name="sofa"/><span>生活场景</span></button>
        <button type="button" aria-label="聊天记录" title="聊天记录" aria-expanded={history.expanded}
          aria-controls={history.id} onClick={history.toggle}>
          <Icon name="chat"/><span>聊天记录</span>{history.unread&&!history.expanded&&<i className="room-unread" aria-label="有新消息"/>}
        </button>
      </nav>
      <span className="room-activity">{view.activity}{view.status === '最近生活记录' && !view.focus && ' · 最近记录'}</span>
      {status}
    </div>
  </section>;
}

export function LivingSceneCard({ view, appearance }: { view: SceneView; appearance: SceneAppearance }) {
  const time = view.time;
  return <section className="settings-card living-scene-card" aria-label="生活场景">
    <SceneStage view={view} motion={appearance.motion}/>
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
