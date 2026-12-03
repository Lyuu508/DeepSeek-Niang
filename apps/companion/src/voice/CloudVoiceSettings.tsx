import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { Icon } from '../OceanDesign';
import { runtimeMode } from '../native';
import { voiceError } from './api';
import type { VoiceController } from './useVoice';

type Settings = { provider: 'doubao'; endpoint: string; model: string; voice_id: string; speaker_id: string };
type Binding = { enabled: boolean; voice_id: string; auto: boolean };
type Status = { settings: Settings; binding: Binding; configured: boolean };

export function CloudVoiceSettings({ persona, voice }: { persona: string; voice: VoiceController }) {
  const [value, setValue] = useState<Status>();
  const [secret, setSecret] = useState('');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState('');
  const [saved, setSaved] = useState(false);
  const [dirty, setDirty] = useState(false);

  useEffect(() => {
    if (runtimeMode !== 'native') return;
    let current = true;
    void invoke<Status>('cloud_voice_status', { persona })
      .then(status => { if (current) setValue(status); })
      .catch(error => { if (current) setProblem(voiceError(error)); });
    return () => { current = false; };
  }, [persona]);

  async function save(remove = false) {
    if (!value || busy) return;
    setBusy(true);
    setProblem('');
    setSaved(false);
    try {
      setValue(await invoke<Status>('cloud_voice_save', {
        persona, settings: value.settings, binding: remove ? { ...value.binding, enabled: false, auto: false } : value.binding,
        key: remove ? null : secret.trim() || null, deleteKey: remove,
      }));
      setSaved(true);
      setDirty(false);
    } catch (error) { setProblem(voiceError(error)); }
    finally { setSecret(''); setBusy(false); }
  }
  function settings(update: Partial<Settings>) {
    setValue(current => current && { ...current, settings: { ...current.settings, ...update } });
    setSaved(false);
    setDirty(true);
  }
  function binding(update: Partial<Binding>) {
    setValue(current => current && { ...current, binding: { ...current.binding, ...update } });
    setSaved(false);
    setDirty(true);
  }

  return <section className="settings-card cloud-voice-settings" aria-label="豆包语音">
    <div className="card-heading"><span className="card-icon"><Icon name="voice"/></span><div>
      <h2>火山引擎 · 豆包语音</h2><p>使用火山引擎的语音合成 API 朗读回复。</p>
    </div></div>
    {value ? <form onSubmit={event => { event.preventDefault(); void save(); }}>
      <div className="two-fields">
        <label>豆包语音资源<select value={value.settings.model} disabled={busy} onChange={event => settings({ model: event.target.value })}>
          <option value="seed-tts-2.0">豆包语音合成 2.0</option>
          <option value="seed-icl-2.0">豆包声音复刻 2.0</option>
        </select></label>
        <label>默认音色 ID<input value={value.settings.voice_id} required maxLength={160}
          onChange={event => settings({ voice_id: event.target.value.trim() })}/></label>
        <label>当前人格的音色 ID<input value={value.binding.voice_id} maxLength={160}
          onChange={event => binding({ voice_id: event.target.value.trim() })} placeholder="留空使用默认音色"/></label>
        <label>豆包语音 API Key<input type="password" value={secret} autoComplete="off" maxLength={2048}
          placeholder={value.configured ? '已保存在系统凭据中' : '填写火山引擎控制台的 API Key'}
          onChange={event => { setSecret(event.target.value); setSaved(false); setDirty(true); }}/></label>
      </div>
      <label className="check-row"><input type="checkbox" checked={value.binding.enabled}
        onChange={event => binding({ enabled: event.target.checked, ...(event.target.checked ? {} : {auto:false}) })}/><span>为当前人格启用豆包语音朗读</span></label>
      <label className="check-row"><input type="checkbox" checked={value.binding.auto} disabled={!value.binding.enabled}
        onChange={event => binding({ auto: event.target.checked })}/><span>收到新回复后自动朗读</span></label>
      <p className="field-help">启用后，待朗读的文本会发给火山引擎。音色 ID 与资源须在火山引擎控制台可用。麦克风转写仍在设备上完成。</p>
      <div className="button-row">
        <button className="primary" disabled={busy}>保存豆包语音配置</button>
        <button type="button" disabled={busy || dirty || !value.configured || !value.binding.enabled || voice.phase !== 'idle'}
          onClick={() => void voice.play('你好，今天想聊些什么？')}>试听</button>
        {value.configured && <button type="button" disabled={busy} onClick={() => void save(true)}>删除语音密钥</button>}
      </div>
      {saved && <p role="status">已保存豆包语音配置。</p>}
    </form> : !problem && <p className="field-help">{runtimeMode === 'native' ? '正在读取语音配置…' : '在原生应用中配置语音 API 和音色。'}</p>}
    {problem && <p className="inline-error" role="alert">{problem}</p>}
  </section>;
}
