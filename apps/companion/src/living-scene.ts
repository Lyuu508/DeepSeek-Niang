import type { CompanionSnapshot, LifeTime } from '@deepseek/contracts';
import { moodArt, type CharacterArt } from './OceanDesign';

export type SceneFocus = 'replying' | 'speaking' | 'chatting' | null;
export type SceneLocation = 'middle' | 'window' | 'desk' | 'bed';
export type SceneLight = 'day' | 'evening' | 'night';
export type ScenePose = CharacterArt | 'reading' | 'lying';

const deskActivities = new Set(['study', 'read', 'organize', 'recall', 'interest', 'create', 'journal', 'share', 'video', 'music']);
const focusLabels = { replying: '正在回复', speaking: '正在朗读', chatting: '和你聊天' };
const locations: Record<SceneLocation, string> = { middle: '房间中央', window: '窗边', desk: '书桌', bed: '休息区' };

export interface SceneView {
  location: SceneLocation;
  place: string;
  pose: ScenePose;
  activity: string;
  status: string;
  timedLight: SceneLight;
  time: LifeTime | undefined;
  focus: SceneFocus;
  busyUntil: string | null;
  readyForNote: boolean;
}

export function sceneLight(time: LifeTime | undefined): SceneLight {
  if (!time) return 'day';
  if (time.local_minute < 360 || time.local_minute >= 1260) return 'night';
  return time.local_minute >= 1020 ? 'evening' : 'day';
}

export function describeScene(data: CompanionSnapshot | null, focus: SceneFocus, useTime: boolean): SceneView {
  const life = data?.life;
  const phase = life?.rhythm?.phase;
  const time = life?.rhythm?.time;
  const enabled = data?.preferences.life_enabled !== false;
  const running = enabled && life?.current?.state === 'running' ? life.current : null;
  const sleeping = enabled && phase === 'sleeping';
  const waking = enabled && phase === 'briefly_awake';
  const resting = sleeping || waking || running?.kind === 'rest' || running?.kind === 'sleep';
  const busyUntil = sleeping || waking ? `sleep/${life?.rhythm?.active_sleep?.id ?? 'current'}` :
    running && !['wait', 'wake'].includes(running.kind) ? `activity/${running.id}` : null;
  const status = !data ? '等候生活记录' : !enabled ? '虚拟生活已关闭' :
    life?.host_online ? '虚拟生活' : life?.host_device_id || phase === 'sleeping' ? '最近生活记录' : '等候生活记录';
  const activity = focus ? focusLabels[focus] : sleeping ? '虚拟睡眠' : waking ? '短暂醒来' :
    running?.label ?? (!enabled ? '虚拟生活已关闭' : life?.host_online ? '空闲' : '等待状态更新');
  const location: SceneLocation = focus ? 'middle' : resting ? 'bed' :
    running && deskActivities.has(running.kind) ? 'desk' : 'window';
  const expression = moodArt(data);
  let pose: ScenePose = 'portrait-half';
  if (!focus) {
    if (resting) pose = 'lying';
    else if (location === 'desk') pose = 'reading';
    else if (!['avatar-chibi', 'sleeping'].includes(expression)) pose = expression;
  }
  return {
    location, place: locations[location], pose, activity, status,
    timedLight: useTime ? sceneLight(time) : 'day', time, focus,
    busyUntil,
    readyForNote: Boolean(data && (!enabled || life?.host_online) && !sleeping && !waking),
  };
}
