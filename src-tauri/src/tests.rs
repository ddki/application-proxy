use crate::session::{Change, Session};
use crate::storage::{Problem, Store};
use proxy_core::model::{Auth, Kind, Policy};
use std::{fs, path::PathBuf};

pub(crate) struct Temp(pub(crate) PathBuf);
impl Temp {
    pub(crate) fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!(
            "ap-{}-{name}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        for name in ["config.json", "writer.lock", "助手 B.exe"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}
fn proxy(id: Option<String>, host: &str) -> Change {
    Change::Proxy {
        id,
        name: "A".into(),
        kind: Kind::Http,
        host: host.into(),
        port: 8080,
        auth: Auth::None,
    }
}

#[test]
fn one_writer_and_no_clobber_on_damaged_config() {
    let dir = Temp::new("lock");
    let store = Store::open(&dir.0).unwrap();
    assert!(matches!(Store::open(&dir.0), Err(Problem::Busy)));
    drop(store);
    for invalid in [
        "{",
        "{\"schemaVersion\":3,\"revision\":0,\"rules\":[],\"proxies\":[]}",
    ] {
        fs::write(dir.0.join("config.json"), invalid).unwrap();
        assert!(matches!(Store::open(&dir.0), Err(Problem::Corrupt)));
        assert_eq!(
            fs::read_to_string(dir.0.join("config.json")).unwrap(),
            invalid
        );
    }
}

#[test]
fn snapshots_do_not_promote_drafts_or_reuse_a_previous_session() {
    let dir = Temp::new("snapshot");
    let mut session = Session::open(&dir.0).unwrap();
    let initial = serde_json::to_value(session.snapshot()).unwrap();
    session.apply(0, proxy(None, "localhost"), None).unwrap();
    let saved = serde_json::to_value(session.snapshot()).unwrap();
    assert_eq!(initial["sessionId"], saved["sessionId"]);
    assert_eq!(saved["sequence"], 1);
    assert!(saved["generation"].is_null());
    assert!(session.apply(0, proxy(None, "localhost"), None).is_err());
    assert_eq!(saved, serde_json::to_value(session.snapshot()).unwrap());
    drop(session);
    let reopened = serde_json::to_value(Session::open(&dir.0).unwrap().snapshot()).unwrap();
    assert_ne!(saved["sessionId"], reopened["sessionId"]);
    assert_eq!(saved["revision"], reopened["revision"]);
    assert_eq!(reopened["sequence"], 0);
}

#[test]
fn save_confirm_reopen_and_undo() {
    let dir = Temp::new("save");
    let mut state = Session::open(&dir.0).unwrap();
    state.apply(0, proxy(None, "localhost"), None).unwrap();
    let id = state.config().proxies[0].id.clone();
    assert!(matches!(
        state.apply(0, proxy(None, "localhost"), None),
        Err(Problem::StaleRevision)
    ));
    let mut rule = Change::Rule {
        id: None,
        selection_ids: vec!["forged".into()],
        proxy_id: id.clone(),
        on_failure: Policy::Block,
    };
    assert!(matches!(
        state.apply(1, rule.clone(), None),
        Err(Problem::InvalidSelection)
    ));
    let selected = state.select(&[std::env::current_exe().unwrap()]).unwrap();
    if let Change::Rule { selection_ids, .. } = &mut rule {
        *selection_ids = vec![selected[0].selection_id.clone()]
    }
    state.apply(1, rule, None).unwrap();
    let saved = state.config().clone();
    assert!(matches!(
        state.apply(2, Change::DeleteProxy { id: id.clone() }, None),
        Err(Problem::InUse { .. })
    ));
    let edit = proxy(Some(id.clone()), "127.0.0.1");
    let token = match state.apply(2, edit.clone(), None) {
        Err(Problem::ConfirmationRequired {
            confirmation,
            affected,
            ..
        }) => {
            assert_eq!(affected.len(), 1);
            confirmation
        }
        _ => panic!("shared proxy requires confirmation"),
    };
    assert_eq!(state.config(), &saved);
    assert!(
        state
            .apply(2, proxy(Some(id.clone()), "other.test"), Some(token))
            .is_err()
    );
    assert_eq!(state.config(), &saved);
    let token = match state.apply(2, edit.clone(), None) {
        Err(Problem::ConfirmationRequired { confirmation, .. }) => confirmation,
        _ => panic!("expected confirm"),
    };
    state.apply(2, edit, Some(token)).unwrap();
    drop(state);
    let mut reopened = Session::open(&dir.0).unwrap();
    assert_eq!(reopened.config().proxies[0].host, "127.0.0.1");
    assert_eq!(reopened.config().rules, saved.rules);
    let delete = Change::DeleteRule {
        id: saved.rules[0].id.clone(),
    };
    let token = match reopened.apply(3, delete.clone(), None) {
        Err(Problem::ConfirmationRequired { confirmation, .. }) => confirmation,
        _ => panic!("expected confirm"),
    };
    reopened.apply(3, delete, Some(token)).unwrap();
    reopened
        .apply(4, Change::DeleteProxy { id: id.clone() }, None)
        .unwrap();
    reopened.apply(5, proxy(None, "localhost"), None).unwrap();
    assert_ne!(reopened.config().proxies[0].id, id);
}

#[test]
fn batch_is_atomic_and_confirms_all_paths_once() {
    let dir = Temp::new("batch");
    let mut state = Session::open(&dir.0).unwrap();
    let first = std::env::current_exe().unwrap();
    let second = dir.0.join("助手 B.exe");
    fs::write(&second, b"fixture").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&second, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let saved = state.apply(0, proxy(None, "localhost"), None).unwrap();
    let selection = state
        .select(&[first.clone(), second.clone(), first.clone()])
        .unwrap();
    assert_eq!(selection.len(), 2);
    assert!(state.select(std::slice::from_ref(&dir.0)).is_err());
    assert!(state.select(&[]).unwrap().is_empty());
    let ids: Vec<_> = selection.iter().map(|s| s.selection_id.clone()).collect();
    let create = |selection_ids| Change::Rule {
        id: None,
        selection_ids,
        proxy_id: saved.proxies[0].id.clone(),
        on_failure: Policy::Restore,
    };
    for invalid in [
        vec![],
        vec![ids[0].clone(), "forged".into()],
        vec![ids[0].clone(); 2],
    ] {
        assert!(state.apply(1, create(invalid), None).is_err());
        assert_eq!(state.config(), &saved);
    }
    let batch = create(ids.clone());
    let confirm = |state: &mut Session| match state.apply(1, batch.clone(), None) {
        Err(Problem::ConfirmationRequired {
            confirmation,
            affected,
            may_restore,
        }) => {
            assert_eq!(affected.len(), 2);
            assert!(may_restore);
            confirmation
        }
        result => panic!("{result:?}"),
    };
    let token = confirm(&mut state);
    assert!(
        state
            .apply(1, create(vec![ids[0].clone()]), Some(token))
            .is_err()
    );
    let token = confirm(&mut state);
    let next = state.apply(1, batch.clone(), Some(token)).unwrap();
    assert_eq!(next.revision, 2);
    assert_eq!(next.rules.len(), 2);
    assert_ne!(next.rules[0].id, next.rules[1].id);
    assert!(state.apply(2, batch, None).is_err());
    let reselect = state.select(&[first, second]).unwrap();
    let selection_ids = reselect.into_iter().map(|s| s.selection_id).collect();
    assert!(matches!(
        state.apply(2, create(selection_ids), None),
        Err(Problem::InvalidInput {
            field: proxy_core::model::Error::DuplicateProxy(_)
        })
    ));
    let edit = Change::Rule {
        id: Some(next.rules[0].id.clone()),
        selection_ids: vec![],
        proxy_id: saved.proxies[0].id.clone(),
        on_failure: Policy::Block,
    };
    let Err(Problem::ConfirmationRequired { confirmation, .. }) =
        state.apply(2, edit.clone(), None)
    else {
        panic!()
    };
    state.apply(2, edit, Some(confirmation)).unwrap();
    drop(state);
    let mut after = Session::open(&dir.0).unwrap();
    assert!(matches!(
        after.check_rule(2, &next.rules[0].id),
        Err(Problem::StaleRevision)
    ));
    assert!(after.check_rule(3, "forged").is_err());
    after.check_rule(3, &next.rules[1].id).unwrap();
    fs::remove_file(dir.0.join("助手 B.exe")).unwrap();
    assert!(matches!(
        after.check_rule(3, &next.rules[1].id),
        Err(Problem::MissingApp)
    ));
    after.check_rule(3, &next.rules[0].id).unwrap();
    let controller = proxy_core::identity::Instance {
        user: "owner".into(),
        boot: 1,
        pid: 1,
        birth: 1,
    };
    assert!(matches!(
        after.switch(
            &controller,
            3,
            None,
            &next.rules[1].id,
            true,
            |_, _| panic!()
        ),
        Err(Problem::MissingApp)
    ));
    assert_eq!(after.config().rules[0].on_failure, Policy::Block);
    assert_eq!(after.config().rules[1], next.rules[1]);
}

#[test]
fn missing_second_target_never_writes_first() {
    let dir = Temp::new("missing");
    let mut state = Session::open(&dir.0).unwrap();
    let saved = state.apply(0, proxy(None, "localhost"), None).unwrap();
    let second = dir.0.join("助手 B.exe");
    fs::write(&second, b"fixture").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&second, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let choices = state
        .select(&[std::env::current_exe().unwrap(), second.clone()])
        .unwrap();
    fs::remove_file(second).unwrap();
    let stale = choices[1].selection_id.clone();
    let create = Change::Rule {
        id: None,
        selection_ids: choices.into_iter().map(|s| s.selection_id).collect(),
        proxy_id: saved.proxies[0].id.clone(),
        on_failure: Policy::Block,
    };
    assert!(matches!(
        state.apply(1, create, None),
        Err(Problem::MissingSelection {selection_id}) if selection_id == stale
    ));
    drop(state);
    assert_eq!(Session::open(&dir.0).unwrap().config(), &saved);
}

pub(crate) mod native_readback {
    use super::*;
    use crate::{
        platform::{LossReason, Readback},
        session::Owner,
    };
    use proxy_core::{
        failure::Failure,
        identity::{Instance, Parent, Process},
        outcome::{Category, ResultKind},
        upstream::Endpoint,
    };

    fn instance(pid: u32) -> Instance {
        Instance {
            user: "private-user".into(),
            boot: 4,
            pid,
            birth: u64::from(pid),
        }
    }

    fn saved(dir: &Temp) -> (Session, String, Process) {
        let mut s = Session::open(&dir.0).unwrap();
        let p = s.apply(0, proxy(None, "localhost"), None).unwrap();
        let choice = s
            .select(&[std::env::current_exe().unwrap()])
            .unwrap()
            .pop()
            .unwrap();
        let process = Process::new(instance(1), choice.app.app_key, Parent::Root);
        let saved = s
            .apply(
                1,
                Change::Rule {
                    id: None,
                    selection_ids: vec![choice.selection_id],
                    proxy_id: p.proxies[0].id.clone(),
                    on_failure: Policy::Block,
                },
                None,
            )
            .unwrap();
        (s, saved.rules[0].id.clone(), process)
    }
    pub(crate) fn view(s: &Session) -> serde_json::Value {
        serde_json::to_value(s.snapshot()).unwrap()
    }
    fn accepted(expected: u64, r: &Readback) -> Result<Readback, Problem> {
        assert!(r.generation > expected);
        Ok(r.clone())
    }
    fn receipt(s: &Session, p: &Process, category: Category) -> crate::forward::Receipt {
        s.routes()
            .unwrap()
            .select(
                p,
                category,
                &Endpoint::host("private-target.test", 443).unwrap(),
            )
            .unwrap()
            .receipt()
            .unwrap()
    }

    #[test]
    fn verify_exact_readback_and_reject_cross_user_generation_and_session_replay() {
        let dir = Temp::new("versions");
        let (mut s, id, app) = saved(&dir);
        let controller = instance(55);
        assert!(s.routes().is_err());
        assert!(
            s.switch(&controller, 1, None, &id, true, |_, _| panic!())
                .is_err()
        );
        s.switch(&controller, 2, None, &id, true, accepted).unwrap();
        let first = view(&s);
        assert_eq!(first["generation"], 1);
        assert_eq!(first["effective"][0]["onFailure"], "block");
        assert_eq!(first["effective"][0]["proxy"]["host"], "localhost");
        assert_eq!(first["effective"][0]["instances"], serde_json::json!([]));
        assert!(
            s.switch(&controller, 2, None, &id, false, |_, _| panic!())
                .is_err()
        );
        let other = Instance {
            user: "other".into(),
            ..controller.clone()
        };
        assert!(
            s.switch(&other, 2, Some(1), &id, false, |_, _| panic!())
                .is_err()
        );
        s.switch(&controller, 2, Some(1), &id, true, |_, _| panic!())
            .unwrap();
        assert_eq!(first, view(&s));
        let old = receipt(&s, &app, Category::Tcp);
        let from_session = receipt(&s, &app, Category::Tcp);
        s.switch(&controller, 2, Some(1), &id, false, accepted)
            .unwrap();
        assert!(view(&s)["effective"].as_array().unwrap().is_empty());
        s.switch(&controller, 2, Some(2), &id, true, accepted)
            .unwrap();
        assert!(!s.observe(old, 90, ResultKind::Proxied));
        drop(s);
        let mut s = Session::open(&dir.0).unwrap();
        assert!(s.routes().is_err());
        s.switch(&controller, 2, None, &id, true, accepted).unwrap();
        assert!(!s.observe(from_session, 99, ResultKind::Proxied));
    }

    #[test]
    fn incorrect_platform_reply_is_never_promoted_to_active() {
        for field in 0..6 {
            let dir = Temp::new("wrong");
            let (mut s, id, _) = saved(&dir);
            assert!(
                s.switch(&instance(55), 2, None, &id, true, |_, request| {
                    let mut actual = request.clone();
                    match field {
                        0 => actual.controller.birth += 1,
                        1 => actual.session_id.push('x'),
                        2 => actual.generation += 1,
                        3 => actual.applied.rules[0].on_failure = Policy::Restore,
                        4 => actual.applied.proxies[0].port += 1,
                        _ => actual.applied.revision -= 1,
                    }
                    Ok(actual)
                })
                .is_err()
            );
            let status = view(&s);
            assert_eq!(status["protectionLost"]["cleanupPending"], true);
            assert!(status["generation"].is_null());
            assert!(s.routes().is_err());
            assert!(s.apply(2, proxy(None, "other.test"), None).is_err());
        }
    }

    #[test]
    fn results_are_private_ordered_and_isolated_by_process_and_category() {
        let dir = Temp::new("observe");
        let (mut s, id, app) = saved(&dir);
        s.switch(&instance(55), 2, None, &id, true, accepted)
            .unwrap();
        let a = Process::new(instance(2), "helper.exe".into(), Parent::Known(&app));
        let b = Process::new(instance(3), "helper.exe".into(), Parent::Known(&app));
        let blocked = ResultKind::Blocked(Failure::Login);
        assert!(s.observe(receipt(&s, &a, Category::Udp), 1, blocked));
        assert!(s.observe(receipt(&s, &b, Category::Udp), 2, blocked));
        assert!(s.observe(receipt(&s, &a, Category::Dns), 3, blocked));
        assert!(s.observe(receipt(&s, &a, Category::Udp), 4, ResultKind::Proxied));
        assert!(!s.observe(receipt(&s, &a, Category::Udp), 1, blocked));
        assert!(!s.observe(
            receipt(&s, &a, Category::Tcp),
            5,
            ResultKind::Blocked(Failure::Lost)
        ));
        assert!(!s.observe(
            receipt(&s, &a, Category::Tcp),
            6,
            ResultKind::Restored(Failure::Login)
        ));
        let status = view(&s);
        let json = status.to_string();
        for forbidden in ["private-user", "private-target", "birth", "pid", "boot"] {
            assert!(!json.contains(&format!("\"{}\"", forbidden)));
        }
        let rows = status["effective"][0]["instances"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0]["id"], rows[1]["id"]);
        let row = rows
            .iter()
            .find(|r| r["udp"]["state"] == "proxied")
            .unwrap();
        assert_eq!(row["dns"]["reason"], "login");
        assert_eq!(row["inherited"], true);
        assert!(row["tcp"].is_null());
        assert!(rows.iter().any(|r| r["udp"]["state"] == "blocked"));
        let session = status["sessionId"].as_str().unwrap();
        let delayed = receipt(&s, &a, Category::Tcp);
        assert!(!s.retire("different", 1, 7, a.id()));
        assert!(s.retire(session, 1, 7, a.id()));
        assert!(!s.observe(delayed, 6, blocked));
        assert_eq!(
            view(&s)["effective"][0]["instances"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn late_results_cannot_restore_exited_instances_or_hide_reused_pids() {
        let dir = Temp::new("late-results");
        let (mut s, id, app) = saved(&dir);
        s.switch(&instance(55), 2, None, &id, true, accepted)
            .unwrap();
        let session = view(&s)["sessionId"].as_str().unwrap().to_owned();
        let old = receipt(&s, &app, Category::Dns);
        let first = receipt(&s, &app, Category::Udp);
        assert!(s.observe(first, 1, ResultKind::Proxied));
        assert!(s.retire(&session, 1, 2, app.id()));
        let after_exit = view(&s);
        assert!(!s.observe(old, 100, ResultKind::Proxied));
        assert_eq!(view(&s), after_exit);
        assert!(!s.retire(&session, 1, 102, app.id()));
        let routes = s.routes().unwrap();
        assert!(!routes.matches(&app));
        assert!(matches!(
            routes.select(
                &app,
                Category::Tcp,
                &Endpoint::host("private-target.test", 443).unwrap()
            ),
            Err(Failure::Lost)
        ));

        // A result may still be in transit when the first event is an exit.
        let helper = Process::new(instance(3), "D".into(), Parent::Known(&app));
        let pending = receipt(&s, &helper, Category::Tcp);
        assert!(!s.retire(&session, 1, 3, helper.id()));
        assert!(!s.observe(pending, 101, ResultKind::Proxied));

        let new = Process::new(
            Instance {
                birth: app.id().birth + 1,
                ..app.id().clone()
            },
            app.app_key().into(),
            Parent::Root,
        );
        assert!(s.observe(receipt(&s, &new, Category::Tcp), 4, ResultKind::Proxied));
        let current = view(&s);
        let rows = current["effective"][0]["instances"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["tcp"]["state"], "proxied");
        assert!(rows[0]["udp"].is_null() && rows[0]["dns"].is_null());
    }

    #[test]
    fn component_loss_while_draining_forces_release_without_waiting() {
        use crate::platform::ReleaseReason;
        use std::time::{Duration, Instant};
        let dir = Temp::new("exit-loss");
        let (mut s, id, _) = saved(&dir);
        s.switch(&instance(55), 2, None, &id, true, accepted)
            .unwrap();
        let session_id = view(&s)["sessionId"].as_str().unwrap().to_owned();
        let mut owner = Owner {
            session: Some(s),
            ..Owner::default()
        };
        let start = Instant::now();
        owner.resources.release = Some(Box::new(move |reason, _, force| {
            if reason == ReleaseReason::Confirmed(start) {
                assert!(!force);
                return Ok(1);
            }
            assert!(force);
            assert_eq!(reason, ReleaseReason::ComponentLost);
            Ok(0)
        }));
        assert_eq!(
            owner.shutdown(start, start).unwrap(),
            Duration::from_secs(30)
        );
        assert!(
            owner
                .lost(&session_id, 0, LossReason::ComponentLost)
                .is_err()
        );
        assert!(owner.session.is_some());
        owner
            .lost(&session_id, 1, LossReason::ComponentLost)
            .unwrap();
        assert!(owner.session.is_none());
        assert!(owner.resources.release.is_none());
        assert_eq!(owner.shutdown(start, start).unwrap(), Duration::ZERO);
    }

    #[test]
    fn lost_attribution_clears_claims_and_retries_only_cleanup() {
        let dir = Temp::new("lost");
        let (mut s, id, app) = saved(&dir);
        s.switch(&instance(55), 2, None, &id, true, accepted)
            .unwrap();
        let late = receipt(&s, &app, Category::Tcp);
        let status = view(&s);
        let session = status["sessionId"].as_str().unwrap();
        let mut owner = Owner {
            session: Some(s),
            ..Owner::default()
        };
        let mut attempts = 0;
        owner.resources.release = Some(Box::new(move |_, _, force| {
            assert!(force);
            attempts += 1;
            if attempts == 1 {
                Err(Problem::ReleaseFailed)
            } else {
                Ok(0)
            }
        }));
        assert!(owner.lost(session, 0, LossReason::ComponentLost).is_err());
        assert!(owner.lost("other", 1, LossReason::ComponentLost).is_err());
        assert!(
            owner
                .lost(session, 1, LossReason::AttributionUnavailable)
                .is_err()
        );
        let s = owner.session.as_mut().unwrap();
        assert!(!s.observe(late, 2, ResultKind::Proxied));
        assert!(s.routes().is_err());
        let status = view(s);
        assert_eq!(status["protectionLost"]["reason"], "attributionUnavailable");
        assert_eq!(status["protectionLost"]["cleanupPending"], true);
        assert_eq!(status["effective"], serde_json::json!([]));
        owner.retry_cleanup().unwrap();
        owner.retry_cleanup().unwrap();
        let s = owner.session.as_mut().unwrap();
        assert_eq!(view(s)["protectionLost"]["cleanupPending"], false);
        assert!(s.routes().is_err());
        s.switch(&instance(55), 2, None, &id, true, accepted)
            .unwrap();
        assert!(view(s)["protectionLost"].is_null());
    }
    pub(crate) fn confirm(
        s: &mut Session,
        edit: Change,
    ) -> Result<proxy_core::model::Config, Problem> {
        let revision = s.config().revision;
        let Err(Problem::ConfirmationRequired {
            confirmation,
            affected,
            ..
        }) = s.apply(revision, edit.clone(), None)
        else {
            panic!("expected a single confirmation")
        };
        assert!(!affected.is_empty());
        s.apply(revision, edit, Some(confirmation))
    }

    fn owner(session: Session, apply: crate::platform::ApplyHandler) -> Owner {
        inspected_owner(session, apply, Box::new(|| Ok(vec![])))
    }

    fn inspected_owner(
        session: Session,
        apply: crate::platform::ApplyHandler,
        inspect: crate::platform::InspectHandler,
    ) -> Owner {
        controllable(session, apply, inspect).0
    }

    pub(crate) type Status = Arc<Mutex<Result<Readback, LossReason>>>;

    pub(crate) fn controllable(
        session: Session,
        apply: crate::platform::ApplyHandler,
        inspect: crate::platform::InspectHandler,
    ) -> (Owner, Status) {
        controlled_by(instance(55), session, apply, inspect)
    }

    pub(crate) fn controlled_by(
        controller: Instance,
        session: Session,
        mut apply: crate::platform::ApplyHandler,
        inspect: crate::platform::InspectHandler,
    ) -> (Owner, Status) {
        let state: Status = Arc::new(Mutex::new(Ok(Readback {
            session_id: view(&session)["sessionId"].as_str().unwrap().to_owned(),
            controller: controller.clone(),
            generation: 0,
            applied: Default::default(),
        })));
        let writer = state.clone();
        let reader = state.clone();
        let mut o = Owner {
            session: Some(session),
            ..Owner::default()
        };
        o.attach(
            crate::platform::Adapter {
                controller,
                readback: Box::new(move || reader.lock().unwrap().clone()),
                inspect,
                installer: RuleInstaller::Native(Box::new(move |expected, request| {
                    let mut state = writer.lock().unwrap();
                    let Ok(actual) = &mut *state else {
                        panic!("writes after platform loss")
                    };
                    assert_eq!(expected, actual.generation);
                    let result = apply(expected, request)?;
                    *actual = result.clone();
                    Ok(result)
                })),
            },
            Box::new(|_, _, _| Ok(0)),
        )
        .unwrap();
        (o, state)
    }

    #[test]
    fn reject_residual_or_foreign_state_before_attachment() {
        let dir = Temp::new("residual");
        let (session, _, _) = saved(&dir);
        let initial = Readback {
            controller: instance(55),
            session_id: view(&session)["sessionId"].as_str().unwrap().to_owned(),
            generation: 0,
            applied: Default::default(),
        };
        let mut o = Owner {
            session: Some(session),
            ..Default::default()
        };
        for field in 0..4 {
            let mut actual = initial.clone();
            match field {
                0 => actual.controller.user.push('x'),
                1 => actual.session_id.push('x'),
                2 => actual.generation = 1,
                _ => actual.applied = o.session.as_ref().unwrap().config().clone(),
            }
            let result = o.attach(
                crate::platform::Adapter {
                    controller: instance(55),
                    readback: Box::new(move || Ok(actual.clone())),
                    inspect: Box::new(|| panic!()),
                    installer: RuleInstaller::Native(Box::new(|_, _| panic!())),
                },
                Box::new(|_, _, _| panic!("must not clear a foreign session")),
            );
            assert!(matches!(result, Err(Problem::ReleaseFailed)));
            assert_eq!(view(o.readable().unwrap().unwrap())["canEnable"], false);
            assert!(o.resources.release.is_none());
        }
    }

    #[test]
    fn status_reads_detect_loss_and_only_explicit_retry_repeats_failed_cleanup() {
        for failure in ["componentLost", "attributionUnavailable", "unknown"] {
            let dir = Temp::new("readback-loss");
            let (s, id, _) = saved(&dir);
            let (mut o, status) = controllable(s, Box::new(accepted), Box::new(|| Ok(vec![])));
            confirm(
                o.session.as_mut().unwrap(),
                Change::Enable {
                    id: id.clone(),
                    enabled: true,
                },
            )
            .unwrap();
            let before = view(o.readable().unwrap().unwrap());
            assert_eq!(before["generation"], 1);
            match failure {
                "componentLost" => *status.lock().unwrap() = Err(LossReason::ComponentLost),
                "attributionUnavailable" => {
                    *status.lock().unwrap() = Err(LossReason::AttributionUnavailable)
                }
                _ => {
                    let mut state = status.lock().unwrap();
                    let Ok(r) = &mut *state else { panic!() };
                    r.applied.proxies[0].port += 1;
                }
            }
            let mut calls = 0;
            o.resources.release = Some(Box::new(move |_, _, forced| {
                assert!(forced);
                calls += 1;
                if calls == 1 {
                    Err(Problem::ReleaseFailed)
                } else {
                    Ok(0)
                }
            }));
            let after = view(o.readable().unwrap().unwrap());
            assert_eq!(after["canEnable"], false);
            assert_eq!(after["effective"], serde_json::json!([]));
            assert_eq!(after["protectionLost"]["ruleIds"], serde_json::json!([id]));
            assert_eq!(after["protectionLost"]["reason"], failure);
            assert_eq!(after["protectionLost"]["cleanupPending"], true);
            assert_eq!(after, view(o.readable().unwrap().unwrap()));
            o.retry_cleanup().unwrap();
            assert_eq!(
                view(o.readable().unwrap().unwrap())["protectionLost"]["cleanupPending"],
                false
            );
        }
    }

    #[test]
    fn changed_generation_between_review_and_confirmation_blocks_the_write() {
        let dir = Temp::new("interrupted");
        let (s, id, _) = saved(&dir);
        let (mut o, status) = controllable(s, Box::new(accepted), Box::new(|| Ok(vec![])));
        let s = o.session.as_mut().unwrap();
        confirm(s, Change::Enable { id, enabled: true }).unwrap();
        let edit = proxy(Some(s.config().proxies[0].id.clone()), "pending.test");
        let revision = s.config().revision;
        let Err(Problem::ConfirmationRequired { confirmation, .. }) =
            s.apply(revision, edit.clone(), None)
        else {
            panic!()
        };
        let before = fs::read(dir.0.join("config.json")).unwrap();
        if let Ok(r) = &mut *status.lock().unwrap() {
            r.generation += 1;
        }
        assert!(matches!(
            s.apply(revision, edit, Some(confirmation)),
            Err(Problem::ApplyFailed)
        ));
        assert_eq!(fs::read(dir.0.join("config.json")).unwrap(), before);
        assert!(s.routes().is_err());
        assert_eq!(view(s)["protectionLost"]["reason"], "unknown");
        o.retry_cleanup().unwrap();
    }

    #[test]
    fn invalid_identity_in_a_shared_ancestor_cannot_change_the_review() {
        let dir = Temp::new("conflicting-parents");
        let (s, id, app) = saved(&dir);
        let helper = Process::new(instance(2), "helper.exe".into(), Parent::Known(&app));
        let inventory = Arc::new(Mutex::new(vec![app.clone(), helper.clone()]));
        let current = inventory.clone();
        let mut o = inspected_owner(
            s,
            Box::new(accepted),
            Box::new(move || Ok(current.lock().unwrap().clone())),
        );
        let s = o.session.as_mut().unwrap();
        let on = Change::Enable {
            id: id.clone(),
            enabled: true,
        };
        let Err(Problem::ConfirmationRequired { confirmation, .. }) = s.apply(2, on.clone(), None)
        else {
            panic!()
        };
        let different = Process::new(app.id().clone(), "different.exe".into(), Parent::Root);
        inventory.lock().unwrap()[0] = different;
        assert!(matches!(
            s.apply(2, on.clone(), Some(confirmation)),
            Err(Problem::AttributionUnavailable)
        ));
        assert!(s.routes().is_err());

        // A terminated parent and an unrelated replacement can legitimately share a PID.
        inventory.lock().unwrap()[0] = Process::new(
            Instance {
                birth: 99,
                ..app.id().clone()
            },
            "new.exe".into(),
            Parent::Root,
        );
        confirm(s, on).unwrap();
        assert!(s.routes().unwrap().matches(&helper));
        let anonymous = Instance {
            user: String::new(),
            ..instance(4)
        };
        inventory
            .lock()
            .unwrap()
            .push(Process::new(anonymous, "unknown.exe".into(), Parent::Root));
        assert!(matches!(
            s.apply(2, Change::Enable { id, enabled: false }, None),
            Err(Problem::AttributionUnavailable)
        ));
        assert!(s.routes().is_err());
        assert_eq!(
            view(s)["protectionLost"]["reason"],
            "attributionUnavailable"
        );
        o.retry_cleanup().unwrap();
        assert_eq!(
            view(o.session.as_ref().unwrap())["protectionLost"]["cleanupPending"],
            false
        );
    }

    #[test]
    fn review_rechecks_inheritance_pid_reuse_and_current_user() {
        let dir = Temp::new("inspect");
        let (s, id, a) = saved(&dir);
        let helper = Process::new(instance(2), "helper.exe".into(), Parent::Known(&a));
        let independent = Process::new(instance(3), "standalone.exe".into(), Parent::Root);
        let other = Process::new(
            Instance {
                user: "other".into(),
                ..instance(4)
            },
            a.app_key().into(),
            Parent::Root,
        );
        let inventory = Arc::new(Mutex::new(vec![
            a.clone(),
            helper.clone(),
            independent,
            other,
        ]));
        let current = inventory.clone();
        let mut o = inspected_owner(
            s,
            Box::new(accepted),
            Box::new(move || Ok(current.lock().unwrap().clone())),
        );
        let s = o.session.as_mut().unwrap();
        let on = Change::Enable {
            id: id.clone(),
            enabled: true,
        };
        let Err(Problem::ConfirmationRequired {
            confirmation,
            affected,
            ..
        }) = s.apply(2, on.clone(), None)
        else {
            panic!()
        };
        assert_eq!(affected.len(), 2);
        assert!(affected.iter().any(|v| v == "helper.exe"));
        inventory.lock().unwrap().push(Process::new(
            instance(5),
            "grandchild.exe".into(),
            Parent::Known(&helper),
        ));
        let Err(Problem::ConfirmationRequired {
            confirmation: new,
            affected,
            ..
        }) = s.apply(2, on.clone(), Some(confirmation.clone()))
        else {
            panic!()
        };
        assert_ne!(new, confirmation);
        assert_eq!(affected.len(), 3);
        assert!(affected.iter().any(|v| v == "grandchild.exe"));
        assert!(s.routes().is_err());
        inventory.lock().unwrap()[4] = Process::new(
            Instance {
                birth: 77,
                ..instance(5)
            },
            "grandchild.exe".into(),
            Parent::Known(&helper),
        );
        let Err(Problem::ConfirmationRequired {
            confirmation: last, ..
        }) = s.apply(2, on.clone(), Some(new))
        else {
            panic!()
        };
        inventory.lock().unwrap().reverse();
        s.apply(2, on, Some(last)).unwrap();
        assert_eq!(s.affected(), affected);
        let change = proxy(Some(s.config().proxies[0].id.clone()), "new.test");
        let Err(Problem::ConfirmationRequired {
            confirmation,
            affected: paths,
            ..
        }) = s.apply(2, change.clone(), None)
        else {
            panic!()
        };
        assert_eq!(paths, affected);
        inventory.lock().unwrap().clear();
        let Err(Problem::ConfirmationRequired { affected: now, .. }) =
            s.apply(2, change, Some(confirmation))
        else {
            panic!()
        };
        assert_eq!(now, [a.app_key()]);
        assert_eq!(s.config().revision, 2);
        assert_eq!(s.config().proxies[0].host, "localhost");
        inventory.lock().unwrap().push(Process::new(
            instance(5),
            "incomplete".into(),
            Parent::Unknown,
        ));
        assert!(matches!(
            s.apply(2, Change::Enable { id, enabled: false }, None),
            Err(Problem::AttributionUnavailable)
        ));
        assert!(s.routes().is_err());
        assert_eq!(view(s)["protectionLost"]["cleanupPending"], true);
        o.retry_cleanup().unwrap();
        assert_eq!(
            view(o.session.as_ref().unwrap())["protectionLost"]["cleanupPending"],
            false
        );
    }

    #[test]
    fn enable_requires_capability_and_single_use_confirmation_then_rechecks_target() {
        let dir = Temp::new("enable");
        let (mut s, id, _) = saved(&dir);
        let on = Change::Enable {
            id: id.clone(),
            enabled: true,
        };
        assert!(matches!(
            s.apply(2, on.clone(), None),
            Err(Problem::AttributionUnavailable)
        ));
        assert_eq!(view(&s)["canEnable"], false);
        let mut o = owner(s, Box::new(accepted));
        let s = o.session.as_mut().unwrap();
        assert_eq!(view(s)["canEnable"], true);
        let Err(Problem::ConfirmationRequired { confirmation, .. }) = s.apply(2, on.clone(), None)
        else {
            panic!()
        };
        assert!(s.routes().is_err());
        s.apply(2, on.clone(), Some(confirmation.clone())).unwrap();
        assert!(s.apply(2, on.clone(), Some(confirmation)).is_err());
        assert_eq!(view(s)["generation"], 1);
        assert_eq!(s.affected().len(), 1);
        s.apply(2, on, None).unwrap();
        assert_eq!(view(s)["generation"], 1);
        confirm(s, Change::Enable { id, enabled: false }).unwrap();
        assert_eq!(view(s)["generation"], 2);
        assert_eq!(s.config().revision, 2);
        assert!(s.affected().is_empty());
    }

    #[test]
    fn policy_edit_keeps_old_route_until_confirm_and_only_new_flows_can_restore() {
        let dir = Temp::new("policy");
        let (s, id, app) = saved(&dir);
        let mut o = owner(s, Box::new(accepted));
        let s = o.session.as_mut().unwrap();
        confirm(
            s,
            Change::Enable {
                id: id.clone(),
                enabled: true,
            },
        )
        .unwrap();
        let edit = Change::Rule {
            id: Some(id),
            selection_ids: vec![],
            proxy_id: s.config().proxies[0].id.clone(),
            on_failure: Policy::Restore,
        };
        let old = receipt(s, &app, Category::Tcp);
        let Err(Problem::ConfirmationRequired {
            confirmation,
            may_restore,
            ..
        }) = s.apply(2, edit.clone(), None)
        else {
            panic!()
        };
        assert!(may_restore);
        assert_eq!(view(s)["effective"][0]["onFailure"], "block");
        s.apply(2, edit, Some(confirmation)).unwrap();
        assert!(!s.observe(old, 7, ResultKind::Blocked(Failure::Connect)));
        let routes = s.routes().unwrap();
        let flow = routes
            .select(
                &app,
                Category::Tcp,
                &Endpoint::host("example.test", 443).unwrap(),
            )
            .unwrap();
        let ticket = flow.receipt().unwrap();
        let channel = flow
            .tcp(|_| Err(Failure::Connect), None, || Ok(42))
            .unwrap();
        assert!(s.observe(ticket, 1, channel.outcome().unwrap()));
        let status = view(s);
        assert_eq!(
            status["effective"][0]["instances"][0]["tcp"]["state"],
            "restored"
        );
        assert_eq!(status["generation"], 2);
        assert_eq!(status["revision"], 3);
    }

    fn interrupt_publish(root: &std::path::Path) {
        let pending = fs::read_dir(root)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|v| v == "tmp"))
            .unwrap();
        fs::remove_file(pending).unwrap();
    }

    struct Tunnel {
        stream: crate::forward::Tunnel,
        received: std::thread::JoinHandle<Vec<u8>>,
        generation: u8,
    }

    impl Tunnel {
        fn open(
            routes: &crate::forward::Routes<'_>,
            app: &Process,
            host: &str,
            generation: u8,
        ) -> Self {
            use std::{
                io::{Read, Write},
                net::{TcpListener, TcpStream},
                thread,
                time::Duration,
            };
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let received = thread::spawn(move || {
                let (mut peer, _) = listener.accept().unwrap();
                peer.set_read_timeout(Some(Duration::from_secs(40)))
                    .unwrap();
                let header =
                    b"CONNECT destination.test:443 HTTP/1.1\r\nHost: destination.test:443\r\n\r\n";
                let mut buf = vec![0; header.len()];
                peer.read_exact(&mut buf).unwrap();
                assert_eq!(buf, header);
                peer.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
                let mut data = Vec::new();
                peer.read_to_end(&mut data).unwrap();
                data
            });
            let flow = routes
                .select(
                    app,
                    Category::Tcp,
                    &Endpoint::host("destination.test", 443).unwrap(),
                )
                .unwrap();
            assert_eq!(flow.generation(), u64::from(generation));
            let tunnel = flow
                .tcp(
                    |proxy| {
                        assert_eq!(proxy.host, host);
                        let client = TcpStream::connect(address).unwrap();
                        client
                            .set_read_timeout(Some(Duration::from_secs(5)))
                            .unwrap();
                        Ok(client)
                    },
                    None,
                    || Err::<(), _>(Failure::Lost),
                )
                .unwrap();
            let crate::forward::Channel::Proxied(mut stream) = tunnel else {
                panic!()
            };
            stream.write_all(&[generation]).unwrap();
            Self {
                stream,
                received,
                generation,
            }
        }

        fn finish(mut self) {
            use std::io::Write;
            self.stream.write_all(&[99]).unwrap();
            drop(self.stream);
            assert_eq!(self.received.join().unwrap(), [self.generation, 99]);
        }
    }

    fn disabled_with_tunnel(dir: &Temp) -> (Owner, Tunnel) {
        let (s, id, app) = saved(dir);
        let mut o = owner(s, Box::new(accepted));
        let session = o.session.as_mut().unwrap();
        confirm(
            session,
            Change::Enable {
                id: id.clone(),
                enabled: true,
            },
        )
        .unwrap();
        let helper = Process::new(instance(3), "helper.exe".into(), Parent::Known(&app));
        let tunnel = Tunnel::open(&session.routes().unwrap(), &helper, "localhost", 1);
        confirm(session, Change::Enable { id, enabled: false }).unwrap();
        assert_eq!(session.affected(), ["helper.exe"]);
        let target = Endpoint::host("destination.test", 443).unwrap();
        let next = session
            .routes()
            .unwrap()
            .select(&helper, Category::Tcp, &target)
            .unwrap();
        assert!(matches!(
            next.tcp(|_| panic!(), None, || Ok(7)),
            Ok(crate::forward::Channel::Original(7))
        ));
        (o, tunnel)
    }

    #[test]
    fn disabled_rule_retains_old_transfer_until_it_finishes_or_times_out() {
        use std::{
            io::Write,
            time::{Duration, Instant},
        };
        for early in [false, true] {
            let dir = Temp::new("drain");
            let (mut o, mut tunnel) = disabled_with_tunnel(&dir);
            let now = Instant::now();
            assert_eq!(o.shutdown(now, now).unwrap(), Duration::from_secs(30));
            assert!(o.session.as_ref().unwrap().routes().is_err());
            assert!(o.writable().is_err());
            if early {
                tunnel.finish();
                assert!(
                    o.shutdown(now, now + Duration::from_millis(10))
                        .unwrap()
                        .is_zero()
                );
            } else {
                let end = now + Duration::from_secs(30);
                let tick = Duration::from_millis(1);
                assert_eq!(o.shutdown(end - tick, end - tick).unwrap(), tick);
                tunnel.stream.write_all(&[42]).unwrap();
                assert!(o.shutdown(end, end).unwrap().is_zero());
                assert!(tunnel.stream.write_all(&[99]).is_err());
                assert_eq!(tunnel.received.join().unwrap(), [1, 42]);
            }
            assert!(o.session.is_none());
        }
    }

    #[test]
    fn release_failure_cannot_extend_the_deadline_even_without_a_retry() {
        use std::{
            io::Write,
            time::{Duration, Instant},
        };
        let dir = Temp::new("retry-deadline");
        let (mut o, mut tunnel) = disabled_with_tunnel(&dir);
        let start = Instant::now();
        let end = start + Duration::from_secs(30);
        let mut forced = false;
        o.resources.release = Some(Box::new(move |_, deadline, force| {
            assert_eq!(deadline, end);
            if forced {
                assert!(force);
                return Ok(0);
            }
            forced = force;
            Err(Problem::ReleaseFailed)
        }));
        assert!(matches!(
            o.shutdown(start, start),
            Err(Problem::ReleaseFailed)
        ));
        assert_eq!(o.wait_for_retry(start, start), Some(end));
        assert_eq!(o.wait_for_retry(start, start), None);
        assert!(o.writable().is_err());
        o.expire_retry(start, end - Duration::from_millis(1));
        tunnel.stream.write_all(&[42]).unwrap();
        o.expire_retry(start, end);
        assert!(tunnel.stream.write_all(&[99]).is_err());
        assert_eq!(tunnel.received.join().unwrap(), [1, 42]);
        assert!(o.session.is_some());
        assert!(o.writable().is_err());
        assert_eq!(o.shutdown(start, end).unwrap(), Duration::ZERO);
        assert!(o.session.is_none());
    }

    #[test]
    fn controller_drop_cuts_through_old_generation_tunnels() {
        use std::io::Write;
        let dir = Temp::new("drop");
        let (o, mut tunnel) = disabled_with_tunnel(&dir);
        drop(o);
        assert!(tunnel.stream.write_all(&[99]).is_err());
        assert_eq!(tunnel.received.join().unwrap(), [1]);
    }

    #[test]
    #[ignore = "real 30-second deadline on a loopback HTTP tunnel"]
    fn real_exit_deadline() {
        use std::{
            io::Write,
            thread,
            time::{Duration, Instant},
        };
        let dir = Temp::new("real-deadline");
        let (mut o, mut tunnel) = disabled_with_tunnel(&dir);
        let start = Instant::now();
        loop {
            let wait = o.shutdown(start, Instant::now()).unwrap();
            if wait.is_zero() {
                break;
            }
            thread::sleep(wait.min(Duration::from_millis(100)));
        }
        let elapsed = start.elapsed();
        assert!(tunnel.stream.write_all(&[99]).is_err());
        assert_eq!(tunnel.received.join().unwrap(), [1]);
        println!("loopback deadline: {elapsed:?}");
        assert!((Duration::from_secs(30)..Duration::from_secs(31)).contains(&elapsed));
    }

    #[test]
    fn publish_failure_rolls_back_as_one_new_generation_or_marks_unknown() {
        for readable in [true, false] {
            let dir = Temp::new("publish");
            let (s, id, app) = saved(&dir);
            let root = dir.0.clone();
            let target = app.clone();
            let (send, recv) = std::sync::mpsc::channel();
            let mut o = owner(
                s,
                Box::new(move |expected, request| {
                    // Once the platform accepts 2, rollback must be conditional
                    // on 2 even though the on-disk state is still at 1.
                    assert_eq!(expected, request.generation - 1);
                    match request.generation {
                        1 => assert_eq!(request.applied.proxies[0].host, "localhost"),
                        2 => {
                            assert_eq!(request.applied.proxies[0].host, "new.test");
                            if readable {
                                let routes = crate::forward::Routes::confirmed(
                                    &request.applied,
                                    &request.controller,
                                    request.generation,
                                )
                                .unwrap();
                                send.send(Tunnel::open(&routes, &target, "new.test", 2))
                                    .unwrap();
                            }
                            interrupt_publish(&root);
                        }
                        3 => {
                            assert_eq!(request.applied.proxies[0].host, "localhost");
                            if !readable {
                                return Err(Problem::ApplyFailed);
                            }
                        }
                        _ => panic!(),
                    }
                    accepted(expected, request)
                }),
            );
            let s = o.session.as_mut().unwrap();
            confirm(s, Change::Enable { id, enabled: true }).unwrap();
            let old = receipt(s, &app, Category::Tcp);
            let initial =
                readable.then(|| Tunnel::open(&s.routes().unwrap(), &app, "localhost", 1));
            let before = fs::read(dir.0.join("config.json")).unwrap();
            let edit = proxy(Some(s.config().proxies[0].id.clone()), "new.test");
            let result = confirm(s, edit);
            assert_eq!(fs::read(dir.0.join("config.json")).unwrap(), before);
            assert_eq!(s.config().revision, 2);
            assert!(!s.observe(old, 4, ResultKind::Proxied));
            if readable {
                assert!(matches!(result, Err(Problem::RolledBack)));
                let restored = Tunnel::open(&s.routes().unwrap(), &app, "localhost", 3);
                initial.unwrap().finish();
                recv.try_recv().unwrap().finish();
                restored.finish();
                assert_eq!(view(s)["generation"], 3);
                assert_eq!(view(s)["effective"][0]["proxy"]["host"], "localhost");
            } else {
                assert!(matches!(result, Err(Problem::ApplyFailed)));
                assert!(s.routes().is_err());
                assert_eq!(view(s)["protectionLost"]["cleanupPending"], true);
            }
        }
    }

    use crate::platform::{Redirect, RuleInstaller, TcpIntake};
    use std::net::{SocketAddr, TcpListener, TcpStream};

    #[derive(Default)]
    struct ReceiverState {
        endpoints: Option<[SocketAddr; 2]>,
        redirect: Option<(SocketAddr, SocketAddr, Redirect)>,
    }

    impl ReceiverState {
        fn approve(&mut self, client: &TcpStream, proof: Redirect) {
            self.redirect = Some((
                client.peer_addr().unwrap(),
                client.local_addr().unwrap(),
                proof,
            ));
        }
    }

    fn loopback_owner(session: Session, fail_setup: bool) -> (Owner, Arc<Mutex<ReceiverState>>) {
        let state = Arc::new(Mutex::new(ReceiverState::default()));
        let published = state.clone();
        let verifier = state.clone();
        let status = Arc::new(Mutex::new(Readback {
            controller: instance(55),
            session_id: view(&session)["sessionId"].as_str().unwrap().to_owned(),
            generation: 0,
            applied: Default::default(),
        }));
        let read = status.clone();
        let mut deny = fail_setup;
        let intake = TcpIntake::new(
            Box::new(move || {
                if std::mem::take(&mut deny) {
                    Err(Problem::PermissionDenied)
                } else {
                    Ok(())
                }
            }),
            Box::new(move |expected, request, endpoints| {
                let mut actual = status.lock().unwrap();
                assert_eq!(expected, actual.generation);
                published.lock().unwrap().endpoints = endpoints;
                if fail_setup && request.generation == 2 {
                    return Err(Problem::ListenerUnavailable);
                }
                *actual = request.clone();
                Ok(actual.clone())
            }),
            Box::new(move |stream| {
                let (local, peer, proof) = verifier
                    .lock()
                    .unwrap()
                    .redirect
                    .take()
                    .ok_or(Failure::Unauthorized)?;
                assert_eq!(stream.local_addr().unwrap(), local);
                assert_eq!(stream.peer_addr().unwrap(), peer);
                Ok(proof)
            }),
        );
        let mut owner = Owner {
            session: Some(session),
            ..Default::default()
        };
        owner
            .attach(
                crate::platform::Adapter {
                    controller: instance(55),
                    readback: Box::new(move || Ok(read.lock().unwrap().clone())),
                    inspect: Box::new(|| Ok(vec![])),
                    installer: RuleInstaller::Loopback(intake),
                },
                Box::new(|_, _, _| Ok(0)),
            )
            .unwrap();
        (owner, state)
    }

    #[test]
    fn tcp_intake_is_transactional_and_only_releases_verified_connections() {
        use std::{
            io::{Read, Write},
            time::{Duration, Instant},
        };
        let dir = Temp::new("intake");
        let (session, id, app) = saved(&dir);
        let (mut o, receiver) = loopback_owner(session, true);
        let s = o.session.as_mut().unwrap();
        let on = Change::Enable {
            id: id.clone(),
            enabled: true,
        };
        assert!(matches!(
            confirm(s, on.clone()),
            Err(Problem::PermissionDenied)
        ));
        assert!(receiver.lock().unwrap().endpoints.is_none());
        assert!(matches!(
            confirm(s, on.clone()),
            Err(Problem::ListenerUnavailable)
        ));
        for addr in receiver.lock().unwrap().endpoints.take().unwrap() {
            // A failed native install must release both freshly bound ports.
            TcpListener::bind(addr).unwrap();
        }
        confirm(s, on).unwrap();
        let [v4, v6] = receiver.lock().unwrap().endpoints.unwrap();
        assert!(v4.is_ipv4() && v6.is_ipv6() && v4.ip().is_loopback() && v6.ip().is_loopback());
        let proof = || Redirect {
            session_id: view(s)["sessionId"].as_str().unwrap().to_owned(),
            generation: 3,
            process: app.clone(),
            target: Endpoint::host("fixture.test", 443).unwrap(),
        };
        let connect =
            |addr: SocketAddr| TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
        for kind in 0..5 {
            let mut client = connect(v4);
            client.write_all(b"not an authorization").unwrap();
            if kind != 0 {
                let mut info = proof();
                match kind {
                    1 => info.session_id.push('x'),
                    2 => info.generation -= 1,
                    3 => info.process = Process::new(instance(2), "unmatched".into(), Parent::Root),
                    _ => info.target = Endpoint::host("127.0.0.1", 443).unwrap(),
                }
                receiver.lock().unwrap().approve(&client, info);
            }
            assert!(matches!(s.try_accept_tcp(), Err(Failure::Unauthorized)));
        }
        let mut connections = Vec::new();
        for addr in [v4, v6] {
            let client = connect(addr);
            receiver.lock().unwrap().approve(&client, proof());
            let incoming = s.try_accept_tcp().unwrap().unwrap();
            assert_eq!(incoming.flow().source(), Some((id.as_str(), false)));
            connections.push((client, incoming.client));
        }
        confirm(s, Change::Enable { id, enabled: false }).unwrap();
        assert!(receiver.lock().unwrap().endpoints.is_none());
        assert!(s.try_accept_tcp().unwrap().is_none());
        for addr in [v4, v6] {
            assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_err());
        }
        for (client, stream) in &mut connections {
            client.write_all(b"x").unwrap();
            let mut data = [0];
            stream.read_exact(&mut data).unwrap();
            assert_eq!(data, [b'x']);
        }
        let start = Instant::now();
        assert_eq!(o.shutdown(start, start).unwrap(), Duration::from_secs(30));
        assert!(
            o.shutdown(start, start + Duration::from_secs(30))
                .unwrap()
                .is_zero()
        );
        for (_, mut stream) in connections {
            assert!(stream.write_all(b"y").is_err());
        }
    }

    #[test]
    fn tcp_intake_switch_keeps_existing_relay_and_honors_half_close() {
        use std::{
            io::{Read, Write},
            net::Shutdown,
            thread,
            time::Duration,
        };
        let timeout = Duration::from_secs(5);
        let serve = |tag: u8| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let endpoint = listener.local_addr().unwrap();
            let worker = thread::spawn(move || {
                let (mut peer, _) = listener.accept().unwrap();
                peer.set_read_timeout(Some(timeout)).unwrap();
                let header = b"CONNECT fixture.test:443 HTTP/1.1\r\nHost: fixture.test:443\r\n\r\n";
                let mut data = vec![0; header.len()];
                peer.read_exact(&mut data).unwrap();
                assert_eq!(data, header);
                peer.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
                peer.write_all(&[tag]).unwrap();
                let mut request = Vec::new();
                peer.read_to_end(&mut request).unwrap();
                assert_eq!(request, [tag, 42]);
                // This reply is produced only after the client's FIN.
                peer.write_all(&[tag, 99]).unwrap();
            });
            (endpoint, worker)
        };
        let (first, a) = serve(1);
        let (second, b) = serve(2);
        let dir = Temp::new("relay-switch");
        let (session, id, app) = saved(&dir);
        let (mut owner, receiver) = loopback_owner(session, false);
        let s = owner.session.as_mut().unwrap();
        confirm(
            s,
            Change::Enable {
                id: id.clone(),
                enabled: true,
            },
        )
        .unwrap();
        let pair = receiver.lock().unwrap().endpoints.unwrap();
        let mut pending = Vec::new();
        for tag in [1u8, 2] {
            if tag == 2 {
                let edit = proxy(Some(s.config().proxies[0].id.clone()), "second.test");
                confirm(s, edit).unwrap();
                assert_eq!(receiver.lock().unwrap().endpoints, Some(pair));
            }
            let mut client = TcpStream::connect(pair[usize::from(tag - 1)]).unwrap();
            client.set_read_timeout(Some(timeout)).unwrap();
            receiver.lock().unwrap().approve(
                &client,
                Redirect {
                    session_id: view(s)["sessionId"].as_str().unwrap().to_owned(),
                    generation: tag.into(),
                    process: app.clone(),
                    target: Endpoint::host("fixture.test", 443).unwrap(),
                },
            );
            let incoming = s.try_accept_tcp().unwrap().unwrap();
            client.write_all(&[tag]).unwrap();
            let channel = incoming
                .open(
                    |proxy| {
                        let address = match proxy.host.as_str() {
                            "localhost" => first,
                            "second.test" => second,
                            _ => panic!(),
                        };
                        let stream = TcpStream::connect(address).unwrap();
                        stream.set_read_timeout(Some(timeout)).unwrap();
                        Ok(stream)
                    },
                    None,
                    |_| Err::<(), _>(Failure::Lost),
                )
                .unwrap();
            let crate::forward::Channel::Proxied(relay) = channel else {
                panic!()
            };
            let worker = thread::spawn(move || relay.run());
            let mut greeting = [0];
            client.read_exact(&mut greeting).unwrap();
            assert_eq!(greeting, [tag]);
            pending.push((tag, client, worker));
        }
        confirm(s, Change::Enable { id, enabled: false }).unwrap();
        assert_eq!(s.affected(), [app.app_key()]);
        for (tag, mut client, worker) in pending {
            client.write_all(&[42]).unwrap();
            client.shutdown(Shutdown::Write).unwrap();
            let mut reply = Vec::new();
            client.read_to_end(&mut reply).unwrap();
            assert_eq!(reply, [tag, 99]);
            worker.join().unwrap().unwrap();
        }
        a.join().unwrap();
        b.join().unwrap();
        assert!(s.affected().is_empty());
    }

    #[test]
    fn tcp_intake_stops_before_native_release_even_if_cleanup_fails() {
        use crate::platform::ReleaseReason;
        use std::time::Instant;
        for reason in [
            ReleaseReason::Confirmed(Instant::now()),
            ReleaseReason::ComponentLost,
            ReleaseReason::ControllerLost,
        ] {
            let dir = Temp::new("tcp-stop");
            let (session, id, _) = saved(&dir);
            let (mut owner, receiver) = loopback_owner(session, false);
            let s = owner.session.as_mut().unwrap();
            confirm(s, Change::Enable { id, enabled: true }).unwrap();
            let session_id = view(s)["sessionId"].as_str().unwrap().to_owned();
            let endpoints = receiver.lock().unwrap().endpoints.unwrap();
            for address in endpoints {
                assert!(TcpListener::bind(address).is_err());
            }
            let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let count = attempts.clone();
            owner.resources.release = Some(Box::new(move |actual, _, _| {
                assert_eq!(actual, reason);
                for address in endpoints {
                    TcpListener::bind(address).expect("intake should already be closed");
                }
                if count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                    return Err(Problem::ReleaseFailed);
                }
                Ok(0)
            }));
            match reason {
                ReleaseReason::Confirmed(start) => {
                    assert!(matches!(
                        owner.shutdown(start, start),
                        Err(Problem::ReleaseFailed)
                    ));
                    assert!(owner.shutdown(start, start).unwrap().is_zero());
                }
                ReleaseReason::ComponentLost => {
                    assert!(matches!(
                        owner.lost(&session_id, 1, LossReason::ComponentLost),
                        Err(Problem::ReleaseFailed)
                    ));
                    owner.retry_cleanup().unwrap();
                }
                ReleaseReason::ControllerLost => drop(owner),
            }
            let expected = if reason == ReleaseReason::ControllerLost {
                1
            } else {
                2
            };
            assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), expected);
        }
    }

    #[test]
    fn preparation_failure_requires_a_matching_fresh_readback() {
        let dir = Temp::new("prepare");
        let (session, id, _) = saved(&dir);
        let mut o = owner(
            session,
            Box::new(|expected, request| match request.generation {
                1 => Err(Problem::PermissionDenied),
                2 | 4 => accepted(expected, request),
                3 => Err(Problem::ListenerUnavailable),
                _ => panic!(),
            }),
        );
        let s = o.session.as_mut().unwrap();
        let on = Change::Enable {
            id: id.clone(),
            enabled: true,
        };
        assert!(matches!(
            confirm(s, on.clone()),
            Err(Problem::PermissionDenied)
        ));
        assert_eq!(view(s)["failedRules"][0], id);
        assert!(view(s)["protectionLost"].is_null());
        assert_eq!(view(s)["canEnable"], true);
        confirm(s, on).unwrap();
        let before = view(s);
        let update = proxy(Some(s.config().proxies[0].id.clone()), "retry.test");
        assert!(matches!(
            confirm(s, update.clone()),
            Err(Problem::ListenerUnavailable)
        ));
        assert_eq!(view(s), before);
        confirm(s, update).unwrap();
        assert_eq!(view(s)["generation"], 4);
        assert_eq!(s.config().proxies[0].host, "retry.test");
    }

    #[test]
    fn preparation_error_cannot_hide_a_disconnected_component() {
        let dir = Temp::new("prepare-lost");
        let (session, id, _) = saved(&dir);
        let initial = Readback {
            controller: instance(55),
            session_id: view(&session)["sessionId"].as_str().unwrap().to_owned(),
            generation: 0,
            applied: Default::default(),
        };
        let state = Arc::new(Mutex::new(Ok(initial)));
        let read = state.clone();
        let mut o = Owner {
            session: Some(session),
            ..Default::default()
        };
        o.attach(
            crate::platform::Adapter {
                controller: instance(55),
                inspect: Box::new(|| Ok(vec![])),
                readback: Box::new(move || read.lock().unwrap().clone()),
                installer: RuleInstaller::Native(Box::new(move |expected, request| {
                    if expected == 0 {
                        *state.lock().unwrap() = Ok(request.clone());
                        return accepted(expected, request);
                    }
                    *state.lock().unwrap() = Err(LossReason::ComponentLost);
                    Err(Problem::PermissionDenied)
                })),
            },
            Box::new(|_, _, _| Ok(0)),
        )
        .unwrap();
        let s = o.session.as_mut().unwrap();
        confirm(
            s,
            Change::Enable {
                id: id.clone(),
                enabled: true,
            },
        )
        .unwrap();
        assert!(matches!(
            confirm(s, Change::Enable { id, enabled: false }),
            Err(Problem::ApplyFailed)
        ));
        assert!(s.routes().is_err());
        assert_eq!(view(s)["protectionLost"]["reason"], "componentLost");
        assert_eq!(view(s)["protectionLost"]["cleanupPending"], true);
        o.retry_cleanup().unwrap();
    }

    #[test]
    fn explicit_rejection_preserves_known_state_and_can_be_retried() {
        let dir = Temp::new("reject");
        let (s, id, _) = saved(&dir);
        let mut o = owner(
            s,
            Box::new(|expected, request| {
                // Both the initial attempt and its retry start from no active set.
                assert_eq!(expected, 0);
                if request.generation == 1 {
                    Ok(Readback {
                        generation: 0,
                        applied: Default::default(),
                        ..request.clone()
                    })
                } else {
                    accepted(expected, request)
                }
            }),
        );
        let s = o.session.as_mut().unwrap();
        let on = Change::Enable {
            id: id.clone(),
            enabled: true,
        };
        assert!(matches!(confirm(s, on.clone()), Err(Problem::ApplyFailed)));
        let snapshot = view(s);
        assert_eq!(snapshot["failedRules"][0], id);
        assert!(snapshot["protectionLost"].is_null());
        assert!(snapshot["effective"].as_array().unwrap().is_empty());
        assert!(snapshot["canEnable"].as_bool().unwrap());
        confirm(s, on).unwrap();
        assert!(view(s)["failedRules"].as_array().unwrap().is_empty());
        assert_eq!(view(s)["effective"][0]["ruleId"], id);
    }

    #[test]
    fn edit_after_rejection_uses_the_confirmed_generation_and_refuses_unexpected_state() {
        let dir = Temp::new("conditional-apply");
        let (session, id, _) = saved(&dir);
        let mut platform: Option<Readback> = None;
        let mut o = owner(
            session,
            Box::new(move |expected, request| {
                let current = platform.as_ref().map_or(0, |r| r.generation);
                assert_eq!(expected, current);
                match request.generation {
                    1 | 3 => {
                        platform = Some(request.clone());
                        accepted(expected, request)
                    }
                    2 => Ok(platform.clone().unwrap()),
                    4 => {
                        // The platform has a different session. It must not be overwritten.
                        let mut foreign = platform.clone().unwrap();
                        foreign.session_id.push('x');
                        Ok(foreign)
                    }
                    _ => panic!(),
                }
            }),
        );
        let s = o.session.as_mut().unwrap();
        confirm(
            s,
            Change::Enable {
                id: id.clone(),
                enabled: true,
            },
        )
        .unwrap();
        let update = proxy(Some(s.config().proxies[0].id.clone()), "retry.test");
        assert!(matches!(
            confirm(s, update.clone()),
            Err(Problem::ApplyFailed)
        ));
        assert_eq!(view(s)["generation"], 1);
        assert_eq!(s.config().proxies[0].host, "localhost");
        confirm(s, update).unwrap();
        assert_eq!(view(s)["generation"], 3);
        assert_eq!(s.config().proxies[0].host, "retry.test");
        assert!(matches!(
            confirm(s, Change::Enable { id, enabled: false }),
            Err(Problem::ApplyFailed)
        ));
        assert!(s.routes().is_err());
        assert_eq!(view(s)["protectionLost"]["cleanupPending"], true);
        o.retry_cleanup().unwrap();
        assert_eq!(
            view(o.session.as_ref().unwrap())["protectionLost"]["cleanupPending"],
            false
        );
    }

    use crate::vault::{Action, Entry, Intent, LocalStore, Password};
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    #[derive(Default)]
    struct Items {
        entries: HashMap<String, Entry>,
        locked: bool,
        wrong_read: bool,
    }
    #[derive(Clone, Default)]
    struct FakeStore(Arc<Mutex<Items>>);

    fn copy(item: &Entry) -> Entry {
        Entry {
            user: item.user.clone(),
            proxy: item.proxy.clone(),
            password: Password::new(item.password.expose().to_owned()),
        }
    }
    impl LocalStore for FakeStore {
        fn write(&mut self, key: &str, item: &Entry) -> Result<(), Problem> {
            let mut store = self.0.lock().unwrap();
            if store.locked {
                return Err(Problem::VaultUnavailable);
            }
            store.entries.insert(key.into(), copy(item));
            Ok(())
        }
        fn read(&mut self, key: &str) -> Result<Entry, Problem> {
            let store = self.0.lock().unwrap();
            let mut item = store
                .entries
                .get(key)
                .map(copy)
                .ok_or(Problem::CredentialRequired)?;
            if store.wrong_read {
                item.password = Password::new("synthetic-corrupt".into());
            }
            Ok(item)
        }
        fn remove(&mut self, key: &str) -> Result<(), Problem> {
            let mut store = self.0.lock().unwrap();
            if store.locked {
                return Err(Problem::VaultUnavailable);
            }
            store.entries.remove(key);
            Ok(())
        }
        fn owned(&mut self) -> Result<Vec<String>, Problem> {
            Ok(self.0.lock().unwrap().entries.keys().cloned().collect())
        }
    }
    fn login(id: Option<String>, host: &str) -> Change {
        Change::Proxy {
            id,
            name: "Office".into(),
            kind: Kind::Socks5,
            host: host.into(),
            port: 1080,
            auth: Auth::Password {
                username: "account".into(),
            },
        }
    }
    fn replace(remember: bool) -> Intent {
        Intent {
            action: Action::Replace,
            remember,
        }
    }
    fn sample() -> Option<Password> {
        Some(Password::new("synthetic-only-123".into()))
    }

    #[test]
    fn secret_is_gated_session_only_and_bound_to_the_exact_proxy() {
        let dir = Temp::new("secret");
        let mut s = Session::open(&dir.0).unwrap();
        assert!(matches!(
            s.connect_native_vault(),
            Err(Problem::AttributionUnavailable)
        ));
        assert!(matches!(
            s.apply_edit(0, login(None, "localhost"), None, replace(false), sample()),
            Err(Problem::AttributionUnavailable)
        ));
        let mut o = owner(s, Box::new(accepted));
        let s = o.session.as_mut().unwrap();
        assert!(matches!(
            s.apply_edit(0, login(None, "localhost"), None, replace(true), sample()),
            Err(Problem::VaultUnavailable)
        ));
        assert!(matches!(
            s.apply_edit(
                0,
                login(None, "localhost"),
                None,
                replace(false),
                Some(Password::new("x".repeat(256)))
            ),
            Err(Problem::InvalidPassword)
        ));
        let saved = s
            .apply_edit(0, login(None, "localhost"), None, replace(false), sample())
            .unwrap();
        let p = &saved.proxies[0];
        let status = view(s);
        assert_eq!(status["credentials"][&p.id]["needsPassword"], false);
        assert_eq!(status["credentials"][&p.id]["remember"], false);
        assert!(!status.to_string().contains("synthetic-only"));
        assert!(
            !fs::read_to_string(dir.0.join("config.json"))
                .unwrap()
                .contains("synthetic-only")
        );
        assert!(matches!(
            s.apply(1, login(Some(p.id.clone()), "other.test"), None),
            Err(Problem::CredentialRequired)
        ));
        assert_eq!(s.config().revision, 1);
        drop(o);
        let s = Session::open(&dir.0).unwrap();
        assert_eq!(view(&s)["credentials"][&p.id]["needsPassword"], true);
    }

    #[test]
    fn persistent_reference_is_private_cleanup_retries_and_tampering_cannot_rebind() {
        let dir = Temp::new("reference");
        let backend = FakeStore::default();
        let mut o = owner(Session::open(&dir.0).unwrap(), Box::new(accepted));
        let s = o.session.as_mut().unwrap();
        s.connect_vault(Box::new(backend.clone())).unwrap();
        let saved = s
            .apply_edit(0, login(None, "localhost"), None, replace(true), sample())
            .unwrap();
        let id = saved.proxies[0].id.clone();
        let path = dir.0.join("config.json");
        let disk = fs::read_to_string(&path).unwrap();
        let reference = serde_json::from_str::<serde_json::Value>(&disk).unwrap()["credentialRefs"]
            [&id]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(!disk.contains("synthetic-only"));
        assert!(!view(s).to_string().contains(&reference));
        assert_eq!(view(s)["credentials"][&id]["remember"], true);
        drop(o);
        fs::write(&path, disk.replace("localhost", "different.test")).unwrap();
        let mut o = owner(Session::open(&dir.0).unwrap(), Box::new(accepted));
        let s = o.session.as_mut().unwrap();
        s.connect_vault(Box::new(backend.clone())).unwrap();
        assert_eq!(view(s)["credentials"][&id]["needsPassword"], true);
        drop(o);
        fs::write(&path, disk).unwrap();
        let mut o = owner(Session::open(&dir.0).unwrap(), Box::new(accepted));
        let s = o.session.as_mut().unwrap();
        s.connect_vault(Box::new(backend.clone())).unwrap();
        assert_eq!(view(s)["credentials"][&id]["needsPassword"], false);
        backend.0.lock().unwrap().locked = true;
        s.apply_edit(
            1,
            login(Some(id.clone()), "localhost"),
            None,
            Intent::default(),
            None,
        )
        .unwrap();
        let now = view(s);
        assert_eq!(now["credentialCleanupPending"], true);
        assert_eq!(now["credentials"][&id]["remember"], false);
        assert_eq!(now["credentials"][&id]["needsPassword"], false);
        assert!(!fs::read_to_string(&path).unwrap().contains(&reference));
        assert!(s.retry_credentials().is_err());
        backend.0.lock().unwrap().locked = false;
        s.retry_credentials().unwrap();
        assert!(backend.0.lock().unwrap().entries.is_empty());
        s.apply_edit(
            2,
            login(Some(id.clone()), "localhost"),
            None,
            Intent {
                action: Action::Clear,
                remember: false,
            },
            None,
        )
        .unwrap();
        assert_eq!(view(s)["credentials"][&id]["needsPassword"], true);
    }

    #[test]
    fn shared_proxy_password_change_requires_fresh_confirmation_and_does_not_leak() {
        let dir = Temp::new("rotation");
        let (s, rule, _) = saved(&dir);
        let backend = FakeStore::default();
        let root = dir.0.clone();
        let keeper = backend.clone();
        let mut o = owner(
            s,
            Box::new(move |expected, request| {
                if request.generation == 3 {
                    // Simulate a failed publish after a new password was staged.
                    let mut vault = keeper.0.lock().unwrap();
                    assert_eq!(vault.entries.len(), 2);
                    vault.locked = true;
                    interrupt_publish(&root);
                }
                accepted(expected, request)
            }),
        );
        let s = o.session.as_mut().unwrap();
        s.connect_vault(Box::new(backend.clone())).unwrap();
        let edit = login(Some(s.config().proxies[0].id.clone()), "localhost");
        let ask = |s: &mut Session| {
            let Err(problem) = s.apply_edit(
                s.config().revision,
                edit.clone(),
                None,
                replace(true),
                sample(),
            ) else {
                panic!()
            };
            assert!(
                !serde_json::to_string(&problem)
                    .unwrap()
                    .contains("synthetic-only")
            );
            let Problem::ConfirmationRequired { confirmation, .. } = problem else {
                panic!()
            };
            confirmation
        };
        let token = ask(s);
        assert!(backend.0.lock().unwrap().entries.is_empty());
        assert!(matches!(
            s.apply_edit(2, edit.clone(), Some(token), replace(false), sample()),
            Err(Problem::StaleRevision)
        ));
        let token = ask(s);
        s.apply_edit(2, edit.clone(), Some(token), replace(true), sample())
            .unwrap();
        confirm(
            s,
            Change::Enable {
                id: rule,
                enabled: true,
            },
        )
        .unwrap();
        let p = s.config().proxies[0].clone();
        assert!(s.password_for(1, &p).is_some());
        let mut other = p.clone();
        other.port += 1;
        assert!(s.password_for(1, &other).is_none());
        let token = ask(s);
        s.apply_edit(
            3,
            edit.clone(),
            Some(token),
            replace(true),
            Some(Password::new("synthetic-next".into())),
        )
        .unwrap();
        assert!(s.password_for(1, &p).is_none());
        assert!(s.password_for(2, &p).is_some());
        assert_eq!(backend.0.lock().unwrap().entries.len(), 1);
        let token = ask(s);
        assert!(matches!(
            s.apply_edit(4, edit, Some(token), replace(true), sample()),
            Err(Problem::RolledBack)
        ));
        assert_eq!(s.config().revision, 4);
        assert!(s.password_for(3, &p).is_none());
        assert!(s.password_for(4, &p).is_some());
        assert_eq!(view(s)["credentialCleanupPending"], true);
        assert!(!view(s).to_string().contains("synthetic"));
        drop(o);
        backend.0.lock().unwrap().locked = false;
        let mut o = owner(Session::open(&dir.0).unwrap(), Box::new(accepted));
        let s = o.session.as_mut().unwrap();
        s.connect_vault(Box::new(backend.clone())).unwrap();
        let vault = backend.0.lock().unwrap();
        assert_eq!(vault.entries.len(), 1);
        assert!(vault.entries.values().next().unwrap().password.expose() == "synthetic-next");
        assert_eq!(view(s)["credentials"][&p.id]["needsPassword"], false);
        assert!(s.routes().is_err());
    }

    #[test]
    fn locked_store_can_switch_to_session_and_recover_orphans_on_restart() {
        let dir = Temp::new("locked-vault");
        let backend = FakeStore::default();
        let mut o = owner(Session::open(&dir.0).unwrap(), Box::new(accepted));
        let s = o.session.as_mut().unwrap();
        s.connect_vault(Box::new(backend.clone())).unwrap();
        let saved = s
            .apply_edit(0, login(None, "localhost"), None, replace(true), sample())
            .unwrap();
        let id = saved.proxies[0].id.clone();
        drop(o);
        let mut o = owner(Session::open(&dir.0).unwrap(), Box::new(accepted));
        let s = o.session.as_mut().unwrap();
        s.apply_edit(
            1,
            login(Some(id.clone()), "localhost"),
            None,
            replace(false),
            sample(),
        )
        .unwrap();
        let status = view(s);
        assert_eq!(status["credentials"][&id]["needsPassword"], false);
        assert_eq!(status["credentials"][&id]["remember"], false);
        assert_eq!(status["credentialCleanupPending"], true);
        assert_eq!(backend.0.lock().unwrap().entries.len(), 1);
        drop(o);
        let mut o = owner(Session::open(&dir.0).unwrap(), Box::new(accepted));
        let s = o.session.as_mut().unwrap();
        s.connect_vault(Box::new(backend.clone())).unwrap();
        assert_eq!(view(s)["credentials"][&id]["needsPassword"], true);
        assert!(backend.0.lock().unwrap().entries.is_empty());
    }

    #[test]
    fn cancelled_or_failed_replace_preserves_prior_item_and_delete_removes_it() {
        let dir = Temp::new("failed-vault");
        let mut backend = FakeStore::default();
        let mut o = owner(Session::open(&dir.0).unwrap(), Box::new(accepted));
        let s = o.session.as_mut().unwrap();
        s.connect_vault(Box::new(backend.clone())).unwrap();
        let saved = s
            .apply_edit(0, login(None, "localhost"), None, replace(true), sample())
            .unwrap();
        let id = saved.proxies[0].id.clone();
        let old = backend.owned().unwrap().pop().unwrap();
        let path = dir.0.join("config.json");
        let original = fs::read(&path).unwrap();
        backend.0.lock().unwrap().wrong_read = true;
        let bad = s.apply_edit(
            1,
            login(Some(id.clone()), "localhost"),
            None,
            replace(true),
            sample(),
        );
        assert!(matches!(bad, Err(Problem::VaultUnavailable)));
        assert_eq!(backend.owned().unwrap(), vec![old.clone()]);
        assert_eq!(fs::read(&path).unwrap(), original);
        backend.0.lock().unwrap().wrong_read = false;
        let sequence = view(s)["sequence"].as_u64().unwrap();
        backend.0.lock().unwrap().locked = true;
        let bad = s.apply_edit(
            1,
            login(Some(id.clone()), "new.test"),
            None,
            replace(true),
            sample(),
        );
        assert!(matches!(bad, Err(Problem::VaultUnavailable)));
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(s.config().revision, 1);
        assert!(view(s)["sequence"].as_u64().unwrap() > sequence);
        assert_eq!(view(s)["credentialCleanupPending"], true);
        backend.0.lock().unwrap().locked = false;
        s.retry_credentials().unwrap();
        assert_eq!(backend.owned().unwrap(), vec![old]);
        s.apply(1, Change::DeleteProxy { id }, None).unwrap();
        assert!(backend.0.lock().unwrap().entries.is_empty());
    }
}

mod multi_proxy_tests {
    use super::*;
    use crate::launcher::ShortcutEdit;
    use crate::session::Owner;
    use proxy_core::model::{Error as ModelError, Rule};

    fn view(s: &Session) -> serde_json::Value {
        serde_json::to_value(s.snapshot()).unwrap()
    }

    fn controlled(dir: &Temp) -> Owner {
        let session = Session::open(&dir.0).unwrap();
        super::native_readback::controllable(
            session,
            Box::new(|_, request| Ok(request.clone())),
            Box::new(|| Ok(vec![])),
        )
        .0
    }

    fn apps(dir: &Temp) -> (PathBuf, PathBuf) {
        let first = dunce::canonicalize(std::env::current_exe().unwrap()).unwrap();
        let second = dir.0.join("助手 B.exe");
        fs::write(&second, b"fixture").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&second, fs::Permissions::from_mode(0o700)).unwrap();
        }
        (first, dunce::canonicalize(&second).unwrap())
    }

    fn add_proxy(s: &mut Session, name: &str, kind: Kind, port: u16, auth: Auth) -> String {
        let revision = s.config().revision;
        s.apply(
            revision,
            Change::Proxy {
                id: None,
                name: name.into(),
                kind,
                host: "localhost".into(),
                port,
                auth,
            },
            None,
        )
        .unwrap()
        .proxies
        .iter()
        .find(|p| p.name == name)
        .unwrap()
        .id
        .clone()
    }

    fn create_rule(s: &mut Session, token: &str, proxy_id: &str, policy: Policy) -> Rule {
        let revision = s.config().revision;
        let saved = s
            .apply(
                revision,
                Change::Rule {
                    id: None,
                    selection_ids: vec![token.to_owned()],
                    proxy_id: proxy_id.to_owned(),
                    on_failure: policy,
                },
                None,
            )
            .unwrap();
        saved.rules.last().unwrap().clone()
    }

    fn activate(s: &mut Session, id: &str) {
        let revision = s.config().revision;
        let edit = Change::Enable {
            id: id.to_owned(),
            enabled: true,
        };
        match s.apply(revision, edit.clone(), None) {
            Err(Problem::ConfirmationRequired { confirmation, .. }) => {
                s.apply(revision, edit, Some(confirmation)).unwrap();
            }
            Ok(_) => {}
            result => panic!("{result:?}"),
        }
    }

    fn confirmation(s: &mut Session, edit: Change) -> String {
        let revision = s.config().revision;
        match s.apply(revision, edit, None) {
            Err(Problem::ConfirmationRequired {
                confirmation,
                affected,
                ..
            }) => {
                assert!(!affected.is_empty());
                confirmation
            }
            result => panic!("{result:?}"),
        }
    }

    #[test]
    fn select_rule_swaps_the_active_entry_only_after_confirmation() {
        let dir = Temp::new("select-active");
        let mut owner = controlled(&dir);
        let s = owner.session.as_mut().unwrap();
        let p1 = add_proxy(s, "Office", Kind::Http, 8080, Auth::None);
        let p2 = add_proxy(s, "Backup", Kind::Socks5, 9090, Auth::None);
        let (_, second) = apps(&dir);
        let selection = s.select(&[second]).unwrap().remove(0);
        let r1 = create_rule(s, &selection.selection_id, &p1, Policy::Block);
        let revision = s.config().revision;
        let saved = s
            .apply(
                revision,
                Change::AddEntry {
                    app_key: r1.app.app_key.clone(),
                    proxy_id: p2.clone(),
                    on_failure: Policy::Restore,
                },
                None,
            )
            .unwrap();
        let r2 = saved
            .rules
            .iter()
            .find(|r| r.proxy_id == p2)
            .unwrap()
            .clone();
        assert!(r1.selected);
        assert!(!r2.selected);
        let revision = s.config().revision;
        assert!(matches!(
            s.apply(
                revision,
                Change::Enable {
                    id: r2.id.clone(),
                    enabled: true
                },
                None
            ),
            Err(Problem::InvalidInput {
                field: ModelError::NotCurrent
            })
        ));
        activate(s, &r1.id);
        assert_eq!(view(s)["effective"][0]["ruleId"], r1.id);
        let revision = s.config().revision;
        let before = s.config().clone();
        let token = match s.apply(revision, Change::SelectRule { id: r2.id.clone() }, None) {
            Err(Problem::ConfirmationRequired {
                confirmation,
                affected,
                may_restore,
            }) => {
                assert!(may_restore);
                assert!(affected.contains(&r1.app.location));
                confirmation
            }
            result => panic!("{result:?}"),
        };
        assert_eq!(s.config(), &before);
        assert_eq!(view(s)["effective"][0]["ruleId"], r1.id);
        let next = s
            .apply(
                revision,
                Change::SelectRule { id: r2.id.clone() },
                Some(token),
            )
            .unwrap();
        assert!(next.rules.iter().any(|r| r.id == r2.id && r.selected));
        assert!(next.rules.iter().any(|r| r.id == r1.id && !r.selected));
        let snapshot = view(s);
        let effective = snapshot["effective"].as_array().unwrap();
        assert_eq!(effective.len(), 1);
        assert_eq!(effective[0]["ruleId"], r2.id);
        assert_eq!(effective[0]["proxy"]["id"], p2);
        let revision = s.config().revision;
        let idle = s
            .apply(revision, Change::SelectRule { id: r2.id.clone() }, None)
            .unwrap();
        assert_eq!(idle.revision, revision);
        let revision = s.config().revision;
        assert!(matches!(
            s.apply(
                revision,
                Change::SelectRule { id: r1.id.clone() },
                Some("wrong".into()),
            ),
            Err(Problem::StaleRevision)
        ));
        let token = confirmation(s, Change::SelectRule { id: r1.id.clone() });
        s.apply(
            revision,
            Change::SelectRule { id: r1.id.clone() },
            Some(token),
        )
        .unwrap();
        assert_eq!(view(s)["effective"][0]["ruleId"], r1.id);
        let revision = s.config().revision;
        assert!(matches!(
            s.apply(
                revision,
                Change::SelectRule {
                    id: "missing".into()
                },
                None,
            ),
            Err(Problem::InvalidInput {
                field: ModelError::MissingRule
            })
        ));
    }

    #[test]
    fn selecting_an_inactive_entry_persists_without_confirmation() {
        let dir = Temp::new("select-inactive");
        let mut state = Session::open(&dir.0).unwrap();
        let s = &mut state;
        let p1 = add_proxy(s, "Office", Kind::Http, 8080, Auth::None);
        let p2 = add_proxy(s, "Backup", Kind::Socks5, 9090, Auth::None);
        let (_, second) = apps(&dir);
        let selection = s.select(std::slice::from_ref(&second)).unwrap().remove(0);
        let r1 = create_rule(s, &selection.selection_id, &p1, Policy::Block);
        let revision = s.config().revision;
        let saved = s
            .apply(
                revision,
                Change::AddEntry {
                    app_key: r1.app.app_key.clone(),
                    proxy_id: p2.clone(),
                    on_failure: Policy::Restore,
                },
                None,
            )
            .unwrap();
        let r2 = saved
            .rules
            .iter()
            .find(|r| r.proxy_id == p2)
            .unwrap()
            .clone();
        let revision = saved.revision;
        let next = s
            .apply(revision, Change::SelectRule { id: r2.id.clone() }, None)
            .unwrap();
        assert_eq!(next.revision, revision + 1);
        assert!(next.rules.iter().any(|r| r.id == r2.id && r.selected));
        assert!(next.rules.iter().any(|r| r.id == r1.id && !r.selected));
        assert!(view(s)["effective"].as_array().unwrap().is_empty());
    }

    #[test]
    fn selecting_entry_without_password_fails_before_confirmation() {
        let dir = Temp::new("select-credential");
        let mut owner = controlled(&dir);
        let s = owner.session.as_mut().unwrap();
        let p1 = add_proxy(s, "Office", Kind::Http, 8080, Auth::None);
        let p2 = add_proxy(
            s,
            "Locked",
            Kind::Socks5,
            9090,
            Auth::Password {
                username: "fixture".into(),
            },
        );
        let (_, second) = apps(&dir);
        let selection = s.select(&[second]).unwrap().remove(0);
        let r1 = create_rule(s, &selection.selection_id, &p1, Policy::Block);
        let revision = s.config().revision;
        let saved = s
            .apply(
                revision,
                Change::AddEntry {
                    app_key: r1.app.app_key.clone(),
                    proxy_id: p2.clone(),
                    on_failure: Policy::Block,
                },
                None,
            )
            .unwrap();
        let r2 = saved
            .rules
            .iter()
            .find(|r| r.proxy_id == p2)
            .unwrap()
            .clone();
        activate(s, &r1.id);
        let revision = s.config().revision;
        let before = s.config().clone();
        assert!(matches!(
            s.apply(revision, Change::SelectRule { id: r2.id }, None),
            Err(Problem::CredentialRequired)
        ));
        assert_eq!(s.config(), &before);
        assert_eq!(view(s)["effective"][0]["ruleId"], r1.id);
    }

    #[test]
    fn deleting_selected_entry_promotes_the_next_saved_entry() {
        let dir = Temp::new("delete-selected");
        let mut owner = controlled(&dir);
        let s = owner.session.as_mut().unwrap();
        let p1 = add_proxy(s, "Office", Kind::Http, 8080, Auth::None);
        let p2 = add_proxy(s, "Backup", Kind::Socks5, 9090, Auth::None);
        let (_, second) = apps(&dir);
        let selection = s.select(&[second]).unwrap().remove(0);
        let r1 = create_rule(s, &selection.selection_id, &p1, Policy::Block);
        let revision = s.config().revision;
        let saved = s
            .apply(
                revision,
                Change::AddEntry {
                    app_key: r1.app.app_key.clone(),
                    proxy_id: p2.clone(),
                    on_failure: Policy::Block,
                },
                None,
            )
            .unwrap();
        let r2 = saved
            .rules
            .iter()
            .find(|r| r.proxy_id == p2)
            .unwrap()
            .clone();
        let revision = s.config().revision;
        s.apply(revision, Change::DeleteRule { id: r2.id.clone() }, None)
            .unwrap();
        assert_eq!(s.config().rules.len(), 1);
        assert!(s.config().rules[0].selected);
        let revision = s.config().revision;
        let again = s
            .apply(
                revision,
                Change::AddEntry {
                    app_key: r1.app.app_key.clone(),
                    proxy_id: p2.clone(),
                    on_failure: Policy::Block,
                },
                None,
            )
            .unwrap();
        let r2 = again
            .rules
            .iter()
            .find(|r| r.proxy_id == p2)
            .unwrap()
            .clone();
        assert!(r1.selected);
        activate(s, &r1.id);
        let token = confirmation(s, Change::DeleteRule { id: r1.id.clone() });
        let revision = s.config().revision;
        let next = s
            .apply(
                revision,
                Change::DeleteRule { id: r1.id.clone() },
                Some(token),
            )
            .unwrap();
        assert!(next.rules.iter().all(|r| r.id != r1.id));
        assert!(next.rules.iter().any(|r| r.id == r2.id && r.selected));
        let snapshot = view(s);
        let effective = snapshot["effective"].as_array().unwrap();
        assert_eq!(effective.len(), 1);
        assert_eq!(effective[0]["ruleId"], r2.id);
        let p3 = add_proxy(
            s,
            "Locked",
            Kind::Http,
            7070,
            Auth::Password {
                username: "fixture".into(),
            },
        );
        let revision = s.config().revision;
        s.apply(
            revision,
            Change::AddEntry {
                app_key: r1.app.app_key.clone(),
                proxy_id: p3,
                on_failure: Policy::Block,
            },
            None,
        )
        .unwrap();
        let revision = s.config().revision;
        let before = s.config().clone();
        assert!(matches!(
            s.apply(revision, Change::DeleteRule { id: r2.id.clone() }, None),
            Err(Problem::CredentialRequired)
        ));
        assert_eq!(s.config(), &before);
        assert_eq!(view(s)["effective"][0]["ruleId"], r2.id);
    }

    #[test]
    fn relocating_an_app_updates_every_entry_and_rejects_occupied_locations() {
        let dir = Temp::new("relocate-app");
        let mut state = Session::open(&dir.0).unwrap();
        let s = &mut state;
        let p1 = add_proxy(s, "Office", Kind::Http, 8080, Auth::None);
        let p2 = add_proxy(s, "Backup", Kind::Socks5, 9090, Auth::None);
        let (first, second) = apps(&dir);
        let selection = s.select(std::slice::from_ref(&second)).unwrap().remove(0);
        let r1 = create_rule(s, &selection.selection_id, &p1, Policy::Block);
        let revision = s.config().revision;
        s.apply(
            revision,
            Change::AddEntry {
                app_key: r1.app.app_key.clone(),
                proxy_id: p2.clone(),
                on_failure: Policy::Block,
            },
            None,
        )
        .unwrap();
        let moved = s.select(std::slice::from_ref(&first)).unwrap().remove(0);
        let edit = Change::Rule {
            id: Some(r1.id.clone()),
            selection_ids: vec![moved.selection_id.clone()],
            proxy_id: p1.clone(),
            on_failure: Policy::Block,
        };
        let token = confirmation(s, edit.clone());
        let revision = s.config().revision;
        let next = s.apply(revision, edit, Some(token)).unwrap();
        assert_eq!(next.rules.len(), 2);
        assert!(
            next.rules
                .iter()
                .all(|r| r.app.location == moved.app.location)
        );
        assert!(next.rules.iter().any(|r| r.id == r1.id && r.selected));
        let _collision = create_rule(s, &selection.selection_id, &p2, Policy::Block);
        let revision = s.config().revision;
        let before = s.config().clone();
        let edit = Change::Rule {
            id: Some(r1.id.clone()),
            selection_ids: vec![selection.selection_id.clone()],
            proxy_id: p1,
            on_failure: Policy::Block,
        };
        assert!(matches!(
            s.apply(revision, edit, None),
            Err(Problem::InvalidInput {
                field: ModelError::DuplicateApp(_)
            })
        ));
        assert_eq!(s.config(), &before);
    }

    #[test]
    fn batch_adds_entries_for_existing_apps_and_is_atomic() {
        let dir = Temp::new("batch-append");
        let mut state = Session::open(&dir.0).unwrap();
        let s = &mut state;
        let p1 = add_proxy(s, "Office", Kind::Http, 8080, Auth::None);
        let p2 = add_proxy(s, "Backup", Kind::Socks5, 9090, Auth::None);
        let (first, second) = apps(&dir);
        let tokens = s
            .select(&[first.clone(), second.clone()])
            .unwrap()
            .into_iter()
            .map(|item| item.selection_id)
            .collect::<Vec<_>>();
        create_rule(s, &tokens[0], &p1, Policy::Block);
        let revision = s.config().revision;
        let next = s
            .apply(
                revision,
                Change::Rule {
                    id: None,
                    selection_ids: tokens.clone(),
                    proxy_id: p2.clone(),
                    on_failure: Policy::Block,
                },
                None,
            )
            .unwrap();
        assert_eq!(next.rules.len(), 3);
        let a = next
            .rules
            .iter()
            .find(|r| r.app.location == first.to_string_lossy())
            .unwrap();
        let appended = next
            .rules
            .iter()
            .find(|r| r.app.app_key == a.app.app_key && r.proxy_id == p2)
            .unwrap();
        assert!(a.selected && a.proxy_id == p1);
        assert!(!appended.selected);
        let b = next
            .rules
            .iter()
            .find(|r| r.app.location == second.to_string_lossy())
            .unwrap();
        assert!(b.selected);
        let revision = next.revision;
        let before = next.clone();
        assert!(matches!(
            s.apply(
                revision,
                Change::Rule {
                    id: None,
                    selection_ids: tokens,
                    proxy_id: p2,
                    on_failure: Policy::Block,
                },
                None,
            ),
            Err(Problem::InvalidInput {
                field: ModelError::DuplicateProxy(_)
            })
        ));
        assert_eq!(s.config(), &before);
    }

    #[test]
    fn legacy_schema_one_loads_without_writing_and_saves_as_schema_two() {
        let dir = Temp::new("legacy-config");
        let mut state = Session::open(&dir.0).unwrap();
        let s = &mut state;
        let p1 = add_proxy(s, "Office", Kind::Http, 8080, Auth::None);
        let (_, second) = apps(&dir);
        let selection = s.select(&[second]).unwrap().remove(0);
        create_rule(s, &selection.selection_id, &p1, Policy::Block);
        let config = s.config().clone();
        drop(state);
        let mut legacy = serde_json::to_value(&config).unwrap();
        legacy["schemaVersion"] = serde_json::json!(1);
        if let Some(rules) = legacy["rules"].as_array_mut() {
            for rule in rules {
                rule.as_object_mut().unwrap().remove("selected");
            }
        }
        let app = legacy["rules"][0]["app"].clone();
        legacy["shortcuts"] = serde_json::json!([{ "app": app, "label": null }]);
        let path = dir.0.join("config.json");
        let bytes = serde_json::to_vec_pretty(&legacy).unwrap();
        fs::write(&path, &bytes).unwrap();
        let mut reopened = Session::open(&dir.0).unwrap();
        assert_eq!(reopened.config().schema_version, 2);
        assert!(reopened.config().rules[0].selected);
        assert_eq!(
            view(&reopened)["shortcuts"][0]["ruleId"],
            config.rules[0].id
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let revision = reopened.config().revision;
        reopened
            .apply(
                revision,
                Change::Proxy {
                    id: None,
                    name: "Extra".into(),
                    kind: Kind::Socks5,
                    host: "localhost".into(),
                    port: 9090,
                    auth: Auth::None,
                },
                None,
            )
            .unwrap();
        let written: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(written["schemaVersion"], 2);
        assert_eq!(written["rules"][0]["selected"], true);
    }

    #[test]
    fn shortcuts_bind_individual_proxy_entries_and_cleanup_on_delete() {
        let dir = Temp::new("shortcuts-multi");
        let mut state = Session::open(&dir.0).unwrap();
        let s = &mut state;
        let p1 = add_proxy(s, "7890", Kind::Socks5, 7890, Auth::None);
        let p2 = add_proxy(s, "16789", Kind::Http, 16789, Auth::None);
        let (_, second) = apps(&dir);
        let selection = s.select(std::slice::from_ref(&second)).unwrap().remove(0);
        let key = selection.app.app_key.clone();
        let r1 = create_rule(s, &selection.selection_id, &p1, Policy::Block);
        let revision = s.config().revision;
        let saved = s
            .apply(
                revision,
                Change::AddEntry {
                    app_key: key.clone(),
                    proxy_id: p2.clone(),
                    on_failure: Policy::Block,
                },
                None,
            )
            .unwrap();
        let r2 = saved
            .rules
            .iter()
            .find(|r| r.proxy_id == p2)
            .unwrap()
            .clone();
        for id in [&r1.id, &r2.id] {
            let revision = s.config().revision;
            s.update_shortcuts(
                revision,
                ShortcutEdit::Pin {
                    rule_id: id.clone(),
                },
            )
            .unwrap();
        }
        let revision = s.config().revision;
        s.update_shortcuts(
            revision,
            ShortcutEdit::Pin {
                rule_id: r1.id.clone(),
            },
        )
        .unwrap();
        let snapshot = view(s);
        let shortcuts = snapshot["shortcuts"].as_array().unwrap();
        assert_eq!(shortcuts.len(), 2);
        assert!(
            shortcuts
                .iter()
                .any(|pin| pin["ruleId"] == r1.id.as_str() && pin["app"]["appKey"] == key.as_str())
        );
        assert!(shortcuts.iter().any(|pin| pin["ruleId"] == r2.id.as_str()));
        let revision = s.config().revision;
        s.update_shortcuts(revision, ShortcutEdit::Remove { key: r1.id.clone() })
            .unwrap();
        assert_eq!(view(s)["shortcuts"].as_array().unwrap().len(), 1);
        assert_eq!(view(s)["shortcuts"][0]["ruleId"], r2.id);
        drop(state);
        let mut reopened = Session::open(&dir.0).unwrap();
        assert_eq!(view(&reopened)["shortcuts"][0]["ruleId"], r2.id);
        let revision = reopened.config().revision;
        reopened
            .update_shortcuts(
                revision,
                ShortcutEdit::Pin {
                    rule_id: r1.id.clone(),
                },
            )
            .unwrap();
        assert_eq!(view(&reopened)["shortcuts"].as_array().unwrap().len(), 2);
        let revision = reopened.config().revision;
        reopened
            .apply(revision, Change::DeleteRule { id: r2.id.clone() }, None)
            .unwrap();
        let shortcuts = view(&reopened)["shortcuts"].as_array().unwrap().clone();
        assert_eq!(shortcuts.len(), 1);
        assert_eq!(shortcuts[0]["ruleId"], r1.id);
    }

    #[test]
    fn schema_two_without_selected_is_rejected_without_overwriting() {
        let dir = Temp::new("corrupt-selection");
        let mut state = Session::open(&dir.0).unwrap();
        let s = &mut state;
        let p1 = add_proxy(s, "Office", Kind::Http, 8080, Auth::None);
        let (_, second) = apps(&dir);
        let selection = s.select(&[second]).unwrap().remove(0);
        create_rule(s, &selection.selection_id, &p1, Policy::Block);
        let mut broken = serde_json::to_value(s.config()).unwrap();
        broken["rules"][0]
            .as_object_mut()
            .unwrap()
            .remove("selected");
        let bytes = serde_json::to_vec_pretty(&broken).unwrap();
        drop(state);
        let path = dir.0.join("config.json");
        fs::write(&path, &bytes).unwrap();
        assert!(matches!(Store::open(&dir.0), Err(Problem::Corrupt)));
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}
