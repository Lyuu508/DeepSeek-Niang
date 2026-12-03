import { useState } from 'react';
import type { Bootstrap, ChatFailure, ChatSettings } from '@deepseek/contracts';
import { DialogueFields } from './DialogueFields';
import { Icon } from './OceanDesign';
import { failure, native, nativeAvailable } from './native';

export function PersonaChatSettings({ boot, onRefresh, onError, onClose }: {
  boot: Bootstrap; onRefresh: () => Promise<void>; onError: (error: ChatFailure | null) => void; onClose: () => void;
}) {
  const [settings, setSettings] = useState<ChatSettings>(boot.settings);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');
  function change<K extends keyof ChatSettings>(name: K, value: ChatSettings[K]) {
    setNotice('');
    setSettings(previous => ({...previous, [name]:value}));
  }
  async function save() {
    if (busy) return;
    setBusy(true);
    setNotice('');
    onError(null);
    try {
      await native.saveSettings(boot.active_persona_id, settings);
      await onRefresh();
      setNotice('聊天与人设设置已保存，新消息将使用这些设置。');
    } catch (error) {
      onError(failure(error));
    } finally {
      setBusy(false);
    }
  }
  return (
  <form className="persona-chat-editor" aria-label="聊天与人设" onSubmit={event=>{event.preventDefault();void save();}}>
   <section className="settings-card"><div className="card-heading"><span className="card-icon"><Icon name="persona"/></span><div><h2>聊天与人设</h2><p>保留稳定的基础性格，称呼和表达由你调整。</p></div></div>
    <div className="two-fields"><div><label htmlFor="character-name">角色名称</label><input id="character-name" value={settings.character_name} maxLength={32} disabled={!nativeAvailable||busy} onChange={e=>change('character_name',e.target.value)}/></div><div><label htmlFor="user-title">如何称呼你</label><input id="user-title" value={settings.user_title} maxLength={32} disabled={!nativeAvailable||busy} onChange={e=>change('user_title',e.target.value)}/></div></div>
    <label htmlFor="personality">人物性格</label><textarea id="personality" className="personality" value={settings.personality} maxLength={3000} disabled={!nativeAvailable||busy} onChange={e=>change('personality',e.target.value)}/>
    <p className="field-help">关系阶段与未过期情绪参与聊天上下文。可在「关系与日常」查看来源和设置。</p>
    <DialogueFields value={settings.dialogue} disabled={!nativeAvailable||busy} onChange={value=>change('dialogue',value)}/>
   </section>
    <section className="settings-card"><div className="card-heading"><span className="card-icon"><Icon name="pulse"/></span><div><h2>生成偏好</h2><p>新消息使用保存后的配置。</p></div></div>
    <div className="two-fields"><div><label htmlFor="model">模型</label><select id="model" value={settings.model} disabled={!nativeAvailable||busy} onChange={e=>change('model',e.target.value)}><option value="deepseek-flash">DeepSeek Flash</option><option value="deepseek-v4-pro">DeepSeek V4 Pro</option></select></div><div><label htmlFor="max-tokens">单次最大输出 Token</label><input id="max-tokens" type="number" min={256} max={8192} step={256} disabled={!nativeAvailable||busy} value={settings.max_tokens} onChange={e=>change('max_tokens',Number(e.target.value))}/></div><div><label htmlFor="temperature">表达温度 · {settings.temperature.toFixed(1)}</label><input id="temperature" type="range" min={0} max={2} step={.1} disabled={!nativeAvailable||busy} value={settings.temperature} onChange={e=>change('temperature',Number(e.target.value))}/></div><div><label htmlFor="timeout">请求超时（秒）</label><input id="timeout" type="number" min={15} max={300} disabled={!nativeAvailable||busy} value={settings.timeout_seconds} onChange={e=>change('timeout_seconds',Number(e.target.value))}/></div></div>
    <label className="check-row"><input type="checkbox" checked={settings.include_history} disabled={!nativeAvailable||busy} onChange={e=>change('include_history',e.target.checked)}/><span>发送当前人格的近期上下文</span></label>
    <button type="button" className="quiet-button" onClick={()=>change('history_turns',6)}>节省 Token：近期 6 轮 + 按需找回旧聊</button><label htmlFor="history-turns">最多保留轮数</label><input id="history-turns" type="number" min={1} max={40} value={settings.history_turns} disabled={!nativeAvailable||busy||!settings.include_history} onChange={e=>change('history_turns',Number(e.target.value))}/>
    <p className="field-help">发送范围为人设、本次输入与当前人格的近期聊天；不会上传整个数据库或其他人格；旧聊天与长期记忆按话题共用固定检索预算，可在陪伴设置关闭。</p>
    <div className="button-row"><button className="primary" disabled={!nativeAvailable||busy}>{busy?'保存中…':'保存聊天设置'}</button><button type="button" disabled={busy} onClick={onClose}>返回人格列表</button></div>{notice&&<p role="status">{notice}</p>}
   </section>
  </form>
  );
}
