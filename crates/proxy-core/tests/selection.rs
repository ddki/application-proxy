use proxy_core::failure::*;
use proxy_core::identity::*;
use proxy_core::matching::*;
use proxy_core::model::*;
use proxy_core::outcome::*;

fn server(host: &str) -> Proxy {
    Proxy {
        id: "p1".into(),
        name: "Work".into(),
        kind: Kind::Http,
        host: host.into(),
        port: 8080,
        auth: Auth::None,
    }
}

fn rule(name: &str) -> Rule {
    let path = std::env::current_dir().unwrap().join(name);
    Rule {
        id: name.into(),
        app: Application::from_path(&path).unwrap(),
        proxy_id: "p1".into(),
        on_failure: Policy::Block,
    }
}

#[test]
fn addresses_and_credentials_are_checked_before_commit() {
    for host in [
        "localhost",
        "example.test",
        "127.0.0.1",
        "::1",
        "2001:db8::1",
    ] {
        assert!(server(host).validate().is_ok(), "{host}");
    }
    for host in [
        "",
        "https://a",
        "a/b",
        "a:42",
        "a@b",
        "-a",
        "a..b",
        "300.1.1.1",
        "a b",
    ] {
        assert_eq!(server(host).validate(), Err(Error::InvalidHost), "{host}");
    }
    let mut proxy = server("localhost");
    proxy.port = 0;
    assert_eq!(proxy.validate(), Err(Error::InvalidPort));
    proxy.port = 65535;
    proxy.auth = Auth::Password {
        username: " ".into(),
    };
    assert_eq!(proxy.validate(), Err(Error::InvalidUsername));
    proxy.auth = Auth::None;
    proxy.name = "   ".into();
    assert_eq!(proxy.validate(), Err(Error::InvalidName));
}

#[test]
fn rules_require_unique_locations_and_existing_proxies() {
    let mut cfg = Config::default();
    assert_eq!(cfg.put_rule(rule("a")), Err(Error::MissingProxy));
    cfg.put_proxy(server("localhost")).unwrap();
    cfg.put_rule(rule("a")).unwrap();
    let mut same = rule("a");
    same.id = "b".into();
    assert_eq!(cfg.put_rule(same), Err(Error::DuplicateApp("a".into())));
    cfg.put_rule(rule("dir/a")).unwrap();
    assert_eq!(cfg.remove_proxy("p1"), Err(Error::InUse));
    assert_eq!(cfg.rules.len(), 2);
    cfg.validate().unwrap();
}

fn key(pid: u32, birth: u64) -> Instance {
    Instance {
        user: "one".into(),
        boot: 1,
        pid,
        birth,
    }
}

#[test]
fn independent_child_override_survives_parent_exit_and_pid_reuse() {
    let (a, d, e) = (rule("A"), rule("D"), rule("E"));
    let root = Process::new(key(10, 1), a.app.app_key.clone(), Parent::Root);
    let child = Process::new(key(11, 2), d.app.app_key.clone(), Parent::Known(&root));
    let leaf = Process::new(key(12, 3), e.app.app_key.clone(), Parent::Known(&child));
    drop(root);
    let other = Process::new(key(10, 4), d.app.app_key.clone(), Parent::Root);
    let mut active = Active::default();
    active.insert(&a);
    assert_eq!(active.resolve(&leaf), Route::Inherited(&a));
    assert_eq!(active.resolve(&other), Route::Original);
    active.insert(&d);
    assert_eq!(active.resolve(&leaf), Route::Inherited(&d));
    assert_eq!(active.resolve(&child), Route::Own(&d));
    active.remove(&d);
    assert_eq!(active.resolve(&leaf), Route::Inherited(&a));
}

#[test]
fn unknown_and_other_user_are_never_guessed() {
    let a = rule("A");
    let mut active = Active::default();
    active.insert(&a);
    let root = Process::new(key(7, 1), a.app.app_key.clone(), Parent::Root);
    let mut k = key(8, 2);
    k.user = "two".into();
    let app = rule("D").app;
    let other = Process::new(k, app.app_key.clone(), Parent::Known(&root));
    assert_eq!(active.resolve(&other), Route::Original);
    let lost = Process::new(key(9, 2), app.app_key, Parent::Unknown);
    assert_eq!(active.resolve(&lost), Route::Unknown);
}

#[test]
fn no_replay_and_no_fallback_for_platform_errors() {
    for policy in [Policy::Restore, Policy::Block] {
        for error in [Failure::Target, Failure::Sent, Failure::NoReply] {
            assert_eq!(decide(policy, error), Action::KeepResult);
        }
        for error in [Failure::Unauthorized, Failure::Lost] {
            assert_eq!(decide(policy, error), Action::Unavailable);
        }
    }
    for error in [Failure::Login, Failure::Unsupported, Failure::Connect] {
        assert_eq!(decide(Policy::Restore, error), Action::RestoreOnce);
        assert_eq!(decide(Policy::Block, error), Action::Block);
    }
}

#[test]
fn outcomes_are_independent_by_instance_kind_and_generation() {
    let mut latest = Outcomes::new(5);
    let mut item = Observation {
        generation: 5,
        sequence: 1,
        instance: key(1, 1),
        rule_id: "a".into(),
        category: Category::Dns,
        result: ResultKind::Blocked(Failure::Unsupported),
    };
    assert!(latest.record(item.clone()));
    item.category = Category::Tcp;
    item.result = ResultKind::Proxied;
    assert!(latest.record(item.clone()));
    item.category = Category::Dns;
    assert!(!latest.record(item.clone()));
    item.sequence = 2;
    item.generation = 4;
    assert!(!latest.record(item.clone()));
    assert_eq!(
        latest.get(&key(1, 1), "a", Category::Dns),
        Some(ResultKind::Blocked(Failure::Unsupported))
    );
    item.generation = 5;
    item.instance = key(1, 2);
    assert!(latest.record(item));
    latest.retire(&key(1, 1));
    assert_eq!(latest.get(&key(1, 1), "a", Category::Dns), None);
    assert_eq!(
        latest.get(&key(1, 2), "a", Category::Dns),
        Some(ResultKind::Proxied)
    );
}
