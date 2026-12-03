use super::*;
use companion_core::{
    chat::{ChatSettings, StartChat},
    event::Entity,
};
use companion_secrets::{Secret, VaultError};
use std::net::TcpListener;
struct MemoryVault(Mutex<Option<String>>);
impl SecretStore for MemoryVault {
    fn backend_name(&self) -> &'static str {
        "Test memory vault"
    }
    fn get(&self) -> std::result::Result<Secret, VaultError> {
        Secret::new(self.0.lock().unwrap().clone().ok_or(VaultError::Missing)?)
    }
    fn set(&self, s: &Secret) -> std::result::Result<(), VaultError> {
        *self.0.lock().unwrap() = Some(s.expose().into());
        Ok(())
    }
    fn delete(&self) -> std::result::Result<(), VaultError> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}
struct NoDiscovery;
impl Discovery for NoDiscovery {
    fn start(&self, _: u16, _: &str) -> Result<()> {
        Ok(())
    }
    fn candidates(&self) -> Vec<Candidate> {
        vec![]
    }
    fn stop(&self) {}
}
fn service() -> Arc<SyncService> {
    service_named("fixture")
}
fn service_named(name: &str) -> Arc<SyncService> {
    SyncService::start(
        Arc::new(Mutex::new(Store::open(":memory:").unwrap())),
        Arc::new(MemoryVault(Mutex::new(None))),
        name,
        Arc::new(NoDiscovery),
    )
    .unwrap()
}
fn trust(a: &SyncService, b: &SyncService) {
    a.store
        .lock()
        .unwrap()
        .lan_trust(&peer(&b.identity.public, None))
        .unwrap();
}
impl SyncService {
    fn import_fixture(&self, id: &str, events: &[Change]) -> Result<usize> {
        self.capture()?;
        let mut store = self.store.lock().unwrap();
        let peer = store
            .lan_peer(id)?
            .filter(|peer| !peer.revoked)
            .ok_or(Error::Authentication)?;
        Self::import(&mut store, &peer, events)
    }
}
fn transfer(a: &SyncService, b: &SyncService) -> Result<()> {
    loop {
        a.capture()?;
        let cursor = b.store.lock().unwrap().lan_cursor(&a.identity.public.id)?;
        let events = a.store.lock().unwrap().lan_export(cursor)?;
        if events.is_empty() {
            return Ok(());
        }
        b.import_fixture(&a.identity.public.id, &events)?;
    }
}
#[test]
fn two_independent_profiles_preserve_personas_chats_memories_and_offline_backfill() {
    let a = service();
    let b = service();
    trust(&a, &b);
    trust(&b, &a);
    let persona = a
        .store
        .lock()
        .unwrap()
        .create_persona("星星", "喜欢天文")
        .unwrap();
    let memory = uuid::Uuid::new_v4().to_string();
    a.store
        .lock()
        .unwrap()
        .put_persona_memory(&persona.id, &memory, "A 的记忆")
        .unwrap();
    transfer(&a, &b).unwrap();
    transfer(&b, &a).unwrap();
    assert_eq!(b.store.lock().unwrap().personas().unwrap().len(), 3);
    b.store.lock().unwrap().select_persona(&persona.id).unwrap();
    assert_eq!(
        b.store
            .lock()
            .unwrap()
            .memories_for_persona(&persona.id)
            .unwrap()[0]
            .text,
        "A 的记忆"
    );
    // B is offline from A: local writes to the imported permanent persona still work.
    let request = StartChat {
        request_id: uuid::Uuid::new_v4().to_string(),
        conversation_id: persona.main_conversation_id.clone(),
        text: Some("离线消息".into()),
        regenerate_user_id: None,
    };
    b.store
        .lock()
        .unwrap()
        .begin_chat(&request, &ChatSettings::default())
        .unwrap();
    b.store
        .lock()
        .unwrap()
        .finish_chat(&request.request_id, "", "interrupted", None, None, None)
        .unwrap();
    transfer(&b, &a).unwrap();
    transfer(&b, &a).unwrap();
    assert_eq!(
        a.store
            .lock()
            .unwrap()
            .chat_messages(&persona.main_conversation_id)
            .unwrap()
            .iter()
            .filter(|m| m.role == "user")
            .count(),
        1
    );
    b.store
        .lock()
        .unwrap()
        .delete_persona_memory(&persona.id, &memory)
        .unwrap();
    transfer(&b, &a).unwrap();
    assert!(
        a.store
            .lock()
            .unwrap()
            .memories_for_persona(&persona.id)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        a.store.lock().unwrap().diagnostics().unwrap().integrity,
        "ok"
    );
    a.stop();
    b.stop();
}
#[test]
fn real_tls_persona_recycle_restore_and_delete_survive_offline_edits() {
    use companion_core::recycle::RecycleAction;
    let pc = service_named("Windows 回收站夹具");
    let phone = service_named("Android 回收站夹具");
    pc.store
        .lock()
        .unwrap()
        .set_device_platform("windows")
        .unwrap();
    phone
        .store
        .lock()
        .unwrap()
        .set_device_platform("android")
        .unwrap();
    let persona = pc
        .store
        .lock()
        .unwrap()
        .create_persona("合成可回收人格", "喜欢画画")
        .unwrap();
    let p = &persona.id;
    synthetic_chat(
        &pc,
        &persona.main_conversation_id,
        "我在合成回收站夹具写了消息。",
    );
    pc.capture().unwrap();
    phone.capture().unwrap();
    let code = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, false)
        .unwrap();
    phone.pair_scanned(&code.text).unwrap();
    phone.tick().unwrap();
    assert_eq!(phone.store.lock().unwrap().persona(p).unwrap().id, *p);
    pc.store
        .lock()
        .unwrap()
        .change_recycle(RecycleAction::Trash {
            persona_id: p.clone(),
        })
        .unwrap();
    phone.tick().unwrap();
    {
        let mut s = phone.store.lock().unwrap();
        let entry = s.recycled_personas().unwrap().pop().unwrap().entry;
        s.change_recycle(RecycleAction::Restore { entry }).unwrap();
    }
    phone.tick().unwrap();
    assert_eq!(pc.store.lock().unwrap().persona(p).unwrap().id, *p);
    phone
        .store
        .lock()
        .unwrap()
        .change_recycle(RecycleAction::Trash {
            persona_id: p.clone(),
        })
        .unwrap();
    phone.tick().unwrap();
    {
        let mut s = pc.store.lock().unwrap();
        let entry = s.recycled_personas().unwrap().pop().unwrap().entry;
        s.change_recycle(RecycleAction::Purge {
            entries: vec![entry],
        })
        .unwrap();
    }
    {
        let mut s = phone.store.lock().unwrap();
        let entry = s.recycled_personas().unwrap().pop().unwrap().entry;
        s.change_recycle(RecycleAction::Restore { entry }).unwrap();
        s.put_persona_memory(p, &uuid::Uuid::new_v4().to_string(), "断线后的合成夹具记忆")
            .unwrap();
    }
    for _ in 0..3 {
        phone.tick().unwrap();
    }
    for device in [&pc, &phone] {
        let s = device.store.lock().unwrap();
        assert!(s.persona(p).is_err() && s.recycled_personas().unwrap().is_empty());
        assert_eq!(s.diagnostics().unwrap().integrity, "ok");
    }
    pc.stop();
    phone.stop();
}

#[test]
fn signatures_tamper_duplicates_gaps_unknown_origin_and_revocation() {
    let a = service();
    let b = service();
    trust(&a, &b);
    trust(&b, &a);
    a.capture().unwrap();
    let events = a.store.lock().unwrap().lan_export(0).unwrap();
    assert!(!events.is_empty());
    let mut bad = events.clone();
    bad[0].clock += 1;
    assert!(b.import_fixture(&a.identity.public.id, &bad).is_err());
    assert!(
        b.import_fixture(&a.identity.public.id, &events[1..])
            .is_err()
    );
    b.import_fixture(&a.identity.public.id, &events).unwrap();
    assert_eq!(b.import_fixture(&a.identity.public.id, &events).unwrap(), 0);
    b.revoke(&a.identity.public.id).unwrap();
    assert!(b.import_fixture(&a.identity.public.id, &events).is_err());
    let c = service();
    assert!(c.import_fixture(&a.identity.public.id, &events).is_err());
    a.stop();
    b.stop();
    c.stop();
}
#[test]
fn field_conflicts_keep_both_revisions_and_delete_always_wins() {
    let a = service();
    let b = service();
    trust(&a, &b);
    trust(&b, &a);
    transfer(&a, &b).unwrap();
    transfer(&b, &a).unwrap();
    let persona = a.store.lock().unwrap().profile_id.clone();
    let mut pa = a.store.lock().unwrap().persona_settings(&persona).unwrap();
    let mut pb = pa.clone();
    pa.user_title = "甲".into();
    pb.personality = "乙的性格".into();
    a.store
        .lock()
        .unwrap()
        .save_persona_settings(&persona, &pa)
        .unwrap();
    b.store
        .lock()
        .unwrap()
        .save_persona_settings(&persona, &pb)
        .unwrap();
    transfer(&a, &b).unwrap();
    transfer(&b, &a).unwrap();
    for s in [&a, &b] {
        let p = s.store.lock().unwrap().persona_settings(&persona).unwrap();
        assert_eq!(p.user_title, "甲");
        assert_eq!(p.personality, "乙的性格");
    }
    let id = uuid::Uuid::new_v4().to_string();
    a.store
        .lock()
        .unwrap()
        .put_persona_memory(&persona, &id, "原文")
        .unwrap();
    transfer(&a, &b).unwrap();
    a.store
        .lock()
        .unwrap()
        .delete_persona_memory(&persona, &id)
        .unwrap();
    b.store
        .lock()
        .unwrap()
        .put_persona_memory(&persona, &id, "迟到编辑")
        .unwrap();
    transfer(&a, &b).unwrap();
    transfer(&b, &a).unwrap();
    for s in [&a, &b] {
        assert!(
            s.store
                .lock()
                .unwrap()
                .memories_for_persona(&persona)
                .unwrap()
                .is_empty()
        );
    }
    a.stop();
    b.stop();
}
#[test]
fn pair_requires_both_confirmations_token_expiry_and_private_addresses() {
    let a = service();
    let b = service();
    let code = a.invite().unwrap();
    assert!(code.svg.contains("<svg"));
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("phase2-qr.json"),
        serde_json::to_vec(&serde_json::json!({"text":code.text,"svg":code.svg})).unwrap(),
    )
    .unwrap();
    let invite: Invitation = serde_json::from_str(&code.text).unwrap();
    assert_eq!(unhex(&invite.token).unwrap().len(), 32);
    let signature = b.identity.sign(
        &pair_bytes(
            &invite.session,
            &invite.token,
            &b.identity.public,
            &a.identity.public.certificate,
            false,
        )
        .unwrap(),
    );
    assert!(matches!(
        a.handle_pair(PairRequest::Pair {
            session: invite.session.clone(),
            token: invite.token.clone(),
            identity: b.identity.public.clone(),
            signature,
            tls_signature: b
                .identity
                .sign_tls(
                    &pair_bytes(
                        &invite.session,
                        &invite.token,
                        &b.identity.public,
                        &a.identity.public.certificate,
                        false
                    )
                    .unwrap()
                )
                .unwrap(),
            confirm: false
        })
        .unwrap(),
        Reply::Waiting
    ));
    assert!(a.store.lock().unwrap().lan_peers().unwrap().is_empty());
    a.confirm(&b.identity.public.id).unwrap();
    assert!(a.store.lock().unwrap().lan_peers().unwrap().is_empty());
    let signature = b.identity.sign(
        &pair_bytes(
            &invite.session,
            &invite.token,
            &b.identity.public,
            &a.identity.public.certificate,
            true,
        )
        .unwrap(),
    );
    assert!(matches!(
        a.handle_pair(PairRequest::Pair {
            session: invite.session.clone(),
            token: invite.token.clone(),
            identity: b.identity.public.clone(),
            signature,
            tls_signature: b
                .identity
                .sign_tls(
                    &pair_bytes(
                        &invite.session,
                        &invite.token,
                        &b.identity.public,
                        &a.identity.public.certificate,
                        true
                    )
                    .unwrap()
                )
                .unwrap(),
            confirm: true
        })
        .unwrap(),
        Reply::Paired { .. }
    ));
    a.invite().unwrap();
    a.window.lock().unwrap().as_mut().unwrap().expires = Instant::now() - Duration::from_secs(1);
    assert!(
        a.handle_pair(PairRequest::Pair {
            session: "wrong".into(),
            token: random().unwrap(),
            identity: b.identity.public.clone(),
            signature: String::new(),
            tls_signature: String::new(),
            confirm: true
        })
        .is_err()
    );
    assert!(transport::address("8.8.8.8:443").is_err());
    assert!(transport::address("example.com:443").is_err());
    assert!(transport::address("192.168.1.5:1421").is_ok());
    a.stop();
    b.stop();
}
#[test]
fn accepted_nonblocking_socket_waits_for_real_tls_client() {
    // Windows accept inherits the listener's nonblocking mode. Force that mode
    // on every OS and delay ClientHello so a premature WouldBlock is observable.
    let server = service();
    let client = service();
    trust(&server, &client);
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let endpoint = listener.local_addr().unwrap();
    let (ready, accepted) = std::sync::mpsc::channel();
    let incoming = server.clone();
    let worker = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream.set_nonblocking(true).unwrap();
        ready.send(()).unwrap();
        incoming.incoming(stream)
    });
    let socket = TcpStream::connect(endpoint).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    socket
        .set_write_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    accepted.recv_timeout(Duration::from_secs(8)).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName};
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from(
            unhex(&server.identity.public.certificate).unwrap(),
        ))
        .unwrap();
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .unwrap()
    .with_root_certificates(roots)
    .with_client_auth_cert(
        vec![CertificateDer::from(
            unhex(&client.identity.public.certificate).unwrap(),
        )],
        PrivatePkcs8KeyDer::from(client.identity.key.to_vec()).into(),
    )
    .unwrap();
    let connection = rustls::ClientConnection::new(
        Arc::new(config),
        ServerName::try_from("deepseek.local").unwrap(),
    )
    .unwrap();
    let mut tls = rustls::StreamOwned::new(connection, socket);
    transport::write(
        &mut tls,
        &AuthenticatedRequest::Exchange {
            schema: companion_core::storage::SCHEMA_VERSION,
            id: client.identity.public.id.clone(),
            cursor: 0,
            events: vec![],
        },
    )
    .unwrap();
    let reply: Reply = transport::read(&mut tls).unwrap();
    assert!(matches!(reply, Reply::Batch { .. }));
    assert_eq!(
        tls.conn.protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_3)
    );
    worker.join().unwrap().unwrap();
    server.stop();
    client.stop();
}

#[test]
fn real_tls13_mutual_auth_pinning_and_reconnect() {
    let a = service();
    let b = service();
    trust(&a, &b);
    trust(&b, &a);
    let address = format!("127.0.0.1:{}", a.port);
    b.exchange(&peer(&a.identity.public, Some(address.clone())), &address)
        .unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    b.store
        .lock()
        .unwrap()
        .put(
            Entity::Memory,
            &id,
            serde_json::json!({"text":"TLS 离线补传"}),
        )
        .unwrap();
    b.exchange(&peer(&a.identity.public, Some(address.clone())), &address)
        .unwrap();
    let foreign = service();
    let result: Result<Reply> = transport::request(
        &b.identity,
        &address,
        &foreign.identity.public.certificate,
        true,
        &AuthenticatedRequest::Exchange {
            schema: companion_core::storage::SCHEMA_VERSION,
            id: b.identity.public.id.clone(),
            cursor: 0,
            events: vec![],
        },
    );
    assert!(result.is_err());
    let sync = AuthenticatedRequest::Exchange {
        schema: companion_core::storage::SCHEMA_VERSION,
        id: b.identity.public.id.clone(),
        cursor: 0,
        events: vec![],
    };
    let result: Result<Reply> =
        transport::client_request(None, &address, &a.identity.public.certificate, false, &sync);
    assert!(result.is_err());
    let result: Result<Reply> = transport::request(
        &foreign.identity,
        &address,
        &a.identity.public.certificate,
        true,
        &sync,
    );
    assert!(result.is_err());
    a.revoke(&b.identity.public.id).unwrap();
    assert!(
        b.exchange(&peer(&a.identity.public, None), &address)
            .is_err()
    );
    a.stop();
    b.stop();
    foreign.stop();
}

#[test]
fn paginated_incremental_batches_ack_only_committed_data_and_survive_reopen() {
    let a = service();
    let b = service();
    trust(&a, &b);
    trust(&b, &a);
    for i in 0..100 {
        a.store
            .lock()
            .unwrap()
            .put(
                Entity::Memory,
                &uuid::Uuid::new_v4().to_string(),
                serde_json::json!({"text":format!("分页记忆 {i}")}),
            )
            .unwrap();
    }
    a.capture().unwrap();
    let page = a.store.lock().unwrap().lan_export(0).unwrap();
    assert_eq!(page.len(), 64);
    let old = b
        .store
        .lock()
        .unwrap()
        .lan_cursor(&a.identity.public.id)
        .unwrap();
    let mut malformed = page.clone();
    malformed.last_mut().unwrap().signature = "00".repeat(64);
    assert!(b.import_fixture(&a.identity.public.id, &malformed).is_err());
    assert_eq!(
        b.store
            .lock()
            .unwrap()
            .lan_cursor(&a.identity.public.id)
            .unwrap(),
        old
    );
    transfer(&a, &b).unwrap();
    assert_eq!(
        b.store
            .lock()
            .unwrap()
            .memories_for_persona(&a.store.lock().unwrap().profile_id)
            .unwrap()
            .len(),
        100
    );
    a.stop();
    b.stop();
}
#[test]
fn concurrent_same_field_retains_losing_candidate_and_converges() {
    let a = service();
    let b = service();
    trust(&a, &b);
    trust(&b, &a);
    transfer(&a, &b).unwrap();
    transfer(&b, &a).unwrap();
    let persona = a.store.lock().unwrap().profile_id.clone();
    for (s, name) in [(&a, "甲"), (&b, "乙")] {
        let mut prefs = s.store.lock().unwrap().persona_settings(&persona).unwrap();
        prefs.user_title = name.into();
        s.store
            .lock()
            .unwrap()
            .save_persona_settings(&persona, &prefs)
            .unwrap();
        s.capture().unwrap();
    }
    transfer(&a, &b).unwrap();
    transfer(&b, &a).unwrap();
    assert_eq!(
        a.store
            .lock()
            .unwrap()
            .persona_settings(&persona)
            .unwrap()
            .user_title,
        b.store
            .lock()
            .unwrap()
            .persona_settings(&persona)
            .unwrap()
            .user_title
    );
    for s in [&a, &b] {
        assert!(!s.store.lock().unwrap().lan_conflicts().unwrap().is_empty());
    }
    a.stop();
    b.stop();
}
#[test]
fn signing_identity_restores_from_same_secure_slot_and_secrets_do_not_enter_outbox() {
    let vault = MemoryVault(Mutex::new(None));
    let id = uuid::Uuid::new_v4().to_string();
    let a = Identity::load(&id, "A", &vault).unwrap();
    let b = Identity::load(&id, "A", &vault).unwrap();
    assert_eq!(a.public, b.public);
    verify(&a.public.signing_key, b"restore", &b.sign(b"restore")).unwrap();
    let s = service();
    s.capture().unwrap();
    let wire = serde_json::to_string(&s.store.lock().unwrap().lan_export(0).unwrap()).unwrap();
    assert!(!wire.contains("secret_ref"));
    assert!(!wire.contains("identity_public_key"));
    assert!(!wire.contains("credential_ref"));
    assert!(!wire.contains("lease_boot_id"));
    s.stop();
}

#[test]
fn actual_disconnect_restart_same_identity_and_offline_backfill() {
    let store = Arc::new(Mutex::new(Store::open(":memory:").unwrap()));
    let vault: Arc<dyn SecretStore> = Arc::new(MemoryVault(Mutex::new(None)));
    let a = SyncService::start(store.clone(), vault.clone(), "A", Arc::new(NoDiscovery)).unwrap();
    let b = service();
    trust(&a, &b);
    trust(&b, &a);
    let original = a.identity.public.clone();
    let endpoint = format!("127.0.0.1:{}", a.port);
    b.exchange(&peer(&original, None), &endpoint).unwrap();
    a.stop();
    std::thread::sleep(Duration::from_millis(250));
    assert!(b.exchange(&peer(&original, None), &endpoint).is_err());
    let persona = b.store.lock().unwrap().profile_id.clone();
    b.store
        .lock()
        .unwrap()
        .put_persona_memory(
            &persona,
            &uuid::Uuid::new_v4().to_string(),
            "断线期间的记忆",
        )
        .unwrap();
    let restarted = SyncService::start(store, vault, "A", Arc::new(NoDiscovery)).unwrap();
    assert_eq!(restarted.identity.public, original);
    let endpoint = format!("127.0.0.1:{}", restarted.port);
    b.exchange(&peer(&original, None), &endpoint).unwrap();
    assert_eq!(
        restarted
            .store
            .lock()
            .unwrap()
            .memories_for_persona(&persona)
            .unwrap()[0]
            .text,
        "断线期间的记忆"
    );
    restarted.stop();
    b.stop();
}

#[test]
fn copied_public_certificate_cannot_prove_its_tls_private_key() {
    let a = service();
    let b = service();
    let proof = b"DeepSeek-Niang/LAN/pair/v2/bound-identity";
    let signature = b.identity.sign_tls(proof).unwrap();
    assert!(identity::verify_tls(&a.identity.public.certificate, proof, &signature).is_err());
    identity::verify_tls(&b.identity.public.certificate, proof, &signature).unwrap();
    a.stop();
    b.stop();
}

#[test]
fn real_bootstrap_tls_pairing_both_confirmations_then_mutual_sync() {
    let a = service();
    let b = service();
    let code = a.invite().unwrap();
    let address = format!("127.0.0.1:{}", a.port);
    b.request_pair(&code.text, &address).unwrap();
    assert_eq!(a.status().unwrap().pending.len(), 1);
    assert_eq!(b.status().unwrap().pending.len(), 1);
    assert!(a.store.lock().unwrap().lan_peers().unwrap().is_empty());
    a.confirm(&b.identity.public.id).unwrap();
    b.confirm(&a.identity.public.id).unwrap();
    b.tick().unwrap();
    assert_eq!(a.store.lock().unwrap().lan_peers().unwrap().len(), 1);
    assert_eq!(b.store.lock().unwrap().lan_peers().unwrap().len(), 1);
    assert_eq!(a.store.lock().unwrap().personas().unwrap().len(), 2);
    assert_eq!(b.store.lock().unwrap().personas().unwrap().len(), 2);
    a.stop();
    b.stop();
}

#[test]
fn quick_scan_real_tls_pairs_once_and_syncs_without_extra_confirmation() {
    let pc = service_named("Windows 电脑");
    let phone = service_named("Android 手机");
    let persona = pc
        .store
        .lock()
        .unwrap()
        .create_persona("扫码空间", "合成测试")
        .unwrap();
    let address = format!("127.0.0.1:{}", pc.port);
    let code = pc.make_invite(vec![address], true, false).unwrap();
    assert!(pc.status().unwrap().pairing_code_active);
    phone.pair_scanned_and_schedule_sync(&code.text).unwrap();
    assert!(
        phone
            .store
            .lock()
            .unwrap()
            .lan_peer(&pc.identity.public.id)
            .unwrap()
            .is_some()
    );
    phone.tick().unwrap();
    assert!(!pc.status().unwrap().pairing_code_active);
    assert!(
        phone
            .store
            .lock()
            .unwrap()
            .personas()
            .unwrap()
            .iter()
            .any(|p| p.id == persona.id)
    );
    let request = StartChat {
        request_id: uuid::Uuid::new_v4().to_string(),
        conversation_id: persona.main_conversation_id.clone(),
        text: Some("扫码后的消息".into()),
        regenerate_user_id: None,
    };
    phone
        .store
        .lock()
        .unwrap()
        .begin_chat(&request, &ChatSettings::default())
        .unwrap();
    phone
        .store
        .lock()
        .unwrap()
        .finish_chat(&request.request_id, "", "interrupted", None, None, None)
        .unwrap();
    phone.tick().unwrap();
    assert!(
        pc.store
            .lock()
            .unwrap()
            .chat_messages(&persona.main_conversation_id)
            .unwrap()
            .iter()
            .any(|m| m.content == "扫码后的消息")
    );
    assert!(phone.pair_scanned(&code.text).is_err());
    let other = service();
    assert!(other.pair_scanned(&code.text).is_err());
    pc.revoke(&phone.identity.public.id).unwrap();
    assert!(phone.pair_scanned(&code.text).is_err());
    let qr = pc
        .make_invite(vec![format!("192.168.1.20:{}", pc.port)], true, false)
        .unwrap();
    let invite = invitation::decode(&qr.text).unwrap();
    assert_eq!(invite.identity.certificate, pc.identity.public.certificate);
    assert_eq!(invite.identity.name, "Windows 电脑");
    let legacy = serde_json::to_string(&invite).unwrap();
    assert_eq!(
        invitation::decode(&legacy).unwrap().identity.id,
        invite.identity.id
    );
    let compact_width = qrcode::QrCode::new(qr.text.as_bytes()).unwrap().width();
    let legacy_width = qrcode::QrCode::new(legacy.as_bytes()).unwrap().width();
    assert!(
        compact_width * 10 <= legacy_width * 8,
        "QR width comparison: {legacy_width} -> {compact_width}"
    );
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/phase2-quick-qr.json");
    std::fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({"text":qr.text,"svg":qr.svg,"compact_width":compact_width,"legacy_width":legacy_width})).unwrap(),
    )
    .unwrap();
    pc.stop();
    phone.stop();
    other.stop();
}

#[test]
fn qr_quick_flag_cannot_replace_desktop_consent_in_legacy_pairing() {
    let pc = service();
    let phone = service();
    let legacy = pc.invite().unwrap();
    let mut qr: serde_json::Value = serde_json::from_str(&legacy.text).unwrap();
    assert!(qr.get("quick").is_none() && qr.get("addresses").is_none());
    qr["quick"] = serde_json::json!(true);
    qr["addresses"] = serde_json::json!([format!("127.0.0.1:{}", pc.port)]);
    assert!(matches!(
        phone.pair_scanned(&qr.to_string()),
        Err(Error::Version)
    ));
    qr["version"] = serde_json::json!(QUICK_VERSION);
    assert!(matches!(
        phone.pair_scanned(&qr.to_string()),
        Err(Error::Confirmation)
    ));
    assert!(pc.store.lock().unwrap().lan_peers().unwrap().is_empty());
    assert!(phone.store.lock().unwrap().lan_peers().unwrap().is_empty());
    pc.stop();
    phone.stop();
}

#[test]
fn scan_validates_all_endpoints_before_any_network_request() {
    let pc = service();
    let phone = service();
    let code = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, false)
        .unwrap();
    let original = serde_json::to_value(invitation::decode(&code.text).unwrap()).unwrap();
    for invalid in [
        "8.8.8.8:443",
        "example.com:443",
        "0.0.0.0:80",
        "192.168.1.2:0",
    ] {
        let mut qr = original.clone();
        qr["addresses"] = serde_json::json!([format!("127.0.0.1:{}", pc.port), invalid]);
        assert!(matches!(
            phone.pair_scanned(&qr.to_string()),
            Err(Error::Address)
        ));
        assert!(pc.status().unwrap().pending.is_empty());
    }
    pc.stop();
    phone.stop();
}

#[test]
fn quick_qr_expiry_cancellation_and_attempt_limit_are_enforced() {
    let pc = service();
    let phone = service();
    let endpoints = vec![format!("127.0.0.1:{}", pc.port)];
    let code = pc.make_invite(endpoints.clone(), true, false).unwrap();
    pc.window.lock().unwrap().as_mut().unwrap().expires = Instant::now() - Duration::from_secs(1);
    assert!(phone.pair_scanned(&code.text).is_err());
    let code = pc.make_invite(endpoints.clone(), true, false).unwrap();
    pc.cancel_pair();
    assert!(phone.pair_scanned(&code.text).is_err());
    let code = pc.make_invite(endpoints, true, false).unwrap();
    let mut invalid = serde_json::to_value(invitation::decode(&code.text).unwrap()).unwrap();
    invalid["token"] = serde_json::json!("00".repeat(32));
    for _ in 0..5 {
        assert!(phone.pair_scanned(&invalid.to_string()).is_err());
    }
    assert!(phone.pair_scanned(&code.text).is_err());
    pc.stop();
    phone.stop();
}

fn synthetic_chat(service: &SyncService, conversation: &str, text: &str) -> String {
    let mut store = service.store.lock().unwrap();
    let request = StartChat {
        request_id: uuid::Uuid::new_v4().to_string(),
        conversation_id: conversation.into(),
        text: Some(text.into()),
        regenerate_user_id: None,
    };
    let prepared = store
        .begin_chat(&request, &ChatSettings::default())
        .unwrap();
    store
        .finish_chat(
            &request.request_id,
            "合成测试回复",
            "complete",
            None,
            None,
            None,
        )
        .unwrap();
    prepared.user_message_id
}

#[test]
fn qr_pairing_uses_one_host_persona_and_preserves_ids_across_repeat_scan_and_offline_resume() {
    // Real pinned TLS + mutual TLS sockets and real independent SQLite databases.
    // Discovery/vault are isolated test adapters; no physical phone or model is claimed.
    let pc = service_named("Windows 电脑");
    let phone = service_named("Android 手机");
    let host = pc.store.lock().unwrap().profile_id.clone();
    let initial_phone = phone.store.lock().unwrap().profile_id.clone();
    let old_phone_message = synthetic_chat(&phone, &initial_phone, "配对前的手机聊天");
    let old_pc_message = synthetic_chat(&pc, &host, "配对前的电脑聊天");
    let memory = uuid::Uuid::new_v4().to_string();
    phone
        .store
        .lock()
        .unwrap()
        .put_persona_memory(&initial_phone, &memory, "配对前手机记忆")
        .unwrap();
    let mut settings = pc.store.lock().unwrap().persona_settings(&host).unwrap();
    settings.character_name = "电脑端原人格".into();
    settings.personality = "合成测试：喜欢海边，保持独立性".into();
    pc.store
        .lock()
        .unwrap()
        .save_persona_settings(&host, &settings)
        .unwrap();
    let code = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, false)
        .unwrap();
    phone.pair_scanned(&code.text).unwrap();
    for _ in 0..3 {
        phone.tick().unwrap();
    }
    {
        let a = pc.store.lock().unwrap();
        let b = phone.store.lock().unwrap();
        assert_eq!(a.personas().unwrap().len(), 1);
        assert_eq!(b.personas().unwrap().len(), 1); // 1
        assert_eq!(b.active_persona_id().unwrap(), host); // 2
        assert_eq!(
            b.persona(&host).unwrap().name,
            a.persona(&host).unwrap().name
        ); // 3
        assert_eq!(
            b.persona(&host).unwrap().avatar_resource,
            a.persona(&host).unwrap().avatar_resource
        ); // 4
        assert_eq!(b.persona_settings(&host).unwrap(), settings);
        assert_eq!(
            b.persona_settings(&host)
                .unwrap()
                .system_prompt(&Default::default()),
            settings.system_prompt(&Default::default())
        ); // 5
        assert_eq!(
            b.persona_summary(&host).unwrap().relationship,
            a.persona_summary(&host).unwrap().relationship
        ); // 6
        assert_eq!(b.memories_for_persona(&host).unwrap()[0].id, memory);
        assert_eq!(
            a.memories_for_persona(&host).unwrap()[0].text,
            "配对前手机记忆"
        ); // 7
        for s in [&a, &b] {
            let ids = s
                .chat_messages(&host)
                .unwrap()
                .into_iter()
                .map(|m| m.id)
                .collect::<Vec<_>>();
            assert!(ids.contains(&old_phone_message) && ids.contains(&old_pc_message));
        } // 12
    }
    let mobile_id = synthetic_chat(&phone, &host, "手机到电脑");
    phone.tick().unwrap();
    assert!(
        pc.store
            .lock()
            .unwrap()
            .chat_messages(&host)
            .unwrap()
            .iter()
            .any(|m| m.id == mobile_id)
    ); // 8
    let pc_id = synthetic_chat(&pc, &host, "电脑到手机");
    phone.tick().unwrap();
    assert!(
        phone
            .store
            .lock()
            .unwrap()
            .chat_messages(&host)
            .unwrap()
            .iter()
            .any(|m| m.id == pc_id)
    ); // 9
    let fresh_code = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, false)
        .unwrap();
    phone.pair_scanned(&fresh_code.text).unwrap();
    phone.tick().unwrap();
    assert_eq!(phone.store.lock().unwrap().personas().unwrap().len(), 1);
    assert_eq!(phone.store.lock().unwrap().lan_peers().unwrap().len(), 1); // 10
    // Local writes happen without a transfer; reconnect reuses the same identity/cursor.
    let offline_id = synthetic_chat(&phone, &host, "离线增量");
    phone.tick().unwrap();
    phone.tick().unwrap();
    let a = pc.store.lock().unwrap();
    let b = phone.store.lock().unwrap();
    assert_eq!(b.personas().unwrap().len(), 1);
    assert_eq!(a.personas().unwrap().len(), 1);
    assert_eq!(
        a.chat_messages(&host)
            .unwrap()
            .iter()
            .filter(|m| m.id == offline_id)
            .count(),
        1
    ); // 11
    drop(a);
    drop(b);
    pc.stop();
    phone.stop();
}

#[test]
fn pairing_never_merges_user_created_same_name_personas() {
    let pc = service();
    let phone = service();
    let custom = phone
        .store
        .lock()
        .unwrap()
        .create_persona("DeepSeek娘", "主人手动创建的人格")
        .unwrap();
    let code = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, false)
        .unwrap();
    phone.pair_scanned(&code.text).unwrap();
    phone.tick().unwrap();
    phone.tick().unwrap();
    assert_eq!(phone.store.lock().unwrap().personas().unwrap().len(), 2);
    assert_eq!(
        phone.store.lock().unwrap().persona(&custom.id).unwrap().id,
        custom.id
    );
    assert_eq!(
        phone
            .store
            .lock()
            .unwrap()
            .persona_settings(&custom.id)
            .unwrap()
            .personality,
        "主人手动创建的人格"
    );
    pc.stop();
    phone.stop();
}

#[test]
fn paired_canonical_persona_survives_actual_host_disconnect_and_restart() {
    let store = Arc::new(Mutex::new(Store::open(":memory:").unwrap()));
    let vault: Arc<dyn SecretStore> = Arc::new(MemoryVault(Mutex::new(None)));
    let pc = SyncService::start(
        store.clone(),
        vault.clone(),
        "Windows 电脑",
        Arc::new(NoDiscovery),
    )
    .unwrap();
    let phone = service_named("Android 手机");
    let host = store.lock().unwrap().profile_id.clone();
    let identity = pc.identity.public.clone();
    let address = format!("127.0.0.1:{}", pc.port);
    let code = pc.make_invite(vec![address.clone()], true, false).unwrap();
    phone.pair_scanned(&code.text).unwrap();
    phone.tick().unwrap();
    phone.tick().unwrap();
    pc.stop();
    std::thread::sleep(Duration::from_millis(250));
    assert!(phone.exchange(&peer(&identity, None), &address).is_err());
    let id = synthetic_chat(&phone, &host, "主机真实断线期间的消息");
    let restarted =
        SyncService::start(store, vault, "Windows 电脑", Arc::new(NoDiscovery)).unwrap();
    assert_eq!(restarted.identity.public, identity);
    let address = format!("127.0.0.1:{}", restarted.port);
    phone.reconnect(&identity.id, &address).unwrap();
    phone.tick().unwrap();
    phone.tick().unwrap();
    assert_eq!(
        phone.store.lock().unwrap().active_persona_id().unwrap(),
        host
    );
    for service in [&restarted, &phone] {
        let store = service.store.lock().unwrap();
        assert_eq!(store.personas().unwrap().len(), 1);
        assert_eq!(
            store
                .chat_messages(&host)
                .unwrap()
                .iter()
                .filter(|m| m.id == id)
                .count(),
            1
        );
    }
    restarted.stop();
    phone.stop();
}

#[test]
fn real_tls_sync_converges_bond_mood_memory_preferences_and_virtual_life() {
    let pc = service_named("Windows 电脑");
    let phone = service_named("Android 手机");
    pc.store
        .lock()
        .unwrap()
        .set_device_platform("windows")
        .unwrap();
    pc.capture().unwrap();
    phone.capture().unwrap();
    let host = pc.store.lock().unwrap().profile_id.clone();
    let code = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, false)
        .unwrap();
    phone.pair_scanned(&code.text).unwrap();
    phone.tick().unwrap();
    phone.tick().unwrap();
    synthetic_chat(&pc, &host, "请记住：我最喜欢的饮料是咖啡");
    synthetic_chat(&phone, &host, "谢谢你一直陪着我");
    let now = companion_core::chat::now_ms();
    pc.store
        .lock()
        .unwrap()
        .advance_companion_life(now, true)
        .unwrap();
    for _ in 0..3 {
        phone.tick().unwrap();
    }
    {
        let a = pc.store.lock().unwrap();
        let b = phone.store.lock().unwrap();
        assert_eq!(
            serde_json::to_value(a.bond_snapshot(&host).unwrap()).unwrap(),
            serde_json::to_value(b.bond_snapshot(&host).unwrap()).unwrap()
        );
        assert_eq!(
            serde_json::to_value(a.current_mood(&host, now + 1000).unwrap()).unwrap(),
            serde_json::to_value(b.current_mood(&host, now + 1000).unwrap()).unwrap()
        );
        let mut life_a = a.life_snapshot(&host, now + 1000).unwrap();
        let mut life_b = b.life_snapshot(&host, now + 1000).unwrap();
        assert_eq!(
            life_a.as_object_mut().unwrap().remove("can_control"),
            Some(serde_json::json!(true))
        );
        assert_eq!(
            life_b.as_object_mut().unwrap().remove("can_control"),
            Some(serde_json::json!(false))
        );
        assert_eq!(life_a, life_b);
        assert_eq!(
            a.managed_memories(&host).unwrap()[0].id,
            b.managed_memories(&host).unwrap()[0].id
        );
    }
    let memory = phone
        .store
        .lock()
        .unwrap()
        .managed_memories(&host)
        .unwrap()
        .remove(0);
    phone
        .store
        .lock()
        .unwrap()
        .edit_companion_memory(
            &host,
            &companion_core::companion::memory::MemoryEdit {
                id: Some(memory.id.clone()),
                expected_version: Some(memory.version),
                expected_revision: Some(memory.revision.clone()),
                text: "我最喜欢的饮料是红茶".into(),
                kind: "semantic".into(),
                importance_milli: 900,
                pinned: true,
                api_allowed: true,
                context: Some(companion_core::companion::intelligence::MemoryContext {
                    occurred_at_ms: now,
                    recall_allowed: true,
                    ..Default::default()
                }),
            },
        )
        .unwrap();
    let mut prefs = phone
        .store
        .lock()
        .unwrap()
        .companion_preferences(&host)
        .unwrap();
    prefs.memory_context = false;
    phone
        .store
        .lock()
        .unwrap()
        .save_companion_preferences(&host, &prefs)
        .unwrap();
    phone.tick().unwrap();
    phone.tick().unwrap();
    assert_eq!(
        pc.store.lock().unwrap().managed_memories(&host).unwrap()[0].text,
        "我最喜欢的饮料是红茶"
    );
    assert!(
        pc.store.lock().unwrap().managed_memories(&host).unwrap()[0]
            .context
            .recall_allowed
    );
    assert!(
        !pc.store
            .lock()
            .unwrap()
            .companion_preferences(&host)
            .unwrap()
            .memory_context
    );
    let later = now + 3 * 86_400_000;
    {
        let mut store = pc.store.lock().unwrap();
        prefs.memory_context = true;
        prefs.proactive_enabled = true;
        prefs.proactive_model_enabled = true;
        prefs.proactive_token_budget = 8192;
        prefs.quiet_start_minute = 0;
        prefs.quiet_end_minute = 0;
        store.save_companion_preferences(&host, &prefs).unwrap();
        store.stage_memory_recollection(later).unwrap();
        let (_, share, model) = store.next_proactive_target(later, true).unwrap().unwrap();
        assert!(model);
        let job = store
            .prepare_proactive_candidate(later, 100, Some(&share))
            .unwrap()
            .unwrap();
        assert!(job.recollection && job.prompt[1].content.contains("红茶"));
        let payload =
            r#"{"send":true,"intent":"recall","message":"刚才聊到饮料，想到了你爱喝的红茶。"}"#;
        assert!(
            store
                .finish_proactive_share(&job, later + 1000, 1100, payload, None, None)
                .unwrap()
        );
    }
    for _ in 0..3 {
        phone.tick().unwrap();
    }
    {
        let mut store = phone.store.lock().unwrap();
        store.stage_memory_recollection(later + 2000).unwrap();
        assert!(
            store
                .next_proactive_target(later + 2000, true)
                .unwrap()
                .is_none()
        );
        let life = store.life_snapshot(&host, later + 2000).unwrap();
        let share = &life["proactive_messages"][0];
        assert_eq!(share["source_memory_id"], memory.id);
        assert_eq!(share["intent"], "recall");
        assert_eq!(share["state"], "delivered");
        assert_eq!(
            store
                .chat_messages(&host)
                .unwrap()
                .iter()
                .filter(|row| row.content.contains("爱喝的红茶"))
                .count(),
            1
        );
    }
    phone
        .store
        .lock()
        .unwrap()
        .delete_persona_memory(&host, &memory.id)
        .unwrap();
    phone.tick().unwrap();
    phone.tick().unwrap();
    assert!(
        pc.store
            .lock()
            .unwrap()
            .managed_memories(&host)
            .unwrap()
            .is_empty()
    );
    pc.stop();
    phone.stop();
}

#[test]
fn existing_paired_android_adopts_authenticated_windows_authority_without_new_persona() {
    let pc = service_named("Windows 电脑");
    let phone = service_named("Android 手机");
    trust(&pc, &phone);
    trust(&phone, &pc);
    transfer(&pc, &phone).unwrap();
    transfer(&phone, &pc).unwrap();
    assert_eq!(phone.store.lock().unwrap().personas().unwrap().len(), 2);
    pc.configure_platform(true, false);
    phone.configure_platform(false, true);
    let address = format!("127.0.0.1:{}", pc.port);
    phone.reconnect(&pc.identity.public.id, &address).unwrap();
    phone.tick().unwrap();
    phone.tick().unwrap();
    assert_eq!(phone.store.lock().unwrap().personas().unwrap().len(), 1);
    assert_eq!(
        phone.store.lock().unwrap().active_persona_id().unwrap(),
        pc.store.lock().unwrap().profile_id
    );
    assert_eq!(pc.store.lock().unwrap().personas().unwrap().len(), 1);
    pc.stop();
    phone.stop();
}

#[test]
fn signed_but_false_relationship_evidence_is_rejected_atomically() {
    let a = service();
    let b = service();
    trust(&a, &b);
    trust(&b, &a);
    transfer(&a, &b).unwrap();
    transfer(&b, &a).unwrap();
    let p = a.store.lock().unwrap().profile_id.clone();
    synthetic_chat(&a, &p, "谢谢你一直陪着我");
    a.capture().unwrap();
    let cursor = b
        .store
        .lock()
        .unwrap()
        .lan_cursor(&a.identity.public.id)
        .unwrap();
    let original = a.store.lock().unwrap().lan_export(cursor).unwrap();
    let mut forged = original.clone();
    let event = forged
        .iter_mut()
        .find(|e| e.table == "companion_bond_events")
        .unwrap();
    event.row["kind"] = serde_json::json!("promise_kept");
    event
        .fields
        .insert("kind".into(), serde_json::json!("promise_kept"));
    event.signature = a.identity.sign(&event.signing_bytes().unwrap());
    assert!(b.import_fixture(&a.identity.public.id, &forged).is_err());
    assert_eq!(
        b.store
            .lock()
            .unwrap()
            .lan_cursor(&a.identity.public.id)
            .unwrap(),
        cursor
    );
    b.import_fixture(&a.identity.public.id, &original).unwrap();
    assert_eq!(
        b.store
            .lock()
            .unwrap()
            .bond_snapshot(&p)
            .unwrap()
            .applied_events,
        1
    );
    a.stop();
    b.stop();
}

#[test]
fn upgraded_v4_queued_persona_and_usage_rows_sync_over_real_tls_without_resigning_history() {
    let pc = service_named("旧库升级后的电脑");
    let phone = service_named("手机");
    trust(&pc, &phone);
    trust(&phone, &pc);
    let authority = pc.store.lock().unwrap().local_host_authority().unwrap();
    phone
        .store
        .lock()
        .unwrap()
        .bind_paired_host(&authority)
        .unwrap();
    let message = synthetic_chat(&pc, &authority.persona_id, "升级前已经保存的聊天");
    pc.capture().unwrap();
    let mut events = pc.store.lock().unwrap().lan_export(0).unwrap();
    let mut legacy_persona = false;
    let mut legacy_usage = false;
    for event in &mut events {
        let omitted = match event.table.as_str() {
            "personas" => {
                legacy_persona = true;
                Some("avatar_resource")
            }
            "api_usage_records" => {
                legacy_usage = true;
                Some("purpose")
            }
            _ => None,
        };
        if let Some(column) = omitted {
            // This is the actual v4 wire shape. Migration must keep the original
            // signed bytes; the new schema cannot rewrite a historical event.
            event.row.as_object_mut().unwrap().remove(column);
            event.fields.remove(column);
            event.signature = pc.identity.sign(&event.signing_bytes().unwrap());
        }
    }
    assert!(legacy_persona && legacy_usage);
    let reply: Reply = transport::request(
        &pc.identity,
        &format!("127.0.0.1:{}", phone.port),
        &phone.identity.public.certificate,
        true,
        &AuthenticatedRequest::Exchange {
            schema: companion_core::storage::SCHEMA_VERSION,
            id: pc.identity.public.id.clone(),
            cursor: 0,
            events: events.clone(),
        },
    )
    .unwrap();
    match reply {
        Reply::Batch { ack, .. } => assert_eq!(ack, events.last().unwrap().seq),
        Reply::Failure { code } => panic!("Legacy signed queue rejected: {code}"),
        _ => panic!("Expected an authenticated committed batch"),
    }
    // An identical replay must remain identical and idempotent, including its signature.
    assert_eq!(
        phone
            .import_fixture(&pc.identity.public.id, &events)
            .unwrap(),
        0
    );
    let store = phone.store.lock().unwrap();
    assert_eq!(store.personas().unwrap().len(), 1);
    assert_eq!(store.active_persona_id().unwrap(), authority.persona_id);
    assert_eq!(
        store
            .persona(&authority.persona_id)
            .unwrap()
            .avatar_resource,
        "deepseek-niang"
    );
    assert!(
        store
            .chat_messages(&authority.persona_id)
            .unwrap()
            .iter()
            .any(|m| m.id == message)
    );
    let usage = store
        .companion_daily_usage(&authority.persona_id, companion_core::chat::now_ms(), 480)
        .unwrap();
    assert_eq!(usage["by_purpose"]["chat"]["requests"], 1);
    drop(store);
    pc.stop();
    phone.stop();
}

#[test]
fn explicit_scan_copies_api_only_over_mutual_tls_and_never_into_qr_or_sqlite() {
    let pc = service_named("电脑");
    let phone = service_named("手机");
    pc.configure_platform(true, false);
    phone.configure_platform(false, true);
    let source = Arc::new(MemoryVault(Mutex::new(None)));
    let target = Arc::new(MemoryVault(Mutex::new(None)));
    let key = Secret::new("fixture-only-deepseek-api-handoff-1".into()).unwrap();
    source.set(&key).unwrap();
    pc.configure_api_vault(source.clone()).unwrap();
    phone.configure_api_vault(target.clone()).unwrap();
    let qr = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, true)
        .unwrap();
    assert!(!qr.text.contains(key.expose()) && !qr.svg.contains(key.expose()));
    phone.pair_scanned(&qr.text).unwrap();
    assert!(target.get().unwrap().expose() == key.expose());
    assert_eq!(
        phone.status().unwrap().peers[0]
            .api_configuration
            .as_deref(),
        Some("received")
    );
    assert_eq!(phone.store.lock().unwrap().personas().unwrap().len(), 1);
    assert_eq!(pc.store.lock().unwrap().personas().unwrap().len(), 1);
    for s in [&pc, &phone] {
        s.capture().unwrap();
        let wire = serde_json::to_string(&s.store.lock().unwrap().lan_export(0).unwrap()).unwrap();
        assert!(!wire.contains(key.expose()));
        assert!(
            !serde_json::to_string(&s.status().unwrap())
                .unwrap()
                .contains(key.expose())
        );
    }
    // Changing the computer key does not silently modify an already paired phone.
    let replacement = Secret::new("fixture-only-deepseek-api-handoff-2".into()).unwrap();
    source.set(&replacement).unwrap();
    phone.tick().unwrap();
    assert!(target.get().unwrap().expose() == key.expose());
    let next = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, true)
        .unwrap();
    phone.pair_scanned(&next.text).unwrap();
    assert!(target.get().unwrap().expose() == key.expose());
    assert_eq!(
        phone.status().unwrap().peers[0]
            .api_configuration
            .as_deref(),
        Some("configuration_conflict")
    );
    assert_eq!(phone.store.lock().unwrap().personas().unwrap().len(), 1);
    pc.stop();
    phone.stop();
}

#[test]
fn key_handoff_rejects_anonymous_other_device_wrong_token_expiry_and_revocation() {
    let pc = service();
    let phone = service();
    let other = service();
    pc.configure_platform(true, false);
    let source = Arc::new(MemoryVault(Mutex::new(Some(
        "fixture-only-secret-handoff".into(),
    ))));
    pc.configure_api_vault(source).unwrap();
    phone
        .configure_api_vault(Arc::new(MemoryVault(Mutex::new(None))))
        .unwrap();
    let qr = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, true)
        .unwrap();
    phone.pair_scanned(&qr.text).unwrap();
    trust(&pc, &other);
    trust(&other, &pc);
    let invite: Invitation = invitation::decode(&qr.text).unwrap();
    let request = |token: String| AuthenticatedRequest::CredentialHandoff {
        session: invite.session.clone(),
        token,
        id: phone.identity.public.id.clone(),
    };
    let endpoint = format!("127.0.0.1:{}", pc.port);
    let anonymous: Result<Reply> = transport::client_request(
        None,
        &endpoint,
        &pc.identity.public.certificate,
        false,
        &request(invite.token.clone()),
    );
    assert!(anonymous.is_err());
    let wrong_device: Result<Reply> = transport::request(
        &other.identity,
        &endpoint,
        &pc.identity.public.certificate,
        true,
        &request(invite.token.clone()),
    );
    assert!(wrong_device.is_err());
    for token in ["00".repeat(32), invite.token.clone()] {
        let reply: Reply = transport::request(
            &phone.identity,
            &endpoint,
            &pc.identity.public.certificate,
            true,
            &request(token),
        )
        .unwrap();
        assert!(matches!(reply, Reply::Failure { .. }));
    }
    pc.window.lock().unwrap().as_mut().unwrap().expires = Instant::now();
    let result: Reply = transport::request(
        &phone.identity,
        &endpoint,
        &pc.identity.public.certificate,
        true,
        &request(invite.token.clone()),
    )
    .unwrap();
    assert!(matches!(result, Reply::Failure { .. }));
    pc.revoke(&phone.identity.public.id).unwrap();
    assert!(
        transport::request::<_, Reply>(
            &phone.identity,
            &endpoint,
            &pc.identity.public.certificate,
            true,
            &request(invite.token)
        )
        .is_err()
    );
    pc.stop();
    phone.stop();
    other.stop();
}

#[test]
fn phone_secure_storage_failure_keeps_the_authenticated_persona_and_chat_sync() {
    struct WriteFailure;
    impl SecretStore for WriteFailure {
        fn backend_name(&self) -> &'static str {
            "fixture unavailable vault"
        }
        fn get(&self) -> std::result::Result<Secret, VaultError> {
            Err(VaultError::Missing)
        }
        fn set(&self, _: &Secret) -> std::result::Result<(), VaultError> {
            Err(VaultError::Unavailable)
        }
        fn delete(&self) -> std::result::Result<(), VaultError> {
            Err(VaultError::Unavailable)
        }
    }
    let pc = service();
    let phone = service();
    pc.configure_platform(true, false);
    pc.configure_api_vault(Arc::new(MemoryVault(Mutex::new(Some(
        "fixture-only-api-secret".into(),
    )))))
    .unwrap();
    phone.configure_api_vault(Arc::new(WriteFailure)).unwrap();
    let persona = pc.store.lock().unwrap().profile_id.clone();
    let message = synthetic_chat(&pc, &persona, "应保留的同步聊天");
    let qr = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, true)
        .unwrap();
    assert!(matches!(
        phone.pair_scanned(&qr.text),
        Err(Error::KeyTransfer)
    ));
    let store = phone.store.lock().unwrap();
    assert_eq!(store.personas().unwrap().len(), 1);
    assert!(
        store
            .chat_messages(&persona)
            .unwrap()
            .iter()
            .any(|m| m.id == message)
    );
    drop(store);
    assert_eq!(
        phone.status().unwrap().peers[0]
            .api_configuration
            .as_deref(),
        Some("secure_storage_error")
    );
    pc.stop();
    phone.stop();
}

#[test]
fn scanning_a_computer_without_api_key_preserves_the_phone_key() {
    let pc = service();
    let phone = service();
    pc.configure_platform(true, false);
    pc.configure_api_vault(Arc::new(MemoryVault(Mutex::new(None))))
        .unwrap();
    let target = Arc::new(MemoryVault(Mutex::new(Some(
        "fixture-only-existing-phone-key".into(),
    ))));
    phone.configure_api_vault(target.clone()).unwrap();
    let qr = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, true)
        .unwrap();
    phone.pair_scanned(&qr.text).unwrap();
    assert!(target.get().unwrap().expose() == "fixture-only-existing-phone-key");
    assert_eq!(
        phone.status().unwrap().peers[0]
            .api_configuration
            .as_deref(),
        Some("source_not_configured")
    );
    pc.stop();
    phone.stop();
}

#[test]
fn windows_host_keeps_successful_phone_initiated_sync_without_reverse_discovery() {
    let pc = service_named("网线电脑");
    let phone = service_named("Wi-Fi手机");
    pc.configure_platform(true, false);
    phone.configure_platform(false, true);
    let qr = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, false)
        .unwrap();
    phone.pair_scanned(&qr.text).unwrap();
    assert!(
        pc.store.lock().unwrap().lan_peers().unwrap()[0]
            .address
            .is_none()
    );
    phone.tick().unwrap();
    pc.tick().unwrap();
    let status = pc.status().unwrap();
    assert!(status.peers[0].last_success_ms.is_some());
    assert_eq!(status.peers[0].progress.state, "succeeded");
    assert!(status.peers[0].progress.error.is_none());
    let host = pc.store.lock().unwrap().profile_id.clone();
    let message = synthetic_chat(&pc, &host, "无需反向连接也能发到手机");
    pc.tick().unwrap();
    phone.tick().unwrap();
    assert!(
        phone
            .store
            .lock()
            .unwrap()
            .chat_messages(&host)
            .unwrap()
            .iter()
            .any(|m| m.id == message)
    );
    pc.stop();
    phone.stop();
}

#[test]
fn inaccessible_computer_api_storage_does_not_block_pairing_or_persona_sync() {
    struct Unavailable;
    impl SecretStore for Unavailable {
        fn backend_name(&self) -> &'static str {
            "fixture locked vault"
        }
        fn get(&self) -> std::result::Result<Secret, VaultError> {
            Err(VaultError::Unavailable)
        }
        fn set(&self, _: &Secret) -> std::result::Result<(), VaultError> {
            Err(VaultError::Unavailable)
        }
        fn delete(&self) -> std::result::Result<(), VaultError> {
            Err(VaultError::Unavailable)
        }
    }
    let pc = service();
    let phone = service();
    pc.configure_platform(true, false);
    pc.configure_api_vault(Arc::new(Unavailable)).unwrap();
    phone
        .configure_api_vault(Arc::new(MemoryVault(Mutex::new(None))))
        .unwrap();
    let qr = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, true)
        .unwrap();
    assert!(matches!(
        phone.pair_scanned(&qr.text),
        Err(Error::KeyTransfer)
    ));
    assert_eq!(phone.store.lock().unwrap().personas().unwrap().len(), 1);
    assert_eq!(
        phone.store.lock().unwrap().active_persona_id().unwrap(),
        pc.store.lock().unwrap().profile_id
    );
    assert!(phone.status().unwrap().peers[0].last_success_ms.is_some());
    pc.stop();
    phone.stop();
}

#[test]
fn stage4_real_tls_plan_outcomes_and_share_receipts_dedupe_on_both_devices() {
    use companion_core::companion::{CompanionPreferences, living::LifePlanInput};
    let pc = service_named("Windows 电脑");
    let phone = service_named("Android 手机");
    pc.store
        .lock()
        .unwrap()
        .set_device_platform("windows")
        .unwrap();
    phone
        .store
        .lock()
        .unwrap()
        .set_device_platform("android")
        .unwrap();
    pc.capture().unwrap();
    phone.capture().unwrap();
    let p = pc.store.lock().unwrap().active_persona_id().unwrap();
    let code = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, false)
        .unwrap();
    phone.pair_scanned(&code.text).unwrap();
    phone.tick().unwrap();
    phone.tick().unwrap();
    let now = companion_core::chat::now_ms();
    {
        let mut s = pc.store.lock().unwrap();
        let prefs = CompanionPreferences {
            proactive_enabled: true,
            quiet_start_minute: 0,
            quiet_end_minute: 0,
            ..Default::default()
        };
        s.save_companion_preferences(&p, &prefs).unwrap();
        s.create_life_plan(
            &p,
            &LifePlanInput {
                name: "同步的虚拟创作".into(),
                kind: "create".into(),
                steps: 1,
                duration_ms: 30000,
            },
            now,
        )
        .unwrap();
        for n in 0..3 {
            s.advance_life_at(now + n * 30000, n * 30000, true).unwrap();
        }
    }
    for _ in 0..4 {
        phone.tick().unwrap();
    }
    let id = {
        let s = phone.store.lock().unwrap();
        let v = s.life_snapshot(&p, now + 60000).unwrap();
        assert_eq!(v["completed_today"], 1);
        assert_eq!(v["plans"][0]["next_step"], 1);
        assert_eq!(v["proactive_messages"].as_array().unwrap().len(), 1);
        v["proactive_messages"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    phone
        .store
        .lock()
        .unwrap()
        .record_share_receipt(&p, &id, true, "disabled", now + 60001)
        .unwrap();
    for _ in 0..4 {
        phone.tick().unwrap();
    }
    for service in [&pc, &phone] {
        let mut s = service.store.lock().unwrap();
        s.advance_life_at(now + 61000, 61000, false).unwrap();
        let v = s.life_snapshot(&p, now + 61000).unwrap();
        assert_eq!(v["proactive_messages"].as_array().unwrap().len(), 1);
        assert_eq!(
            s.chat_messages(&p)
                .unwrap()
                .iter()
                .filter(|m| m.role == "assistant")
                .count(),
            1
        );
        assert_eq!(s.managed_memories(&p).unwrap().len(), 1);
    }
    pc.stop();
    phone.stop();
}

#[test]
fn paired_provider_configs_pass_only_inside_mutual_tls() {
    struct ProviderFixture {
        source: bool,
        received: Mutex<Vec<PairProvider>>,
    }
    impl ProviderHandoff for ProviderFixture {
        fn snapshot(&self) -> Result<Vec<PairProvider>> {
            if !self.source {
                return Ok(Vec::new());
            }
            Ok(vec![
                PairProvider::new(
                    PairProviderKind::QwenVision,
                    serde_json::json!({"model":"qwen-fixture"}),
                    Secret::new("fixture-qwen-key-not-secret".into()).unwrap(),
                ),
                PairProvider::new(
                    PairProviderKind::Speech,
                    serde_json::json!({"voice_id":"fixture-speech"}),
                    Secret::new("fixture-speech-key-not-secret".into()).unwrap(),
                ),
            ])
        }
        fn receive(&self, record: PairProvider) -> Result<bool> {
            self.received.lock().unwrap().push(record);
            Ok(false)
        }
    }
    let pc = service_named("电脑");
    let phone = service_named("手机");
    pc.configure_platform(true, false);
    phone.configure_platform(false, true);
    pc.configure_provider_handoff(Arc::new(ProviderFixture {
        source: true,
        received: Mutex::new(vec![]),
    }))
    .unwrap();
    let target = Arc::new(ProviderFixture {
        source: false,
        received: Mutex::new(vec![]),
    });
    phone.configure_provider_handoff(target.clone()).unwrap();
    let qr = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, true)
        .unwrap();
    assert!(!qr.text.contains("fixture-qwen-key") && !qr.svg.contains("fixture-speech-key"));
    phone.pair_scanned(&qr.text).unwrap();
    let received = target.received.lock().unwrap();
    assert_eq!(received.len(), 2);
    assert!(received[0].kind == PairProviderKind::QwenVision);
    assert_eq!(received[0].settings["model"], "qwen-fixture");
    assert!(received[1].kind == PairProviderKind::Speech);
    assert!(received[1].secret().expose() == "fixture-speech-key-not-secret");
    let status = serde_json::to_string(&phone.status().unwrap()).unwrap();
    assert!(!status.contains("fixture-qwen-key") && !status.contains("fixture-speech-key"));
    assert!(status.contains("providers_received"));
    pc.stop();
    phone.stop();
}

#[test]
fn diary_opt_in_mobile_request_and_terminal_deletion_use_authenticated_sync() {
    use companion_core::companion::{agent::EvidenceQuery, diary::DiaryChange, meter::ModelMeter};
    let pc = service_named("Windows 日记测试");
    let phone = service_named("Android 日记测试");
    trust(&pc, &phone);
    trust(&phone, &pc);
    let host = {
        let mut s = pc.store.lock().unwrap();
        s.set_device_platform("windows").unwrap();
        let host = s.profile_id.clone();
        let mut preferences = s.companion_preferences(&host).unwrap();
        preferences.life_enabled = false;
        preferences.diary_enabled = true;
        preferences.proactive_token_budget = 16000;
        s.save_companion_preferences(&host, &preferences).unwrap();
        host
    };
    phone
        .store
        .lock()
        .unwrap()
        .set_device_platform("android")
        .unwrap();
    let now = companion_core::chat::now_ms() + 500;
    synthetic_chat(&pc, &host, "我们今天聊到了玻璃窗外那艘蓝色帆船。");
    let private = {
        let mut s = pc.store.lock().unwrap();
        s.advance_life_deferred(now, 500).unwrap();
        let job = s.prepare_diary(now).unwrap().unwrap();
        assert!(
            s.finish_diary(
                &job,
                now,
                r#"{"write":true,"title":"玻璃窗","body":"我记下我们聊起的蓝色帆船。"}"#,
                &ModelMeter::default(),
                false
            )
            .unwrap()
        );
        let entry = s
            .list_diary(&host, &EvidenceQuery::default())
            .unwrap()
            .remove(0);
        assert!(!entry.sync_allowed);
        entry
    };
    transfer(&pc, &phone).unwrap();
    transfer(&phone, &pc).unwrap();
    assert!(
        phone
            .store
            .lock()
            .unwrap()
            .list_diary(&host, &EvidenceQuery::default())
            .unwrap()
            .is_empty()
    );
    {
        let mut s = pc.store.lock().unwrap();
        let mut prefs = s.companion_preferences(&host).unwrap();
        prefs.diary_sync = true;
        prefs.diary_enabled = false;
        s.save_companion_preferences(&host, &prefs).unwrap();
        s.change_diary(
            &host,
            &private.id,
            &DiaryChange {
                sync_allowed: Some(true),
                ..Default::default()
            },
            now + 1000,
        )
        .unwrap();
    }
    let offer = pc
        .make_invite(vec![format!("127.0.0.1:{}", pc.port)], true, false)
        .unwrap();
    phone.pair_scanned(&offer.text).unwrap();
    phone.tick().unwrap();
    synthetic_chat(&phone, &host, "今天又聊到了金丝雨燕栖息的屋檐。");
    {
        let mut s = phone.store.lock().unwrap();
        let entry = s
            .list_diary(&host, &EvidenceQuery::default())
            .unwrap()
            .remove(0);
        assert_eq!(entry.id, private.id);
        s.request_diary(&host, now + 3_600_000).unwrap();
        assert!(s.prepare_diary(now + 3_600_000).unwrap().is_none());
        s.change_diary(
            &host,
            &private.id,
            &DiaryChange {
                favorite: Some(true),
                ..Default::default()
            },
            now + 3_600_001,
        )
        .unwrap();
    }
    // An offline favorite edit conflicts with deletion. The tombstone wins and the old
    // signed payload is replaced with a digest-only envelope.
    pc.store
        .lock()
        .unwrap()
        .change_diary(
            &host,
            &private.id,
            &DiaryChange {
                delete: true,
                ..Default::default()
            },
            now + 3_600_000,
        )
        .unwrap();
    phone.tick().unwrap();
    phone.tick().unwrap();
    for device in [&pc, &phone] {
        let s = device.store.lock().unwrap();
        assert!(
            s.list_diary(&host, &EvidenceQuery::default())
                .unwrap()
                .is_empty()
        );
    }
    let s = pc.store.lock().unwrap();
    let mut cursor = 0;
    loop {
        let events = s.lan_export(cursor).unwrap();
        if events.is_empty() {
            break;
        }
        for event in events {
            if event.table == "companion_diary" && event.row["id"] == private.id {
                assert_eq!(event.row["deleted"], 1);
                assert_eq!(event.row["body"], "");
            }
            cursor = event.seq;
        }
    }
    drop(s);
    let mut s = pc.store.lock().unwrap();
    let job = s.prepare_diary(now + 3_600_002).unwrap().unwrap();
    assert!(job.prompt[1].content.contains("金丝雨燕"));
    assert!(
        s.finish_diary(
            &job,
            now + 3_600_003,
            r#"{"write":true,"title":"雨燕","body":"我想起我们聊到过屋檐下的金丝雨燕。"}"#,
            &ModelMeter::default(),
            false
        )
        .unwrap()
    );
    drop(s);
    phone.tick().unwrap();
    assert_eq!(
        phone
            .store
            .lock()
            .unwrap()
            .list_diary(&host, &EvidenceQuery::default())
            .unwrap()[0]
            .title,
        "雨燕"
    );
}

#[test]
fn bootstrap_does_not_authorize_data_and_pairing_does_not_grant_credentials() {
    let host = service();
    let phone = service();
    host.configure_platform(true, false);
    host.configure_api_vault(Arc::new(MemoryVault(Mutex::new(Some(
        "fixture-private-token".into(),
    )))))
    .unwrap();
    let phone_vault = Arc::new(MemoryVault(Mutex::new(None)));
    phone.configure_api_vault(phone_vault.clone()).unwrap();
    let endpoint = format!("127.0.0.1:{}", host.port);
    let qr = host
        .make_invite(vec![endpoint.clone()], true, false)
        .unwrap();
    let invite: Invitation = invitation::decode(&qr.text).unwrap();
    assert!(!invite.credentials);
    let request = AuthenticatedRequest::Exchange {
        schema: companion_core::storage::SCHEMA_VERSION,
        id: phone.identity.public.id.clone(),
        cursor: 0,
        events: vec![],
    };
    let reply: Result<Reply> = transport::client_request(
        None,
        &endpoint,
        &host.identity.public.certificate,
        true,
        &request,
    );
    assert!(reply.is_err());
    assert!(host.store.lock().unwrap().lan_peers().unwrap().is_empty());
    phone.pair_scanned(&qr.text).unwrap();
    assert!(matches!(phone_vault.get(), Err(VaultError::Missing)));
    let reply: Reply = transport::request(
        &phone.identity,
        &endpoint,
        &host.identity.public.certificate,
        true,
        &AuthenticatedRequest::CredentialHandoff {
            session: invite.session,
            token: invite.token,
            id: phone.identity.public.id.clone(),
        },
    )
    .unwrap();
    assert!(matches!(reply, Reply::Failure { .. }));
    host.stop();
    phone.stop();
}

#[test]
fn a_device_uuid_keeps_its_original_keys_and_checkpoint() {
    let host = service();
    let phone = service();
    let other = service();
    trust(&host, &phone);
    let mut store = host.store.lock().unwrap();
    let id = &phone.identity.public.id;
    store.lan_ack(id, 7).unwrap();
    let mut mismatched = peer(&other.identity.public, None);
    mismatched.id = id.clone();
    assert!(store.lan_trust(&mismatched).is_err());
    store.lan_revoke(id).unwrap();
    assert!(store.lan_trust(&mismatched).is_err());
    assert!(store.lan_peer(id).unwrap().unwrap().revoked);
    store
        .lan_trust(&peer(&phone.identity.public, None))
        .unwrap();
    let original = store.lan_peer(id).unwrap().unwrap();
    assert!(!original.revoked);
    assert_eq!(original.certificate, phone.identity.public.certificate);
    assert_eq!(original.signing_key, phone.identity.public.signing_key);
    assert_eq!(original.acknowledged_seq, 7);
    drop(store);
    host.stop();
    phone.stop();
    other.stop();
}

#[test]
fn invalid_exchange_cursor_leaves_peer_checkpoint_unmodified() {
    let host = service();
    let phone = service();
    trust(&host, &phone);
    phone.capture().unwrap();
    let events = phone.store.lock().unwrap().lan_export(0).unwrap();
    assert!(!events.is_empty());
    let endpoint = format!("127.0.0.1:{}", host.port);
    let request = AuthenticatedRequest::Exchange {
        schema: companion_core::storage::SCHEMA_VERSION,
        id: phone.identity.public.id.clone(),
        cursor: i64::MAX,
        events,
    };
    let reply: Reply = transport::request(
        &phone.identity,
        &endpoint,
        &host.identity.public.certificate,
        true,
        &request,
    )
    .unwrap();
    assert!(matches!(reply, Reply::Failure { .. }));
    assert_eq!(
        host.store
            .lock()
            .unwrap()
            .lan_cursor(&phone.identity.public.id)
            .unwrap(),
        0
    );
    host.stop();
    phone.stop();
}

#[test]
fn lan_address_filter_checks_normalized_dual_stack_addresses() {
    for address in [
        "192.168.0.2:443",
        "169.254.9.3:443",
        "[fd21::a]:443",
        "[fe80::a]:443",
        "[fe80::a%2]:443",
        "[::ffff:192.168.0.2]:443",
    ] {
        assert!(transport::address(address).is_ok(), "{address}");
    }
    for address in [
        "100.64.1.2:443",
        "8.8.8.8:443",
        "[::ffff:8.8.8.8]:443",
        "[fd21::a%2]:443",
        "[2001:db8::a]:443",
        "[ff02::1]:443",
    ] {
        assert!(transport::address(address).is_err(), "{address}");
    }
}

#[test]
fn real_pairing_and_mtls_share_the_ipv6_listener() {
    if TcpListener::bind(("::1", 0)).is_err() {
        eprintln!("IPv6 loopback unavailable on this runner");
        return;
    }
    let host = service();
    let phone = service();
    let endpoint = format!("[::1]:{}", host.port);
    let qr = host.make_invite(vec![endpoint], true, false).unwrap();
    phone.pair_scanned(&qr.text).unwrap();
    assert!(
        phone
            .store
            .lock()
            .unwrap()
            .lan_peer(&host.identity.public.id)
            .unwrap()
            .is_some()
    );
    assert!(
        host.store
            .lock()
            .unwrap()
            .lan_peer(&phone.identity.public.id)
            .unwrap()
            .is_some()
    );
    host.stop();
    phone.stop();
}

#[test]
fn a_conflicting_scanned_host_is_not_recorded_as_trusted() {
    let phone = service();
    let original = service();
    let other = service();
    let authority = original
        .store
        .lock()
        .unwrap()
        .local_host_authority()
        .unwrap();
    let conflicting = other.store.lock().unwrap().local_host_authority().unwrap();
    let mut store = phone.store.lock().unwrap();
    store
        .bind_scanned_host(&peer(&original.identity.public, None), &authority)
        .unwrap();
    assert!(matches!(
        store.bind_scanned_host(&peer(&other.identity.public, None), &conflicting),
        Err(companion_core::Error::Conflict),
    ));
    assert!(store.lan_peer(&other.identity.public.id).unwrap().is_none());
    drop(store);
    phone.stop();
    original.stop();
    other.stop();
}
