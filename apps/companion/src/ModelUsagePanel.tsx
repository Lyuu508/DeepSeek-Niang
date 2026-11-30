import { useState } from 'react';
import type { ChatFailure, ModelPrice, ModelUsage } from '@deepseek/contracts';
import { failure, runtimeMode, saveModelPrice } from './native';

const purposes: Record<string, string> = {
  chat: '普通聊天', memory_tool: '多轮记忆检索', life: '旧版虚拟生活', memory: '旧版记忆',
  diary: '日记与自我整理', proactive: '主动聊天',
};
const amount = (value: number | null, currency: string) => value == null ? '未知' :
  new Intl.NumberFormat('zh-CN', { style: 'currency', currency, maximumFractionDigits: 6 }).format(value / 1e6);

export function ModelUsagePanel({ usage, onError, onRefresh }: {
  usage: ModelUsage; onError: (error: ChatFailure | null) => void; onRefresh: () => Promise<void>;
}) {
  const [model, setModel] = useState('deepseek-flash');
  const [draft, setDraft] = useState<Partial<ModelPrice>>({});
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState(false);
  const saved = usage.prices.find(item => item?.model_id === model);
  const price = { ...saved, ...draft, model_id: model };
  const fields = [
    ['hit_micros_per_million', '缓存命中输入'],
    ['miss_micros_per_million', '缓存未命中输入'],
    ['output_micros_per_million', '输出'],
  ] as const;

  return <section className="settings-card">
    <h2>模型调用与估算费用</h2>
    <p className="field-help">最近 24 小时。Token 来自提供商返回的用量，费用按本机配置的价格估算。</p>
    {usage.rows.length ? <ul className="usage-summary-list">{usage.rows.map(row =>
      <li key={[row.purpose, row.provider, row.currency].join('/')}>
        <strong>{purposes[row.purpose] ?? row.purpose}</strong>
        <p>{row.requests} 次请求 · 输入 {row.input ?? '未知'} · 输出 {row.output ?? '未知'}</p>
        <small>缓存命中 {row.cache_hit ?? '未知'} · 未命中 {row.cache_miss ?? '未知'} · 推理 {row.reasoning ?? '未知'}</small>
        <p>估算 {amount(row.estimated_micros, row.currency)}{row.unknown_cost_turns > 0 && ` · ${row.unknown_cost_turns} 笔费用未知`}</p>
        {row.high_estimate_turns > 0 && <p className="inline-error">{row.high_estimate_turns} 笔调用的估算费用较高。</p>}
      </li>)}</ul> : <p>这段时间没有模型用量记录。</p>}
    <details>
      <summary>配置 DeepSeek 计价</summary>
      <form onSubmit={event => {
        event.preventDefault();
        setBusy(true);
        setNotice(false);
        onError(null);
        void saveModelPrice(price as ModelPrice).then(async () => {
          await onRefresh();
          setDraft({});
          setNotice(true);
        }).catch(e => onError(failure(e))).finally(() => setBusy(false));
      }}>
        <div className="two-fields">
          <label>模型<select value={model} onChange={e => { setModel(e.target.value); setDraft({}); setNotice(false); }}>
            <option value="deepseek-flash">DeepSeek V4 Flash</option><option value="deepseek-v4-pro">DeepSeek V4 Pro</option>
          </select></label>
          <label>计价币种<select value={price.currency ?? 'CNY'} onChange={e => setDraft(old => ({ ...old, currency: e.target.value as ModelPrice['currency'] }))}>
            <option value="CNY">CNY</option><option value="USD">USD</option>
          </select></label>
        </div>
        <div className="two-fields">{fields.map(([key, name]) =>
          <label key={key}>{name} / 百万 Token<input type="number" required min={0} max={10000} step="0.000001"
            value={price[key] === undefined ? '' : price[key] / 1e6}
            onChange={e => setDraft(old => ({ ...old, currency: price.currency ?? 'CNY', [key]: e.target.value === '' ? undefined : Math.round(Number(e.target.value) * 1e6) }))}/></label>
        )}</div>
        <button className="primary" disabled={busy || runtimeMode !== 'native' || fields.some(([key]) => price[key] === undefined)}>保存计价</button>
        {notice && <small role="status">新计价会用于后续调用。</small>}
      </form>
    </details>
  </section>;
}
