use super::MEMBERS;
use crate::{Error, Result, chat::TokenUsage, storage::Store};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Default)]
pub struct ModelMeter {
    pub requests: u32,
    pub tokens: Option<TokenUsage>,
    pub cache_hit_tokens: Option<i64>,
    pub cache_miss_tokens: Option<i64>,
    pub reasoning_tokens: Option<i64>,
}

impl ModelMeter {
    pub fn record(&mut self, usage: &Value) -> Result<()> {
        let tokens: TokenUsage = serde_json::from_value(usage.clone())?;
        tokens.validate()?;
        let hit = nonnegative(&usage["prompt_cache_hit_tokens"], tokens.prompt_tokens)?;
        let miss = nonnegative(&usage["prompt_cache_miss_tokens"], tokens.prompt_tokens)?;
        if hit
            .zip(miss)
            .is_some_and(|(a, b)| a + b != tokens.prompt_tokens)
        {
            return Err(Error::Invalid("cache token counts"));
        }
        self.reasoning_tokens = nonnegative(
            &usage["completion_tokens_details"]["reasoning_tokens"],
            tokens.completion_tokens,
        )?;
        self.cache_hit_tokens = hit;
        self.cache_miss_tokens = miss;
        self.tokens = Some(tokens);
        Ok(())
    }

    pub fn combine(&mut self, later: Self) {
        if self.requests == 0 {
            *self = later;
            return;
        }
        if later.requests == 0 {
            return;
        }
        self.requests += later.requests;
        self.tokens = self
            .tokens
            .as_ref()
            .zip(later.tokens)
            .map(|(a, b)| TokenUsage {
                prompt_tokens: a.prompt_tokens + b.prompt_tokens,
                completion_tokens: a.completion_tokens + b.completion_tokens,
                total_tokens: a.total_tokens + b.total_tokens,
            });
        self.cache_hit_tokens = sum(self.cache_hit_tokens, later.cache_hit_tokens);
        self.cache_miss_tokens = sum(self.cache_miss_tokens, later.cache_miss_tokens);
        self.reasoning_tokens = sum(self.reasoning_tokens, later.reasoning_tokens);
    }
}

fn nonnegative(value: &Value, max: i64) -> Result<Option<i64>> {
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_i64()
        .filter(|n| (0..=max).contains(n))
        .map(Some)
        .ok_or(Error::Invalid("usage detail"))
}

fn sum(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    a.zip(b).map(|(x, y)| x + y)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelPrice {
    pub model_id: String,
    pub currency: String,
    pub hit_micros_per_million: i64,
    pub miss_micros_per_million: i64,
    pub output_micros_per_million: i64,
}

fn read_price(db: &Connection, model: &str) -> Result<Option<ModelPrice>> {
    Ok(db.query_row("SELECT model_id,currency,hit_micros_per_million,miss_micros_per_million,output_micros_per_million FROM companion_deepseek_prices WHERE model_id=?1",[model],
        |r|Ok(ModelPrice{model_id:r.get(0)?,currency:r.get(1)?,hit_micros_per_million:r.get(2)?,miss_micros_per_million:r.get(3)?,output_micros_per_million:r.get(4)?})).optional()?)
}

pub(crate) struct UsageRecord<'a> {
    pub id: &'a str,
    pub persona: &'a str,
    pub task: Option<&'a str>,
    pub key: &'a str,
    pub model: &'a str,
    pub purpose: &'a str,
    pub activity: &'a str,
    pub now: i64,
}

pub(crate) fn record_usage(
    db: &Connection,
    record: UsageRecord<'_>,
    meter: &ModelMeter,
) -> Result<()> {
    if let Some(tokens) = &meter.tokens {
        tokens.validate()?;
    }
    let price = read_price(db, record.model)?;
    let cost = price
        .as_ref()
        .zip(meter.tokens.as_ref())
        .and_then(|(p, t)| {
            let (hit, miss) = match (meter.cache_hit_tokens, meter.cache_miss_tokens) {
                (Some(hit), _) => (hit, t.prompt_tokens - hit),
                (_, Some(miss)) => (t.prompt_tokens - miss, miss),
                _ if p.hit_micros_per_million == p.miss_micros_per_million
                    || t.prompt_tokens == 0 =>
                {
                    (0, t.prompt_tokens)
                }
                _ => return None,
            };
            i64::try_from(
                (i128::from(hit) * i128::from(p.hit_micros_per_million)
                    + i128::from(miss) * i128::from(p.miss_micros_per_million)
                    + i128::from(t.completion_tokens) * i128::from(p.output_micros_per_million))
                    / 1_000_000,
            )
            .ok()
        });
    let currency = price.as_ref().map_or("unknown", |p| p.currency.as_str());
    let snapshot = price
        .as_ref()
        .map(|p| json!({"configured_rate":p, "estimate":cost.is_some()}))
        .unwrap_or_else(|| json!({}));
    db.execute(
        "INSERT OR IGNORE INTO api_usage_records(id,profile_id,persona_id,task_id,request_key,provider,model_id,purpose,activity,created_at_ms,model_requests,input_tokens,output_tokens,cache_hit_tokens,cache_miss_tokens,reasoning_tokens,cost_micros,currency,usage_state,price_snapshot_json)
         VALUES(?1,(SELECT profile_id FROM personas WHERE id=?2),?2,?3,?4,'deepseek',?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
        params![record.id,record.persona,record.task,record.key,record.model,record.purpose,record.activity,record.now,
            meter.requests.min(8),meter.tokens.as_ref().map(|t|t.prompt_tokens),meter.tokens.as_ref().map(|t|t.completion_tokens),
            meter.cache_hit_tokens,meter.cache_miss_tokens,meter.reasoning_tokens,cost,currency,
            if meter.tokens.is_some(){"measured"}else{"unknown"},snapshot.to_string()],
    )?;
    Ok(())
}

impl Store {
    pub fn save_model_price(&self, price: &ModelPrice) -> Result<()> {
        if !matches!(
            price.model_id.as_str(),
            "deepseek-flash" | "deepseek-v4-pro"
        ) || !matches!(price.currency.as_str(), "CNY" | "USD")
            || [
                price.hit_micros_per_million,
                price.miss_micros_per_million,
                price.output_micros_per_million,
            ]
            .into_iter()
            .any(|n| !(0..=10_000_000_000).contains(&n))
        {
            return Err(Error::Invalid("model price"));
        }
        self.conn.execute("INSERT INTO companion_deepseek_prices VALUES(?1,?2,?3,?4,?5) ON CONFLICT(model_id) DO UPDATE SET currency=excluded.currency,hit_micros_per_million=excluded.hit_micros_per_million,miss_micros_per_million=excluded.miss_micros_per_million,output_micros_per_million=excluded.output_micros_per_million",params![price.model_id,price.currency,price.hit_micros_per_million,price.miss_micros_per_million,price.output_micros_per_million])?;
        Ok(())
    }

    pub(crate) fn model_meter_summary(&self, person: &str, now: i64) -> Result<Value> {
        let prices = ["deepseek-flash", "deepseek-v4-pro"]
            .into_iter()
            .map(|id| read_price(&self.conn, id))
            .collect::<Result<Vec<_>>>()?;
        let mut query=self.conn.prepare(&format!(
            "SELECT coalesce(nullif(u.activity,''), u.purpose),u.provider,u.currency,sum(u.model_requests),
                sum(u.usage_state='measured'),sum(u.input_tokens),sum(u.output_tokens),sum(u.cache_hit_tokens),
                sum(u.cache_miss_tokens),sum(u.reasoning_tokens),sum(u.cost_micros),sum(u.cost_micros IS NULL),
                sum(CASE WHEN (u.currency='CNY' AND u.cost_micros>=1000000) OR (u.currency='USD' AND u.cost_micros>=150000) THEN 1 ELSE 0 END)
             FROM api_usage_records u
             WHERE u.persona_id IN ({MEMBERS}) AND u.created_at_ms BETWEEN ?2-86400000 AND ?2 GROUP BY 1,2,3"
        ))?;
        let rows=query.query_map(params![person,now],|r|Ok(json!({
            "purpose":r.get::<_,String>(0)?,"provider":r.get::<_,String>(1)?,"currency":r.get::<_,String>(2)?,
            "requests":r.get::<_,i64>(3)?,"measured_turns":r.get::<_,i64>(4)?,"input":r.get::<_,Option<i64>>(5)?,
            "output":r.get::<_,Option<i64>>(6)?,"cache_hit":r.get::<_,Option<i64>>(7)?,"cache_miss":r.get::<_,Option<i64>>(8)?,
            "reasoning":r.get::<_,Option<i64>>(9)?,"estimated_micros":r.get::<_,Option<i64>>(10)?,
            "unknown_cost_turns":r.get::<_,i64>(11)?,"high_estimate_turns":r.get::<_,i64>(12)?,
        })))?.collect::<std::result::Result<Vec<_>,_>>()?;
        Ok(json!({"period":"last_24_hours","rows":rows,"prices":prices}))
    }
}
