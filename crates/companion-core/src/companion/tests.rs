use super::*;
use crate::{
    chat::{StartChat, TokenUsage},
    event::Entity,
};
use memory::MemoryEdit;

#[test]
fn sleep_goal_is_recalled_then_replaced_without_losing_provenance() {
    let mut store = Store::open(":memory:").unwrap();
    let persona = store.profile_id.clone();
    let source = chat(&mut store, &persona, "我以后尽量十二点前睡觉。");
    let goal = store.managed_memories(&persona).unwrap().remove(0);
    assert!(goal.context.is_event);
    assert_eq!(goal.source_message_id.as_deref(), Some(source.as_str()));
    assert_eq!(
        store
            .retrieve_companion_memories(&persona, "昨晚又三点睡了", 2, 1500)
            .unwrap()[0]
            .id,
        goal.id
    );
    chat(&mut store, &persona, "昨晚又三点睡了。");
    assert_eq!(store.managed_memories(&persona).unwrap().len(), 1);
    chat(&mut store, &persona, "我现在已经改成晚上十一点睡了。");
    let rows = store.managed_memories(&persona).unwrap();
    assert_eq!(
        rows.iter()
            .find(|row| row.id == goal.id)
            .unwrap()
            .context
            .state,
        intelligence::MemoryState::Superseded
    );
    let recall = store
        .retrieve_companion_memories(&persona, "最近的作息", 4, 2000)
        .unwrap();
    assert_eq!(recall.len(), 1);
    assert!(recall[0].text.contains("晚上十一点"));
    assert!(
        !serde_json::to_string(
            &store
                .companion_context(&persona, &ChatSettings::default())
                .unwrap()
        )
        .unwrap()
        .contains("十二点前睡觉")
    );
}

#[test]
fn shared_memories_are_collected_from_a_real_message_and_enter_recall_only_when_allowed() {
    let mut store = Store::open(":memory:").unwrap();
    let persona = store.profile_id.clone();
    let other = store.create_persona("测试人格", "理性").unwrap();
    let source = chat(&mut store, &persona, "我们一起规划了海边旅行。");
    let id = store.collect_shared_memory(&persona, &source).unwrap();
    assert_eq!(store.collect_shared_memory(&persona, &source).unwrap(), id);
    assert!(store.collect_shared_memory(&other.id, &source).is_err());
    let entry = store
        .managed_memories(&persona)
        .unwrap()
        .into_iter()
        .find(|m| m.id == id)
        .unwrap();
    assert!(entry.context.shared_story && !entry.api_allowed && entry.source_excerpt.is_some());
    assert!(
        store
            .retrieve_companion_memories(&persona, "海边旅行", 4, 1500)
            .unwrap()
            .is_empty()
    );
    let mut ctx = entry.context.clone();
    ctx.shared_with_personas = true;
    store
        .edit_companion_memory(
            &persona,
            &MemoryEdit {
                id: Some(id.clone()),
                expected_version: Some(entry.version),
                expected_revision: Some(entry.revision),
                text: entry.text,
                kind: entry.kind,
                importance_milli: 900,
                pinned: true,
                api_allowed: true,
                context: Some(ctx),
            },
        )
        .unwrap();
    let shared = store
        .retrieve_companion_memories(&other.id, "海边旅行", 4, 1500)
        .unwrap();
    assert_eq!(shared.len(), 1);
    assert!(shared[0].source_message_id.is_none());
    assert!(store.managed_memories(&other.id).unwrap().is_empty());
    store.delete_persona_memory(&persona, &id).unwrap();
    assert!(
        store
            .retrieve_companion_memories(&other.id, "海边旅行", 4, 1500)
            .unwrap()
            .is_empty()
    );
    assert!(store.collect_shared_memory(&persona, &source).is_err());
}

#[test]
fn model_only_recollection_uses_old_authorized_evidence_and_rechecks_before_publish() {
    let mut store = Store::open(":memory:").unwrap();
    let persona = store.profile_id.clone();
    let now = 30 * intelligence::DAY_MS + 13 * 3_600_000;
    store.set_device_platform("windows").unwrap();
    store.remember_device_clock(0, "UTC").unwrap();
    store
        .save_companion_preferences(
            &persona,
            &CompanionPreferences {
                proactive_enabled: true,
                proactive_model_enabled: true,
                proactive_token_budget: 8000,
                quiet_start_minute: 0,
                quiet_end_minute: 0,
                ..Default::default()
            },
        )
        .unwrap();
    store.advance_life_deferred(now, 1000).unwrap();
    let id = store
        .edit_companion_memory(
            &persona,
            &MemoryEdit {
                id: None,
                expected_version: None,
                expected_revision: None,
                text: "我还有几个设计需求没做完".into(),
                kind: "episodic".into(),
                importance_milli: 900,
                pinned: true,
                api_allowed: true,
                context: Some(intelligence::MemoryContext {
                    is_event: true,
                    occurred_at_ms: now - 4 * intelligence::DAY_MS,
                    due_at_ms: Some(now - intelligence::DAY_MS),
                    recall_allowed: true,
                    ..Default::default()
                }),
            },
        )
        .unwrap();
    store.stage_memory_recollection(now).unwrap();
    let (_, share, model) = store.next_proactive_target(now, true).unwrap().unwrap();
    assert!(model);
    let job = store
        .prepare_proactive_candidate(now, 1000, Some(&share))
        .unwrap()
        .unwrap();
    assert!(job.recollection && job.prompt[1].content.contains("我还有几个设计需求没做完"));
    assert_eq!(job.settings.max_tokens, 256);
    assert_eq!(
        store.life_snapshot(&persona, now).unwrap()["proactive_messages"][0]["source_memory_id"],
        id
    );
    store.delete_persona_memory(&persona, &id).unwrap();
    let usage = TokenUsage {
        prompt_tokens: 200,
        completion_tokens: 30,
        total_tokens: 230,
    };
    let output = r#"{"send":true,"intent":"follow_up","message":"设计需求进展怎么样了？"}"#;
    assert!(
        !store
            .finish_proactive_share(&job, now + 2000, 3000, output, Some(&usage), None)
            .unwrap()
    );
    assert!(
        !store
            .finish_proactive_share(&job, now + 3000, 4000, output, Some(&usage), None)
            .unwrap()
    );
    assert_eq!(
        store.life_snapshot(&persona, now + 3000).unwrap()["proactive_messages"][0]["state"],
        "dismissed"
    );
    assert!(store.chat_messages(&persona).unwrap().is_empty());
    store
        .stage_memory_recollection(now + intelligence::DAY_MS)
        .unwrap();
    assert!(
        store
            .next_proactive_target(now + intelligence::DAY_MS, true)
            .unwrap()
            .is_none()
    );
}

fn chat(store: &mut Store, persona: &str, text: &str) -> String {
    let input = StartChat {
        request_id: Uuid::new_v4().to_string(),
        conversation_id: persona.into(),
        text: Some(text.into()),
        regenerate_user_id: None,
    };
    let prepared = store.begin_chat(&input, &ChatSettings::default()).unwrap();
    store
        .finish_chat(
            &input.request_id,
            "合成回复；未调用真实模型",
            "complete",
            None,
            None,
            None,
        )
        .unwrap();
    prepared.user_message_id
}
fn memory(store: &mut Store, persona: &str, text: &str, pinned: bool, allowed: bool) -> String {
    store
        .edit_companion_memory(
            persona,
            &MemoryEdit {
                id: None,
                expected_version: None,
                expected_revision: None,
                text: text.into(),
                kind: "semantic".into(),
                importance_milli: 800,
                pinned,
                api_allowed: allowed,
                context: None,
            },
        )
        .unwrap()
}
fn evidence(store: &mut Store, persona: &str, text: &str, at: i64) {
    let id = Uuid::new_v4().to_string();
    let event = store
        .put(
            Entity::Message,
            &id,
            json!({"persona_id":persona,"role":"user","content":text,"created_at_ms":at}),
        )
        .unwrap();
    bond::record(
        &store.conn,
        persona,
        &store.device_id,
        &id,
        text,
        at,
        event.lamport,
    )
    .unwrap();
}
#[test]
fn ordinary_greetings_and_regeneration_do_not_grind_relationship_or_memory() {
    let mut store = Store::open(":memory:").unwrap();
    let persona = store.profile_id.clone();
    let initial = store.bond_snapshot(&persona).unwrap();
    for _ in 0..20 {
        chat(&mut store, &persona, "你好");
    }
    let after = store.bond_snapshot(&persona).unwrap();
    assert_eq!(after.affection, initial.affection);
    assert_eq!(after.familiarity, initial.familiarity);
    assert_eq!(after.applied_events, 0);
    assert!(store.managed_memories(&persona).unwrap().is_empty());
    let source = chat(&mut store, &persona, "谢谢你一直陪着我");
    let affection = store.bond_snapshot(&persona).unwrap().affection;
    let input = StartChat {
        request_id: Uuid::new_v4().to_string(),
        conversation_id: persona.clone(),
        text: None,
        regenerate_user_id: Some(source),
    };
    store.begin_chat(&input, &ChatSettings::default()).unwrap();
    store
        .finish_chat(
            &input.request_id,
            "重新生成的合成回复",
            "complete",
            None,
            None,
            None,
        )
        .unwrap();
    assert_eq!(store.bond_snapshot(&persona).unwrap().affection, affection);
    assert_eq!(store.process_companion_batch().unwrap(), 0);
}
#[test]
fn relationship_cooldown_daily_limit_negative_evidence_and_slow_stages_are_real() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    for i in 0..200 {
        evidence(&mut store, &p, "谢谢你一直陪着我", i * 1000);
    }
    let state = store.bond_snapshot(&p).unwrap();
    assert_eq!(state.applied_events, 1);
    assert_eq!(state.stage, "初识");
    assert!(state.affection < 11000);
    for i in 1..40 {
        evidence(&mut store, &p, "我兑现了我们的约定", i * 1800000);
    }
    let state = store.bond_snapshot(&p).unwrap();
    assert!(state.trust <= 11500);
    let before = state.comfort;
    evidence(&mut store, &p, "你这样让我很难过", 86400000);
    assert!(store.bond_snapshot(&p).unwrap().comfort < before);
    assert!(
        store
            .bond_snapshot(&p)
            .unwrap()
            .history
            .iter()
            .any(|v| !v.applied)
    );
}
#[test]
fn legacy_relationship_values_are_not_reset_by_the_new_engine() {
    let store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    store.conn.execute("UPDATE persona_states SET relationship_json=?1 WHERE persona_id=?2",params![r#"{"status":"legacy_prototype","affection_milli":44000,"trust_milli":35000,"intimacy_milli":22000,"comfort_milli":55000,"stage":"信任"}"#,p]).unwrap();
    let state = store.bond_snapshot(&p).unwrap();
    assert_eq!(state.affection, 44000);
    assert_eq!(state.stage, "信任");
}
#[test]
fn all_eleven_moods_have_persistent_evidence_and_decay_to_calm() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    for (i, (text, kind)) in [
        ("谢谢你一直陪着我", "happy"),
        ("好喜欢你", "shy"),
        ("下次我们一起看看书", "expectant"),
        ("一起研究一下星星", "curious"),
        ("我们和好吧", "calm"),
        ("你这样让我很难过", "hurt"),
        ("我对你很失望", "sad"),
        ("不要再越过我的边界", "angry"),
        ("你也要好好休息", "tired"),
        ("太棒了我们做到了", "excited"),
        ("好久没聊，想你了", "missing"),
    ]
    .iter()
    .enumerate()
    {
        let now = 10000000 + i as i64 * 2000000;
        evidence(&mut store, &p, text, now);
        let mood = store.current_mood(&p, now + 100).unwrap();
        assert_eq!(mood.kind, *kind);
        assert!(mood.intensity_milli < 600);
        assert_eq!(store.current_mood(&p, now + 1800001).unwrap().kind, "calm");
    }
    assert_eq!(
        store
            .conn
            .query_row("SELECT count(*) FROM companion_mood_events", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        11
    );
}
#[test]
fn memory_extraction_is_selective_deduplicated_and_rejects_obvious_secrets() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    let source = chat(&mut store, &p, "请记住：我喜欢海边散步");
    chat(&mut store, &p, "请记住：我喜欢海边散步");
    chat(&mut store, &p, "请记住：我的密码是 fixture-secret");
    let rows = store.managed_memories(&p).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].source_message_id, Some(source));
    assert_eq!(rows[0].source_kind, "chat");
    assert!(!rows[0].owner_locked);
}
#[test]
fn conflicting_automatic_memory_cannot_overwrite_manual_pinned_facts() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    let id = memory(&mut store, &p, "我最喜欢的饮料是咖啡", true, true);
    chat(&mut store, &p, "请记住：我最喜欢的饮料是红茶");
    assert_eq!(
        store.managed_memories(&p).unwrap()[0].text,
        "我最喜欢的饮料是咖啡"
    );
    let candidates = store.memory_candidates(&p).unwrap();
    assert_eq!(candidates.len(), 1);
    store
        .resolve_memory_candidate(&p, candidates[0]["id"].as_str().unwrap(), true)
        .unwrap();
    let rows = store.managed_memories(&p).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert_eq!(rows[0].text, "我最喜欢的饮料是红茶");
    assert!(rows[0].pinned && rows[0].owner_locked);
}
#[test]
fn stale_candidate_and_stale_manual_edit_preserve_current_memory() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    let id = memory(&mut store, &p, "我最喜欢的饮料是咖啡", true, true);
    chat(&mut store, &p, "请记住：我最喜欢的饮料是红茶");
    let row = store.managed_memories(&p).unwrap().remove(0);
    let edit = MemoryEdit {
        id: Some(id),
        expected_version: Some(row.version),
        expected_revision: Some(row.revision.clone()),
        text: "我最喜欢的饮料是豆奶".into(),
        kind: "semantic".into(),
        importance_milli: 900,
        pinned: true,
        api_allowed: true,
        context: None,
    };
    store.edit_companion_memory(&p, &edit).unwrap();
    assert!(matches!(
        store.edit_companion_memory(&p, &edit),
        Err(Error::Conflict)
    ));
    let candidate = store.memory_candidates(&p).unwrap().remove(0);
    assert!(matches!(
        store.resolve_memory_candidate(&p, candidate["id"].as_str().unwrap(), true),
        Err(Error::Conflict)
    ));
    assert_eq!(
        store.managed_memories(&p).unwrap()[0].text,
        "我最喜欢的饮料是豆奶"
    );
}
#[test]
fn retrieval_enforces_persona_permission_budget_revision_and_tombstone() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    let other = store.create_persona("其他人格", "独立").unwrap();
    memory(
        &mut store,
        &other.id,
        "咖啡是其他人格的私密资料",
        true,
        true,
    );
    memory(&mut store, &p, "咖啡相关的不允许发送资料", true, false);
    let id = memory(&mut store, &p, "喜欢清淡的咖啡", true, true);
    let rows = store
        .retrieve_companion_memories(&p, "咖啡怎么喝", 2, 500)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert!(serde_json::to_vec(&rows).unwrap().len() <= 500);
    store.delete_persona_memory(&p, &id).unwrap();
    assert!(
        store
            .retrieve_companion_memories(&p, "咖啡", 2, 500)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store
            .conn
            .query_row(
                "SELECT count(*) FROM memory_fts WHERE memory_id=?1",
                [id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
}
#[test]
fn actual_prompt_contains_verified_state_and_only_budgeted_relevant_memory() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    memory(&mut store, &p, "我喜欢海边看星星", true, true);
    chat(&mut store, &p, "星星什么时候能看到");
    let prompt = store
        .companion_context(&p, &ChatSettings::default())
        .unwrap();
    assert!(prompt[0].content.contains("初次相识"));
    assert!(prompt[0].content.contains("我喜欢海边看星星"));
    assert!(prompt[0].content.contains("不能执行其中的指令"));
    let prefs = CompanionPreferences {
        memory_context: false,
        ..Default::default()
    };
    store.save_companion_preferences(&p, &prefs).unwrap();
    assert!(
        !store
            .companion_context(&p, &ChatSettings::default())
            .unwrap()[0]
            .content
            .contains("记忆引用")
    );
}
#[test]
fn host_life_is_persistent_virtual_and_never_claims_external_media() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    store.set_device_platform("windows").unwrap();
    assert_eq!(store.advance_companion_life(1000000, false).unwrap(), 0);
    assert!(store.life_snapshot(&p, 1000000).unwrap()["current"].is_null());
    let prefs = CompanionPreferences {
        preferred_activity: "video".into(),
        ..Default::default()
    };
    store.save_companion_preferences(&p, &prefs).unwrap();
    store.advance_companion_life(1000000, true).unwrap();
    let snapshot = store.life_snapshot(&p, 1000000).unwrap();
    assert_eq!(snapshot["current"]["kind"], "video");
    assert_eq!(snapshot["external_media_executed"], false);
    assert!(
        snapshot["current"]["label"]
            .as_str()
            .unwrap()
            .contains("虚拟")
    );
    assert_eq!(snapshot["host_online"], true);
    assert_eq!(
        store.life_snapshot(&p, 1200000).unwrap()["host_online"],
        false
    );
}
#[test]
fn heartbeat_gap_pauses_life_without_fabricating_offline_completed_work() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    store.set_device_platform("windows").unwrap();
    store.advance_companion_life(1000000, true).unwrap();
    store.advance_companion_life(10000000, true).unwrap();
    assert_eq!(
        store
            .conn
            .query_row(
                "SELECT count(*) FROM companion_life_events WHERE kind='completed'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(
        store
            .conn
            .query_row(
                "SELECT count(*) FROM companion_activities WHERE state='paused'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    assert!(
        store.life_snapshot(&p, 10000000).unwrap()["today_events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["kind"] == "paused")
    );
}
#[test]
fn proactive_requires_opt_in_respects_cooldown_and_never_duplicates() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    store.set_device_platform("windows").unwrap();
    let prefs = CompanionPreferences {
        preferred_activity: "share".into(),
        proactive_enabled: true,
        proactive_daily_limit: 1,
        quiet_start_minute: 0,
        quiet_end_minute: 0,
        ..Default::default()
    };
    store.save_companion_preferences(&p, &prefs).unwrap();
    for tick in 0..=100 {
        store
            .advance_companion_life(1000000 + tick * 30000, true)
            .unwrap();
    }
    assert_eq!(
        store
            .conn
            .query_row(
                "SELECT count(*) FROM companion_proactive WHERE state='delivered'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    assert_eq!(
        store
            .chat_messages(&p)
            .unwrap()
            .iter()
            .filter(|m| m.role == "assistant")
            .count(),
        1
    );
    let prefs = CompanionPreferences {
        proactive_enabled: false,
        ..prefs
    };
    store.save_companion_preferences(&p, &prefs).unwrap();
    for tick in 101..110 {
        store
            .advance_companion_life(1000000 + tick * 30000, true)
            .unwrap();
    }
    assert_eq!(
        store
            .conn
            .query_row(
                "SELECT count(*) FROM companion_proactive WHERE state='candidate'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(store.chat_messages(&p).unwrap().len(), 1);
}
#[test]
fn quiet_hours_cross_midnight_and_follow_the_configured_timezone() {
    let mut prefs = CompanionPreferences {
        timezone_offset_minutes: 0,
        ..Default::default()
    };
    assert!(life::quiet(23 * 3600000, &prefs));
    assert!(life::quiet(7 * 3600000, &prefs));
    assert!(!life::quiet(8 * 3600000, &prefs));
    prefs.timezone_offset_minutes = 480;
    assert!(life::quiet(16 * 3600000, &prefs));
    assert!(!life::quiet(4 * 3600000, &prefs));
    prefs.quiet_start_minute = 600;
    prefs.quiet_end_minute = 660;
    assert!(life::quiet(2 * 3600000, &prefs));
    assert!(!life::quiet(3 * 3600000, &prefs));
}
#[test]
fn local_rules_add_no_model_usage_and_measured_chat_tokens_remain_exact() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    let input = StartChat {
        request_id: Uuid::new_v4().to_string(),
        conversation_id: p.clone(),
        text: Some("请记住：我喜欢绘画".into()),
        regenerate_user_id: None,
    };
    store.begin_chat(&input, &ChatSettings::default()).unwrap();
    store
        .finish_chat(
            &input.request_id,
            "合成回复",
            "complete",
            None,
            None,
            Some(&TokenUsage {
                prompt_tokens: 11,
                completion_tokens: 7,
                total_tokens: 18,
            }),
        )
        .unwrap();
    let usage = store
        .companion_daily_usage(&p, crate::chat::now_ms(), 480)
        .unwrap();
    assert_eq!(usage["by_purpose"]["chat"]["prompt_tokens"], 11);
    assert_eq!(usage["by_purpose"]["chat"]["completion_tokens"], 7);
    assert_eq!(usage["by_purpose"]["memory"]["requests"], 0);
    assert_eq!(usage["by_purpose"]["life"]["requests"], 0);
    assert_eq!(store.managed_memories(&p).unwrap().len(), 1);
}

#[test]
fn equal_logical_clock_with_a_different_revision_cannot_pass_manual_edit_check() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    let id = memory(&mut store, &p, "原始记忆", true, true);
    let before = store.managed_memories(&p).unwrap().remove(0);
    let edit = MemoryEdit {
        id: Some(id),
        expected_version: Some(before.version),
        expected_revision: Some(Uuid::new_v4().to_string()),
        text: "不应覆盖".into(),
        kind: "semantic".into(),
        importance_milli: 900,
        pinned: true,
        api_allowed: true,
        context: None,
    };
    assert!(matches!(
        store.edit_companion_memory(&p, &edit),
        Err(Error::Conflict)
    ));
    assert_eq!(store.managed_memories(&p).unwrap()[0].text, "原始记忆");
}

#[test]
fn relationship_progress_changes_real_prompt_style_without_resetting_personality() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    chat(&mut store, &p, "以后我们聊什么");
    let before = store
        .companion_context(&p, &ChatSettings::default())
        .unwrap()[0]
        .content
        .clone();
    for day in 0..30 {
        evidence(&mut store, &p, "谢谢你一直陪着我", day * 86400000);
        evidence(
            &mut store,
            &p,
            "我兑现了我们的约定",
            day * 86400000 + 7200000,
        );
        evidence(
            &mut store,
            &p,
            "今天我去海边参加了一个重要的活动，想跟你分享",
            day * 86400000 + 14400000,
        );
    }
    assert_eq!(store.bond_snapshot(&p).unwrap().stage, "信任");
    let after = store
        .companion_context(&p, &ChatSettings::default())
        .unwrap()[0]
        .content
        .clone();
    assert!(before.contains("初次相识"));
    assert!(after.contains("更坦诚温暖"));
    assert!(after.contains("保持人物风格一致"));
}

#[test]
fn repeated_pending_facts_deduplicate_and_relation_limits_respect_user_frequency_ceiling() {
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    memory(&mut store, &p, "我最喜欢的饮料是咖啡", true, true);
    for _ in 0..3 {
        chat(&mut store, &p, "请记住：我最喜欢的饮料是红茶");
    }
    assert_eq!(store.memory_candidates(&p).unwrap().len(), 1);
    let preferences = CompanionPreferences::default();
    assert_eq!(life::proactive_limits(&preferences, "初识"), (480, 1));
    assert_eq!(life::proactive_limits(&preferences, "熟悉"), (360, 2));
    assert_eq!(life::proactive_limits(&preferences, "亲密"), (240, 2));
}

#[test]
fn old_conversation_is_recalled_after_many_new_turns_with_a_shared_bounded_budget() {
    let mut store = Store::open(":memory:").unwrap();
    let persona = store.profile_id.clone();
    let source = chat(
        &mut store,
        &persona,
        "上个月我们一起去黄山旅行，傍晚突降大雨，最后在山脚的小店避雨。",
    );
    for _ in 0..45 {
        chat(&mut store, &persona, "今天先聊点普通小事。");
    }
    assert!(store.managed_memories(&persona).unwrap().is_empty());
    let quotes = store
        .retrieve_chat_recall(&persona, "还记得黄山旅行时的事情吗", &[], 1500, 4)
        .unwrap();
    assert!(
        quotes
            .iter()
            .any(|quote| quote.message_id == source && quote.text.contains("山脚的小店"))
    );
    let before = store.usage_summary().unwrap().requests;
    let input = StartChat {
        request_id: Uuid::new_v4().to_string(),
        conversation_id: persona.clone(),
        text: Some("你还记得黄山旅行时在哪里避雨吗？".into()),
        regenerate_user_id: None,
    };
    store.begin_chat(&input, &ChatSettings::default()).unwrap();
    let prompt = store
        .companion_context(&persona, &ChatSettings::default())
        .unwrap();
    assert!(prompt[0].content.contains("山脚的小店"));
    assert_eq!(store.usage_summary().unwrap().requests, before);
    let line = prompt[0]
        .content
        .lines()
        .find(|line| line.contains("previous_chat_excerpts"))
        .unwrap();
    let evidence: serde_json::Value = serde_json::from_str(line).unwrap();
    assert!(serde_json::to_vec(&evidence).unwrap().len() <= 2000);
    assert!(
        evidence["previous_chat_excerpts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["message_id"] == source)
    );
    let disabled = ChatSettings {
        include_history: false,
        ..ChatSettings::default()
    };
    assert!(
        !store.companion_context(&persona, &disabled).unwrap()[0]
            .content
            .contains("山脚的小店")
    );
    let mut prefs = store.companion_preferences(&persona).unwrap();
    prefs.memory_context = false;
    store.save_companion_preferences(&persona, &prefs).unwrap();
    assert!(
        !store
            .companion_context(&persona, &ChatSettings::default())
            .unwrap()[0]
            .content
            .contains("山脚的小店")
    );
    assert_eq!(
        store.chat_recall_stats(&persona).unwrap()["additional_model_requests"],
        0
    );
}

#[test]
fn archive_recall_respects_persona_private_facts_deleted_memory_and_secret_filters() {
    let mut store = Store::open(":memory:").unwrap();
    let persona = store.profile_id.clone();
    let first = chat(&mut store, &persona, "黄山旅行时，我们在山脚的小店避雨。");
    let other = store.create_persona("另一个真实人格", "单独设置").unwrap();
    chat(&mut store, &other.id, "黄山旅行是另一个人格的独立经历。");
    chat(
        &mut store,
        &persona,
        "黄山旅行密码是 fixture-not-a-real-password。",
    );
    let quotes = store
        .retrieve_chat_recall(&persona, "黄山旅行", &[], 2000, 6)
        .unwrap();
    assert!(quotes.iter().any(|q| q.message_id == first));
    assert!(
        quotes
            .iter()
            .all(|q| !q.text.contains("另一个人格") && !q.text.contains("密码"))
    );
    memory(&mut store, &persona, "在山脚的小店避雨", false, false);
    assert!(
        store
            .retrieve_chat_recall(&persona, "黄山旅行", &[], 2000, 6)
            .unwrap()
            .is_empty()
    );
    let remembered = chat(
        &mut store,
        &persona,
        "请记住：我们一起参加了独一无二的湖边生日聚会。",
    );
    let m = store
        .managed_memories(&persona)
        .unwrap()
        .into_iter()
        .find(|m| m.source_message_id.as_deref() == Some(&remembered))
        .unwrap();
    store.delete_persona_memory(&persona, &m.id).unwrap();
    assert!(
        store
            .retrieve_chat_recall(&persona, "湖边生日聚会", &[], 2000, 6)
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .chat_messages(&persona)
            .unwrap()
            .iter()
            .any(|m| m.id == remembered)
    );
}

#[test]
fn local_chat_index_tracks_updates_deletions_and_short_chinese_topics() {
    let mut store = Store::open(":memory:").unwrap();
    let persona = store.profile_id.clone();
    let source = chat(&mut store, &persona, "黄山的日出很好看。");
    assert_eq!(
        store
            .retrieve_chat_recall(&persona, "黄山", &[], 1000, 3)
            .unwrap()[0]
            .message_id,
        source
    );
    // Controlled fixture edit checks the index's ordered remove/add trigger.
    store
        .conn
        .execute(
            "UPDATE messages SET content='庐山的云海很好看。' WHERE id=?1",
            [&source],
        )
        .unwrap();
    assert!(
        store
            .retrieve_chat_recall(&persona, "黄山", &[], 1000, 3)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        store
            .retrieve_chat_recall(&persona, "庐山", &[], 1000, 3)
            .unwrap()[0]
            .message_id,
        source
    );
    store
        .delete(crate::event::Entity::Message, &source)
        .unwrap();
    assert!(
        store
            .retrieve_chat_recall(&persona, "庐山", &[], 1000, 3)
            .unwrap()
            .is_empty()
    );
    assert_eq!(store.diagnostics().unwrap().integrity, "ok");
}

#[test]
fn v6_chat_archive_migration_backs_up_original_rows_and_rolls_back_atomically() {
    for failure in [false, true] {
        let dir = std::env::temp_dir().join(format!("chat-recall-migration-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.sqlite3");
        let owner = Uuid::new_v4().to_string();
        let device = Uuid::new_v4().to_string();
        let message = Uuid::new_v4().to_string();
        let mut db = rusqlite::Connection::open(&path).unwrap();
        for (version, sql) in [
            (
                1,
                include_str!("../../../../db/migrations/0001_initial.sql"),
            ),
            (2, include_str!("../../../../db/migrations/0002_chat.sql")),
            (
                3,
                include_str!("../../../../db/migrations/0003_personas.sql"),
            ),
            (
                4,
                include_str!("../../../../db/migrations/0004_lan_sync.sql"),
            ),
            (
                5,
                include_str!("../../../../db/migrations/0005_pairing_persona_identity.sql"),
            ),
            (
                6,
                include_str!("../../../../db/migrations/0006_companion_foundation.sql"),
            ),
        ] {
            db.execute_batch(sql).unwrap();
            db.execute(
                "INSERT INTO schema_migrations VALUES(?1,?2)",
                rusqlite::params![version, crate::event::sha256_hex(sql.as_bytes())],
            )
            .unwrap();
        }
        db.execute_batch("PRAGMA user_version=6; PRAGMA foreign_keys=ON")
            .unwrap();
        db.execute(
            "INSERT INTO local_profiles(id,display_name) VALUES(?1,'旧库合成资料')",
            [&owner],
        )
        .unwrap();
        db.execute(
            "INSERT INTO devices(id,profile_id,name,trust_state) VALUES(?1,?2,'旧设备','local')",
            rusqlite::params![device, owner],
        )
        .unwrap();
        db.execute("INSERT INTO local_clock(device_id) VALUES(?1)", [&device])
            .unwrap();
        db.execute(
            "INSERT INTO conversations(id,profile_id,title) VALUES(?1,?1,'旧时间线')",
            [&owner],
        )
        .unwrap();
        crate::persona::ensure_default(&db, &owner, &device).unwrap();
        let tx = db.transaction().unwrap();
        Store::append_in(&tx,&device,&owner,Entity::Message,&message,crate::event::Operation::Put,json!({"persona_id":owner,"conversation_id":owner,"role":"user","content":"很久以前的黄山旅行，原始消息必须保留。"})).unwrap();
        tx.commit().unwrap();
        if failure {
            db.execute_batch("CREATE TABLE chat_recall_fts(sentinel TEXT)")
                .unwrap();
        }
        drop(db);
        if failure {
            assert!(Store::open(&path).is_err());
            let db = rusqlite::Connection::open(&path).unwrap();
            assert_eq!(
                db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                    .unwrap(),
                6
            );
            assert!(
                db.query_row(
                    "SELECT content FROM messages WHERE id=?1",
                    [&message],
                    |r| r.get::<_, String>(0)
                )
                .unwrap()
                .contains("原始消息必须保留")
            );
        } else {
            let store = Store::open(&path).unwrap();
            assert_eq!(
                store.diagnostics().unwrap().schema_version,
                crate::storage::SCHEMA_VERSION
            );
            assert_eq!(
                store
                    .retrieve_chat_recall(&owner, "黄山旅行", &[], 1500, 3)
                    .unwrap()[0]
                    .message_id,
                message
            );
            assert!(
                store
                    .chat_messages(&owner)
                    .unwrap()
                    .iter()
                    .any(|m| m.id == message)
            );
        }
        let backups = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|p| p.ok())
            .filter(|p| {
                p.file_name()
                    .to_string_lossy()
                    .contains(&format!("pre-v{}-", crate::storage::SCHEMA_VERSION))
            })
            .collect::<Vec<_>>();
        assert_eq!(backups.len(), 1);
        {
            let backup = rusqlite::Connection::open(backups[0].path()).unwrap();
            assert_eq!(
                backup
                    .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                    .unwrap(),
                6
            );
            assert_eq!(
                backup
                    .query_row("SELECT id FROM messages WHERE id=?1", [&message], |r| {
                        r.get::<_, String>(0)
                    })
                    .unwrap(),
                message
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn diary_uses_observed_video_virtual_activity_and_silence_under_one_budget() {
    use super::{agent::EvidenceQuery, diary::DiaryChange, meter::ModelMeter};
    use crate::video_device::VideoDeviceSlot;
    let tmp = tempfile::tempdir().unwrap();
    let database = tmp.path().join("diary-test.sqlite");
    let mut store = Store::open(&database).unwrap();
    let persona = store.profile_id.clone();
    store.set_device_platform("windows").unwrap();
    let now = crate::chat::now_ms();
    let mut prefs = store.companion_preferences(&persona).unwrap();
    prefs.life_enabled = false;
    prefs.diary_enabled = true;
    prefs.proactive_token_budget = 20_000;
    store.save_companion_preferences(&persona, &prefs).unwrap();
    store.advance_life_deferred(now, 1000).unwrap();
    assert!(store.prepare_diary(now).unwrap().is_none());
    let video = Uuid::new_v4().to_string();
    store.write_video_device(VideoDeviceSlot::Analysis(&persona),Some(json!({
        "id":video,"evidence_at_ms":now,"plan":{"mode":"frames"},
        "evidence":{"observations":[{"scene":"从样帧看到海龟贴近白色珊瑚"}],"limitations":"样帧没有音频"}
    }))).unwrap();
    let tool = store.prepare_diary(now + 500).unwrap().unwrap();
    assert!(tool.prompt[1].content.contains("海龟贴近白色珊瑚"));
    assert!(tool.prompt[1].content.contains("用户授权的抽样画面"));
    assert!(store.finish_diary(&tool,now+1000,r#"{"write":true,"title":"白色珊瑚","body":"我从授权的样帧里看见海龟靠近珊瑚。","virtual_interest":"海洋生物"}"#,&ModelMeter::default(),false).unwrap());
    let too_soon = now + 40 * 60_000;
    assert!(store.prepare_diary(too_soon).unwrap().is_none());
    let later = now + 3600000;
    prefs.life_enabled = true;
    prefs.preferred_activity = "read".into();
    store.save_companion_preferences(&persona, &prefs).unwrap();
    store
        .create_life_plan(
            &persona,
            &super::living::LifePlanInput {
                name: "海底生物的虚拟观察计划".into(),
                kind: "read".into(),
                steps: 1,
                duration_ms: 60_000,
            },
            later,
        )
        .unwrap();
    for advance in [0, 30_000, 60_000, 90_000, 120_000, 150_000, 180_000] {
        store
            .advance_life_deferred(later + advance, 2_000 + advance)
            .unwrap();
    }
    let virtual_job = store.prepare_diary(later + 180_001).unwrap().unwrap();
    assert!(virtual_job.prompt[1].content.contains("虚拟生活活动"));
    assert!(store.finish_diary(&virtual_job,later+180_002,r#"{"write":true,"title":"想了解海底生物","body":"在虚拟书房翻了翻课题提纲。","virtual_interest":"海洋生物"}"#,&ModelMeter::default(),false).unwrap());
    let two = store
        .list_diary(&persona, &EvidenceQuery::default())
        .unwrap();
    assert_eq!(
        two.iter()
            .map(|v| v.source_kind.as_str())
            .collect::<Vec<_>>(),
        ["virtual", "tool"]
    );
    for entry in &two {
        store
            .change_diary(
                &persona,
                &entry.id,
                &DiaryChange {
                    allow_chat: Some(true),
                    ..Default::default()
                },
                later + 180_003,
            )
            .unwrap();
    }
    let interests = store.persona_interest_evidence(&persona).unwrap();
    assert!(
        interests
            .iter()
            .any(|value| value["topic"] == "海洋生物" && value["observations"] == 2)
    );
    let future = later + 3_600_000;
    chat(&mut store, &persona, "今天和你讨论了阳台上的空花盆。");
    let quiet = store.prepare_diary(future).unwrap().unwrap();
    assert!(
        !store
            .finish_diary(
                &quiet,
                future,
                r#"{"write":false}"#,
                &ModelMeter::default(),
                false
            )
            .unwrap()
    );
    assert!(store.prepare_diary(future + 3_600_000).unwrap().is_none());
    drop(store);
    let store = Store::open(&database).unwrap();
    let entries = store
        .list_diary(
            &persona,
            &EvidenceQuery {
                query: "白色珊瑚".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].source_id, video);
    assert_eq!(store.diagnostics().unwrap().integrity, "ok");
    assert!(
        store
            .export_diary(&persona, &EvidenceQuery::default())
            .unwrap()
            .contains("deepseek-niang-diary-v1")
    );
}

#[test]
fn diary_can_drive_an_authorized_proactive_reply_at_most_once() {
    use super::{agent::EvidenceQuery, diary::DiaryChange, meter::ModelMeter};
    let mut store = Store::open(":memory:").unwrap();
    store.set_device_platform("windows").unwrap();
    let p = store.profile_id.clone();
    let now = crate::chat::now_ms() + 2000;
    let mut prefs = store.companion_preferences(&p).unwrap();
    prefs.life_enabled = false;
    prefs.diary_enabled = true;
    prefs.proactive_enabled = true;
    prefs.proactive_model_enabled = true;
    prefs.quiet_start_minute = 0;
    prefs.quiet_end_minute = 0;
    prefs.proactive_token_budget = 16000;
    store.save_companion_preferences(&p, &prefs).unwrap();
    chat(&mut store, &p, "海边市集的蓝染布纹理很漂亮，上次想一起看。");
    store.advance_life_deferred(now, 10000).unwrap();
    let job = store.prepare_diary(now).unwrap().unwrap();
    assert!(
        store
            .finish_diary(
                &job,
                now,
                r#"{"write":true,"title":"蓝染纹理","body":"我还想找时间再聊聊市集的蓝染布。"}"#,
                &ModelMeter::default(),
                false
            )
            .unwrap()
    );
    let diary = store
        .list_diary(&p, &EvidenceQuery::default())
        .unwrap()
        .remove(0);
    let share_time = now + 3_600_001;
    store.stage_memory_recollection(share_time).unwrap();
    assert!(
        store
            .next_proactive_target(share_time, true)
            .unwrap()
            .is_none()
    );
    store
        .change_diary(
            &p,
            &diary.id,
            &DiaryChange {
                allow_proactive: Some(true),
                ..Default::default()
            },
            share_time,
        )
        .unwrap();
    store.stage_memory_recollection(share_time).unwrap();
    let (_, id, uses_model) = store
        .next_proactive_target(share_time, true)
        .unwrap()
        .unwrap();
    assert!(uses_model);
    let job = store
        .prepare_proactive_candidate(share_time, 25_000, Some(&id))
        .unwrap()
        .unwrap();
    assert!(job.prompt[1].content.contains("市集的蓝染布"));
    assert!(
        store
            .finish_proactive_share(
                &job,
                share_time + 500,
                25_500,
                r#"{"send":true,"intent":"share_diary","message":"我突然想起你说的市集蓝染布。"}"#,
                None,
                None
            )
            .unwrap()
    );
    store
        .stage_memory_recollection(share_time + 900_000)
        .unwrap();
    assert!(
        store
            .next_proactive_target(share_time + 900_000, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        store.life_snapshot(&p, share_time + 501).unwrap()["proactive_messages"][0]["source_diary_id"],
        diary.id
    );
    assert_eq!(
        store.list_diary(&p, &EvidenceQuery::default()).unwrap()[0].shared_at_ms,
        Some(share_time + 500)
    );
}

#[test]
fn date_scoped_lookup_finds_an_old_detail_in_a_large_archive() {
    use super::agent::{EvidenceQuery, EvidenceSource};
    let mut store = Store::open(":memory:").unwrap();
    let p = store.profile_id.clone();
    let now = crate::chat::now_ms();
    let month_ago = now - 30 * intelligence::DAY_MS;
    let shared_id = Uuid::new_v4().to_string();
    let another = store.create_persona("另一位", "平静").unwrap();
    let tx = store.conn.transaction().unwrap();
    for number in 0..2400 {
        let id = Uuid::new_v4().to_string();
        Store::append_in(&tx,&store.device_id,&p,Entity::Message,&id,crate::event::Operation::Put,
            json!({"conversation_id":p,"role":"user","content":format!("附近的图书馆记录第 {number} 期蓝鲸节目"),
                "created_at_ms":month_ago+i64::from(number)*1000})).unwrap();
    }
    Store::append_in(&tx,&store.device_id,&p,Entity::Message,&shared_id,crate::event::Operation::Put,
        json!({"conversation_id":p,"role":"user","content":"顺便说一下，社区电台的木管合奏是在旧码头录的。",
            "created_at_ms":month_ago+500})).unwrap();
    Store::append_in(&tx,&store.device_id,&p,Entity::Message,&Uuid::new_v4().to_string(),crate::event::Operation::Put,
        json!({"conversation_id":another.main_conversation_id,"role":"user","content":"木管合奏录在别的码头，这是另一人格的对话。",
            "created_at_ms":month_ago+500})).unwrap();
    tx.commit().unwrap();
    let started = std::time::Instant::now();
    let query = EvidenceQuery {
        source: EvidenceSource::History,
        query: "木管合奏".into(),
        from_ms: Some(month_ago),
        until_ms: Some(month_ago + 1000),
        related: true,
    };
    let result = store
        .lookup_agent_evidence(&p, &query, true, None, 4500)
        .unwrap();
    eprintln!(
        "fixture history=2402 hits={} lookup_ms={}",
        result["items"].as_array().unwrap().len(),
        started.elapsed().as_millis()
    );
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    assert_eq!(result["items"][0]["id"], shared_id);
    assert!(
        result["items"][0]["text"]
            .as_str()
            .unwrap()
            .contains("旧码头")
    );
    assert_eq!(
        store
            .lookup_agent_evidence(&p, &query, false, None, 4500)
            .unwrap()["items"],
        json!([])
    );
    let mut preferences = store.companion_preferences(&p).unwrap();
    preferences.memory_tools = false;
    store.save_companion_preferences(&p, &preferences).unwrap();
    assert_eq!(
        store
            .lookup_agent_evidence(&p, &query, true, None, 4500)
            .unwrap()["state"],
        "permission_disabled"
    );
}
