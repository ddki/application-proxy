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
        selected: true,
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
    assert_eq!(cfg.put_rule(same), Err(Error::DuplicateProxy("a".into())));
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

#[test]
fn schema_one_upgrades_each_app_rule_to_selected() {
    let mut a = rule("old-a");
    a.selected = false;
    let mut b = rule("old-b");
    b.selected = false;
    let old = Config {
        schema_version: 1,
        revision: 4,
        proxies: vec![server("localhost")],
        rules: vec![a, b],
    };
    let upgraded = old.upgrade();
    assert_eq!(upgraded.schema_version, 2);
    assert_eq!(upgraded.revision, 4);
    assert!(upgraded.rules.iter().all(|rule| rule.selected));
    upgraded.validate().unwrap();
}

#[test]
fn multiple_proxy_entries_keep_one_selected_and_reject_duplicates() {
    let mut cfg = Config::default();
    cfg.put_proxy(server("localhost")).unwrap();
    let mut second = server("localhost");
    second.id = "p2".into();
    second.port = 1080;
    second.kind = Kind::Socks5;
    cfg.put_proxy(second).unwrap();
    let entry = |id: &str, proxy: &str| {
        let mut r = rule("A");
        r.id = id.into();
        r.proxy_id = proxy.into();
        r.selected = false;
        r
    };
    let a = entry("a", "p1");
    let app = a.app.clone();
    cfg.put_rule(a).unwrap();
    assert!(cfg.rules[0].selected);
    assert_eq!(cfg.selected_rule(&app.app_key).unwrap().id, "a");
    cfg.put_rule(entry("a2", "p1")).unwrap_err();
    assert!(matches!(
        cfg.put_rule(entry("dup", "p1")),
        Err(Error::DuplicateProxy(id)) if id == "a"
    ));
    cfg.put_rule(entry("b", "p2")).unwrap();
    assert!(!cfg.rules[1].selected);
    assert_eq!(cfg.rules.len(), 2);
    cfg.validate().unwrap();
    cfg.select_rule("b").unwrap();
    cfg.select_rule("b").unwrap();
    assert!(!cfg.rules[0].selected && cfg.rules[1].selected);
    assert_eq!(cfg.select_rule("missing"), Err(Error::MissingRule));
    cfg.validate().unwrap();
    cfg.remove_rule("b").unwrap();
    assert!(cfg.rules[0].selected);
    cfg.validate().unwrap();
    cfg.remove_rule("a").unwrap();
    assert!(cfg.rules.is_empty());
    cfg.validate().unwrap();
}

#[test]
fn invalid_selection_states_fail_validation() {
    let mut cfg = Config::default();
    cfg.put_proxy(server("localhost")).unwrap();
    let first = rule("A");
    let app = first.app.clone();
    let mut second = first.clone();
    second.id = "second".into();
    second.proxy_id = "other".into();
    let mut proxy = server("localhost");
    proxy.id = "other".into();
    cfg.put_proxy(proxy).unwrap();
    cfg.rules = vec![first, second];
    assert_eq!(cfg.validate(), Err(Error::InvalidConfig));
    cfg.rules[0].selected = true;
    cfg.rules[1].selected = true;
    assert_eq!(cfg.validate(), Err(Error::InvalidConfig));
    cfg.rules[0].selected = false;
    cfg.rules[1].selected = false;
    assert_eq!(cfg.validate(), Err(Error::InvalidConfig));
    cfg.rules[0].selected = true;
    cfg.rules[1].selected = false;
    cfg.rules[1].proxy_id = "p1".into();
    assert!(matches!(
        cfg.validate(),
        Err(Error::DuplicateProxy(id)) if id == "A"
    ));
    assert_eq!(cfg.rules[0].app.app_key, app.app_key);
}

#[test]
fn relocating_an_app_updates_every_entry_and_rejects_collisions() {
    let mut cfg = Config::default();
    cfg.put_proxy(server("localhost")).unwrap();
    let mut second = server("localhost");
    second.id = "p2".into();
    cfg.put_proxy(second).unwrap();
    let first = rule("A");
    let app_key = first.app.app_key.clone();
    let mut second_entry = first.clone();
    second_entry.id = "second".into();
    second_entry.proxy_id = "p2".into();
    second_entry.selected = false;
    cfg.put_rule(first).unwrap();
    cfg.put_rule(second_entry).unwrap();
    cfg.select_rule("second").unwrap();
    let target = Application::from_path(&std::env::current_dir().unwrap().join("moved/B")).unwrap();
    cfg.relocate_app(&app_key, target.clone()).unwrap();
    assert_eq!(cfg.rules.len(), 2);
    assert!(cfg.rules.iter().all(|rule| rule.app == target));
    assert!(cfg.rules.iter().any(|rule| rule.id == "A"));
    assert!(
        cfg.rules
            .iter()
            .any(|rule| rule.id == "second" && rule.selected)
    );
    cfg.validate().unwrap();
    let other = rule("other/C");
    cfg.put_rule(other).unwrap();
    let occupied = cfg
        .rules
        .iter()
        .find(|rule| rule.id != "second" && rule.id != "A")
        .unwrap()
        .app
        .clone();
    assert!(matches!(
        cfg.relocate_app(&target.app_key, occupied),
        Err(Error::DuplicateApp(_))
    ));
}
