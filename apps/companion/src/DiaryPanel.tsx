import { useCallback, useEffect, useId, useMemo, useState } from 'react';
import type { ChatFailure, CompanionSnapshot, DiaryChange, DiaryEntry, DiaryKind, DiarySource, LifeTimelineEvent } from '@deepseek/contracts';
import { Confirmation } from './Confirmation';
import { Art, Icon } from './OceanDesign';
import { diary, failure, native, runtimeMode } from './native';

const labels: Record<DiaryKind, string> = { chat: '真实聊天', tool: '已完成的工具活动', virtual: '虚拟生活演绎' };
const dateLabel = (date: number) => new Date(date).toLocaleDateString('zh-CN', { month: 'long', day: 'numeric', weekday: 'short' });
const timeLabel = (date: number) => new Date(date).toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit' });
const localDate = (time: number) => {
  const date = new Date(time);
  return new Date(time - date.getTimezoneOffset() * 60_000).toISOString().slice(0, 10);
};

interface Props {
  personaId: string;
  snapshot: CompanionSnapshot | null;
  onError: (error: ChatFailure | null) => void;
  onRefresh: () => Promise<void>;
  onSource?: (id: string) => void;
  initialEntry?: LifeTimelineEvent;
}

export function DiaryPanel({ personaId, snapshot, onError, onRefresh, onSource, initialEntry }: Props) {
  const dateId = useId();
  const [mode, setMode] = useState<'timeline' | 'calendar'>(initialEntry?'calendar':'timeline');
  const [query, setQuery] = useState('');
  const [date, setDate] = useState(initialEntry?localDate(initialEntry.at_ms):'');
  const [kind, setKind] = useState('');
  const [mood, setMood] = useState('');
  const [favorites, setFavorites] = useState(false);
  const [rows, setRows] = useState<DiaryEntry[]>([]);
  const [expanded, setExpanded] = useState<string | null>(initialEntry?.source_id??null);
  const [evidence, setEvidence] = useState<{ id: string; value: DiarySource } | null>(null);
  const [deleting, setDeleting] = useState<DiaryEntry | null>(null);
  const [notice, setNotice] = useState('');
  const [busy, setBusy] = useState(false);
  const local = runtimeMode === 'native';
  const preferences = snapshot?.persona_id === personaId ? snapshot.preferences : null;

  const search = useMemo(() => {
    const from = date && mode === 'calendar' ? new Date(date + 'T00:00:00') : null;
    const until = from ? new Date(from.getFullYear(), from.getMonth(), from.getDate() + 1) : null;
    return { query, from_ms: from?.getTime() ?? null, until_ms: until?.getTime() ?? null };
  }, [date, mode, query]);

  const reload = useCallback(() => diary.list(personaId, search), [personaId, search]);
  useEffect(() => {
    if (!local || !personaId) return;
    let current = true;
    const update = () => void reload()
      .then(value => { if (current) setRows(value); })
      .catch(e => { if (current) onError(failure(e)); });
    const debounce = window.setTimeout(update, 160);
    const period = window.setInterval(update, 15_000);
    return () => { current = false; window.clearTimeout(debounce); window.clearInterval(period); };
  }, [local, personaId, reload, onError]);

  async function perform(action: () => Promise<void>, then?: () => void) {
    setBusy(true);
    setNotice('');
    onError(null);
    try {
      await action();
      then?.();
      setRows(await reload());
    } catch (error) {
      onError(failure(error));
    } finally {
      setBusy(false);
    }
  }

  function edit(entry: DiaryEntry, change: DiaryChange) {
    void perform(() => diary.change(personaId, entry.id, change));
  }
  function setting(key: 'diary_enabled' | 'diary_sync', value: boolean) {
    if (!preferences) return;
    void perform(async () => {
      await native.saveCompanionPreferences(personaId, { ...preferences, [key]: value });
      await onRefresh();
    }, () => setNotice('日记设置已保存。'));
  }

  async function exportEntries() {
    const content = await diary.export(personaId, search);
    const file = new File([content], `DeepSeek-Niang-日记-${localDate(Date.now())}.json`, { type: 'application/json' });
    if (navigator.canShare?.({ files: [file] })) {
      try {
        await navigator.share({ files: [file] });
        setNotice('已打开系统导出选项。');
        return;
      } catch (error) {
        if (error instanceof DOMException && error.name === 'AbortError') return;
      }
    }
    const url = URL.createObjectURL(file);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = file.name;
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 15_000);
    setNotice('已发起 JSON 文件下载。也可以选择复制备份。');
  }

  const moods = [...new Set(rows.map(row => row.mood).filter(Boolean))];
  const visible = rows.filter(row => (!kind || row.source_kind === kind) && (!mood || row.mood === mood) && (!favorites || row.favorite));
  return <div className="diary-notebook">
    <div className="diary-header">
      <div><h3><Icon name="book"/> 她的日记本</h3><p>从她的视角记录聊过的话题、做过的事和虚拟生活。</p></div>
      <Art name="thinking" className="diary-art"/>
    </div>
    {!local && <p className="field-help">请在 Windows 或 Android 客户端打开日记本。</p>}
    <div className="button-row">
      <button className="primary" disabled={!local || busy} onClick={() => void perform(
        () => diary.request(personaId), () => setNotice('已请求写日记。有合适素材时，在线电脑主机或未配对的前台手机会生成日记。')
      )}>请她写一篇</button>
      <button disabled={!local || busy || !rows.length} onClick={() => void perform(exportEntries)}>导出 JSON</button>
      <button disabled={!local || busy || !rows.length} onClick={() => void perform(async () => {
        await navigator.clipboard.writeText(await diary.export(personaId, search));
        setNotice('JSON 备份已复制，可以粘贴后另存为文件。');
      })}>复制备份</button>
    </div>
    {notice && <p className="notice" role="status">{notice}</p>}
    <details className="diary-privacy">
      <summary>生成与同步权限</summary>
      <label className="check-row"><input type="checkbox" disabled={!local || !preferences || busy} checked={preferences?.diary_enabled ?? false}
        onChange={e => setting('diary_enabled', e.target.checked)}/>有合适的记录时自动写日记</label>
      <label className="check-row"><input type="checkbox" disabled={!local || !preferences || busy} checked={preferences?.diary_sync ?? false}
        onChange={e => setting('diary_sync', e.target.checked)}/>与已配对设备同步日记</label>
      <p className="field-help">默认保存在本机。生成与引用时，DeepSeek 接收完成当前请求所需的相关资料。生成使用陪伴设置中的后台 Token 额度。</p>
      <p className="field-help">开启同步后，新日记可传到已配对设备，已有日记可逐篇加入同步。已同步的内容可以在两端删除。</p>
    </details>
    <div className="diary-filters">
      <div className="button-row diary-view" aria-label="日记视图">
        <button aria-pressed={mode === 'timeline'} onClick={() => setMode('timeline')}>时间轴</button>
        <button aria-pressed={mode === 'calendar'} onClick={() => { setDate(localDate(Date.now())); setMode('calendar'); }}>日历</button>
      </div>
      {mode === 'calendar' && <label htmlFor={dateId}>日记日期<input id={dateId} type="date" value={date} onChange={e => setDate(e.target.value)}/></label>}
      <label>搜索日记<input type="search" maxLength={160} value={query} onChange={e => setQuery(e.target.value)}/></label>
      <details className="diary-more-filters">
        <summary>按来源、心情或收藏筛选</summary>
        <div className="two-fields">
          <label>内容来源<select value={kind} onChange={e => setKind(e.target.value)}>
            <option value="">全部来源</option>{Object.entries(labels).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select></label>
          <label>心情<select value={mood} onChange={e => setMood(e.target.value)}>
            <option value="">全部心情</option>{moods.map(value => <option key={value}>{value}</option>)}
          </select></label>
        </div>
        <label className="check-row"><input type="checkbox" checked={favorites} onChange={e => setFavorites(e.target.checked)}/>仅显示收藏</label>
      </details>
    </div>
    {local && !visible.length && <p className="diary-empty">{rows.length ? '当前筛选没有匹配的日记。' : '这段时间还没有日记。'}</p>}
    <div className="diary-timeline">
      {visible.map((entry, index) => <div key={entry.id}>
        {(!index || localDate(entry.created_at_ms) !== localDate(visible[index - 1].created_at_ms)) &&
          <h4><time dateTime={localDate(entry.created_at_ms)}>{dateLabel(entry.created_at_ms)}</time></h4>}
        <article className="memory diary-card">
          <div className="diary-entry-heading"><div>
            <h5>{entry.title}</h5>
            <small>{timeLabel(entry.created_at_ms)} · {labels[entry.source_kind]}{entry.mood && ` · ${entry.mood}`}</small>
          </div><button aria-pressed={entry.favorite} disabled={busy} onClick={() => edit(entry, { favorite: !entry.favorite })}>{entry.favorite ? '取消收藏' : '收藏'}</button></div>
          <p className={expanded === entry.id ? 'diary-copy' : 'diary-copy diary-preview'}>{entry.body}</p>
          <button aria-expanded={expanded === entry.id} onClick={() => {
            setEvidence(null);
            setExpanded(expanded === entry.id ? null : entry.id);
          }}>{expanded === entry.id ? '收起' : '查看全文与权限'}</button>
          {expanded === entry.id && <div className="diary-details">
            {entry.source_label && <p>{entry.source_label}{entry.source_local_date && ` · 生活日期 ${entry.source_local_date}`}</p>}
            {entry.virtual_interest && <p>她的虚拟兴趣 · {entry.virtual_interest}</p>}
            <button disabled={busy} onClick={() => void diary.source(personaId, entry.id).then(value => setEvidence({ id: entry.id, value })).catch(e => onError(failure(e)))}>核对原始记录</button>
            {evidence?.id === entry.id && <div className="diary-evidence">
              {evidence.value.chat_id && onSource && <button onClick={() => onSource(evidence.value.chat_id!)}>查看来源聊天</button>}
              {evidence.value.excerpt && <blockquote>{evidence.value.excerpt}</blockquote>}
              {evidence.value.video_url && <button onClick={() => void navigator.clipboard.writeText(evidence.value.video_url!).then(
                () => setNotice('已复制原始视频链接。'), e => onError(failure(e))
              )}>复制来源链接</button>}
              {evidence.value.related.map(item => <div key={item.id}><strong>{item.shared ? '共同回忆' : '相关记忆'}</strong>
                <p>{item.text}</p>{item.chat_id && onSource && <button onClick={() => onSource(item.chat_id!)}>查看相关聊天</button>}</div>)}
              {!evidence.value.chat_id && !evidence.value.excerpt && !evidence.value.video_url && <p>这篇日记的主要来源在本机不可用。</p>}
            </div>}
            <label className="check-row"><input type="checkbox" disabled={busy} checked={entry.allow_chat}
              onChange={e => edit(entry, { allow_chat: e.target.checked })}/>允许在聊天中引用</label>
            <label className="check-row"><input type="checkbox" disabled={busy} checked={entry.allow_proactive}
              onChange={e => edit(entry, { allow_proactive: e.target.checked })}/>允许她主动提起</label>
            {entry.shared_at_ms && <small>已主动分享 · {dateLabel(entry.shared_at_ms)}</small>}
            <div className="button-row">
              {preferences?.diary_sync && !entry.sync_allowed &&
                <button disabled={busy} onClick={() => edit(entry, { sync_allowed: true })}>加入双端同步</button>}
              <button className="danger" disabled={busy} onClick={() => setDeleting(entry)}>删除日记</button>
            </div>
          </div>}
        </article>
      </div>)}
    </div>
    {deleting && <Confirmation title="删除这篇日记？" body={<p>《{deleting.title}》将从日记本移除，聊天检索和主动分享也会停止引用。已开启同步的设备将在下次连接时收到删除记录。</p>}
      cancelLabel="保留日记" confirmLabel="删除日记" danger busy={busy} onCancel={() => setDeleting(null)} onConfirm={() => void perform(
        () => diary.change(personaId, deleting.id, { delete: true }),
        () => { setDeleting(null); setExpanded(null); setNotice('日记已删除。'); }
      )}/>}
  </div>;
}
