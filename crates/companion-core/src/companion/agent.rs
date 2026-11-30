use super::{MEMBERS, excerpt, intelligence::DAY_MS, memory, recall, stable_id};
use crate::{Error, Result, storage::Store};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(crate) const ARCHIVE_PREFIX: &str = "archive/";

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSource {
    #[default]
    All,
    History,
    Memories,
    Shared,
    Events,
    Interests,
    Diary,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EvidenceQuery {
    pub query: String,
    pub source: EvidenceSource,
    pub from_ms: Option<i64>,
    pub until_ms: Option<i64>,
    pub related: bool,
}

impl EvidenceQuery {
    pub fn validate(&self) -> Result<()> {
        if self.query.chars().count() > 160
            || recall::sensitive(&self.query)
            || [self.from_ms, self.until_ms]
                .into_iter()
                .flatten()
                .any(|t| !(0..=crate::event::MAX_CLOCK).contains(&t))
            || self
                .from_ms
                .zip(self.until_ms)
                .is_some_and(|(start, end)| start >= end)
        {
            return Err(Error::Invalid("evidence query"));
        }
        Ok(())
    }
}

fn in_range(query: &EvidenceQuery, at: i64) -> bool {
    query.from_ms.is_none_or(|from| at >= from) && query.until_ms.is_none_or(|until| at < until)
}

fn matches_query(text: &str, query: &str) -> bool {
    let folded = memory::normalized(text);
    let needle = memory::normalized(query);
    needle.is_empty()
        || folded.contains(&needle)
        || recall::terms(query)
            .iter()
            .filter(|term| folded.contains(*term))
            .take(2)
            .count()
            >= 2
}

#[derive(Serialize)]
struct Evidence {
    kind: &'static str,
    id: String,
    at_ms: i64,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    event: Option<Value>,
}

impl Store {
    pub fn lookup_agent_evidence(
        &self,
        persona: &str,
        query: &EvidenceQuery,
        include_history: bool,
        exclude_message: Option<&str>,
        budget: usize,
    ) -> Result<Value> {
        crate::persona::owner_exists(&self.conn, persona, &self.profile_id)?;
        query.validate()?;
        let settings = self.companion_preferences(persona)?;
        let budget = budget
            .min(settings.memory_budget_bytes.saturating_mul(2))
            .min(10_000);
        if !settings.memory_context || !settings.memory_tools {
            return Ok(json!({"items":[],"state":"permission_disabled"}));
        }
        let mut items = Vec::new();
        let wanted = |source| query.source == source || query.source == EvidenceSource::All;
        if wanted(EvidenceSource::Memories)
            || matches!(
                query.source,
                EvidenceSource::Shared | EvidenceSource::Events
            )
        {
            let mut ids = BTreeSet::new();
            let hits = self.retrieve_companion_memories(persona, &query.query, 12, 6000)?;
            for hit in hits {
                ids.insert(hit.id);
            }
            let managed = self.managed_memories(persona)?;
            let mut associations = BTreeSet::new();
            if query.related {
                let mut links = self.conn.prepare("SELECT CASE WHEN from_memory_id=?1 THEN to_memory_id ELSE from_memory_id END FROM memory_relations WHERE (from_memory_id=?1 OR to_memory_id=?1) AND relation='observed_topic' ORDER BY to_memory_id LIMIT 6")?;
                for id in ids.iter().take(4) {
                    for linked in links.query_map([id], |r| r.get::<_, String>(0))? {
                        associations.insert(linked?);
                    }
                }
            }
            for m in managed {
                if !m.api_allowed
                    || recall::sensitive(&m.text)
                    || (!settings.archive_recollection
                        && m.source_kind == "chat"
                        && self.is_archive_memory(&m.id)?)
                    || matches!(
                        m.context.state,
                        super::intelligence::MemoryState::Dismissed
                            | super::intelligence::MemoryState::Superseded
                    )
                    || !in_range(query, m.context.occurred_at_ms)
                    || exclude_message.is_some_and(|id| m.source_message_id.as_deref() == Some(id))
                    || (query.source == EvidenceSource::Shared && !m.context.shared_story)
                    || (query.source == EvidenceSource::Events && !m.context.is_event)
                {
                    continue;
                }
                let is_match = ids.contains(&m.id) || matches_query(&m.text, &query.query);
                if !is_match && !associations.contains(&m.id) {
                    continue;
                }
                let kind = if !is_match {
                    "topically_related"
                } else if m.context.shared_story {
                    "shared_memory"
                } else {
                    "saved_memory"
                };
                items.push(Evidence {
                    kind,
                    id: m.id,
                    at_ms: m.context.occurred_at_ms,
                    text: excerpt(&m.text, 300),
                    origin: m.source_message_id,
                    event: m
                        .context
                        .is_event
                        .then(|| json!({"state":m.context.state,"due_at_ms":m.context.due_at_ms})),
                });
            }
        }
        if wanted(EvidenceSource::History) && include_history {
            let archive = self.search_archive(
                persona,
                recall::ArchiveWindow {
                    query: &query.query,
                    from: query.from_ms,
                    to: query.until_ms,
                    only_user: true,
                },
                &[],
                budget,
                10,
            )?;
            for row in archive {
                if exclude_message == Some(row.message_id.as_str()) {
                    continue;
                }
                items.push(Evidence {
                    kind: "observed_user_chat",
                    id: row.message_id,
                    at_ms: row.recorded_at_ms.unwrap_or(0),
                    text: row.text,
                    origin: None,
                    event: None,
                });
            }
        }
        if wanted(EvidenceSource::Diary) {
            for entry in self.search_diary_evidence(persona, query)? {
                items.push(Evidence {
                    kind: "persona_diary_reflection",
                    id: entry.id,
                    at_ms: entry.created_at_ms,
                    text: excerpt(&entry.body, 420),
                    origin: Some(entry.source_id),
                    event: Some(json!({"evidence_kind":entry.source_kind,"title":entry.title})),
                });
            }
        }
        if wanted(EvidenceSource::Interests) && query.source == EvidenceSource::Interests {
            return Ok(
                json!({"persona_virtual_interests":self.persona_interest_evidence(persona)?}),
            );
        }
        if query.source == EvidenceSource::All {
            // A few hits of each type should survive even when thousands of chat rows match.
            items.sort_by_key(|item| match item.kind {
                "shared_memory" | "saved_memory" => 0,
                "observed_user_chat" => 1,
                "persona_diary_reflection" => 2,
                _ => 3,
            });
        }
        let mut seen = BTreeSet::new();
        let mut used = 64;
        let mut output = Vec::new();
        for i in items {
            if !seen.insert(memory::normalized(&i.text)) {
                continue;
            }
            let bytes = serde_json::to_vec(&i)?.len() + 1;
            if used + bytes <= budget {
                output.push(i);
                used += bytes;
            }
            if output.len() >= 16 {
                break;
            }
        }
        Ok(
            json!({"items":output,"provenance":"chat quotes and saved evidence; persona diary contains virtual reflections, not user facts"}),
        )
    }

    pub(crate) fn is_archive_memory(&self, id: &str) -> Result<bool> {
        Ok(self.conn.query_row("SELECT EXISTS(SELECT 1 FROM companion_memory_meta WHERE memory_id=?1 AND topic_key LIKE 'archive/%')",[id],|r|r.get(0))?)
    }

    /// Store one observed old quote and corroborated topical links. No model call.
    pub fn reflect_on_archive(&mut self, now: i64) -> Result<()> {
        for persona in self.personas()? {
            let p = &persona.id;
            let settings = self.companion_preferences(p)?;
            if !settings.archive_recollection
                || !settings.memory_context
                || !self.persona_settings(p)?.include_history
                || self.require_life_authority(p).is_err()
            {
                continue;
            }
            let last = self
                .conn
                .query_row(
                    "SELECT last_checked_ms FROM companion_reflections WHERE persona_id=?1",
                    [p],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?;
            if last.is_some_and(|at| !(6 * 3_600_000..).contains(&now.saturating_sub(at))) {
                continue;
            }
            let sources = self.search_archive(
                p,
                recall::ArchiveWindow {
                    query: "",
                    from: Some(now.saturating_sub(60 * DAY_MS)),
                    to: Some(now.saturating_sub(2 * DAY_MS)),
                    only_user: true,
                },
                &[],
                5000,
                12,
            )?;
            let picked = sources.into_iter().find(|s| relatable_detail(&s.text));
            let Some(source) = picked else {
                self.conn.execute("INSERT INTO companion_reflections VALUES(?1,?2,NULL,0) ON CONFLICT(persona_id) DO UPDATE SET last_checked_ms=excluded.last_checked_ms",params![p,now])?;
                continue;
            };
            let id = stable_id("archive-reflection", &source.message_id);
            let related = self.retrieve_companion_memories(p, &source.text, 8, 3500)?;
            let at = source.recorded_at_ms.unwrap_or(now);
            let tx = self.conn.transaction()?;
            let owner: String = tx.query_row("SELECT c.persona_id FROM conversation_personas c JOIN messages m ON c.conversation_id=m.conversation_id WHERE m.id=?1", [&source.message_id],|r|r.get(0))?;
            let topic = format!("{ARCHIVE_PREFIX}{}", source.message_id);
            if !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM memories WHERE id=?1)",
                [&id],
                |r| r.get::<_, bool>(0),
            )? {
                memory::write(
                    &tx,
                    &self.device_id,
                    &owner,
                    &id,
                    &source.text,
                    "episodic",
                    520,
                    false,
                    true,
                    Some(&source.message_id),
                    "chat",
                    &topic,
                    at,
                    false,
                )?;
                super::intelligence::save_context(
                    &tx,
                    &id,
                    &owner,
                    &super::intelligence::MemoryContext {
                        occurred_at_ms: at,
                        confidence_milli: 740,
                        recall_allowed: true,
                        ..Default::default()
                    },
                )?;
            }
            let terms = recall::terms(&source.text);
            let mut links = 0;
            for other in related {
                let same_owner:bool = tx.query_row(&format!("SELECT EXISTS(SELECT 1 FROM memories WHERE id=?2 AND persona_id IN ({MEMBERS}))"), params![p,other.id], |r|r.get(0))?;
                let target = memory::normalized(&other.text);
                if same_owner
                    && other.id != id
                    && terms
                        .iter()
                        .filter(|term| target.contains(*term))
                        .take(3)
                        .count()
                        == 3
                {
                    links += tx.execute("INSERT OR IGNORE INTO memory_relations VALUES(?1,?2,'observed_topic',(SELECT version_event_id FROM memories WHERE id=?1))",params![id,other.id])?;
                }
            }
            tx.execute("INSERT INTO companion_reflections VALUES(?1,?2,?3,?4) ON CONFLICT(persona_id) DO UPDATE SET last_checked_ms=excluded.last_checked_ms,source_message_id=excluded.source_message_id,linked_count=excluded.linked_count",params![p,now,source.message_id,links as i64])?;
            tx.commit()?;
        }
        Ok(())
    }

    pub(crate) fn agent_activity(&self, persona: &str) -> Result<Value> {
        Ok(self.conn.query_row("SELECT last_checked_ms,source_message_id,linked_count FROM companion_reflections WHERE persona_id=?1", [persona], |r|Ok(json!({
            "last_checked_ms":r.get::<_,i64>(0)?,"source_message_id":r.get::<_,Option<String>>(1)?,"linked_count":r.get::<_,i64>(2)?,
        }))).optional()?.unwrap_or(Value::Null))
    }
}

fn relatable_detail(text: &str) -> bool {
    (9..=160).contains(&text.chars().count())
        && !text.trim_end().ends_with(['?', '？'])
        && ![
            "已经完成",
            "做完了",
            "取消了",
            "不再",
            "不想聊",
            "别提",
            "忘掉",
            "不喜欢了",
            "已经改成",
        ]
        .iter()
        .any(|word| text.contains(word))
        && [
            "我喜欢",
            "我最近",
            "我刚",
            "我今天",
            "我以前",
            "我上次",
            "上周",
            "我平时",
            "一起",
            "我玩",
            "爱吃",
            "我爱",
            "昨天",
        ]
        .iter()
        .any(|word| text.contains(word))
}
