use proxy_core::identity::*;
use proxy_core::model::*;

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

fn key(pid: u32, birth: u64) -> Instance {
    Instance {
        user: "one".into(),
        boot: 1,
        pid,
        birth,
    }
}

#[test]
fn impact_includes_helpers_but_excludes_unrelated_instances() {
    use proxy_core::changes::Impact;
    let a = rule("A");
    let b = rule("B");
    let p = server("office.test");
    let before = Config {
        proxies: vec![p.clone()],
        rules: vec![a.clone(), b.clone()],
        ..Config::default()
    };
    let mut after = before.clone();
    after.proxies[0].host = "new.test".into();
    let root = Process::new(key(1, 1), a.app.app_key.clone(), Parent::Root);
    let child = Process::new(key(2, 2), "D".into(), Parent::Known(&root));
    let other = Process::new(key(3, 3), "D".into(), Parent::Root);
    let enabled = ["A", "B"];
    let instances = [root, child, other];
    let changes = Impact::between(&before, &after, &enabled, &enabled, &instances);
    assert_eq!(changes.locations.len(), 2);
    assert_eq!(changes.instances, vec![key(1, 1), key(2, 2)]);
    assert_eq!(changes.unbind, vec!["p1"]);
    let disabled = Impact::between(&before, &before, &enabled, &["B"], &instances);
    assert_eq!(disabled.instances, changes.instances);
    assert!(disabled.unbind.is_empty());
    let mut moved = after.clone();
    moved.proxies[0].host = p.host;
    moved.proxies[0].name = "Personal".into();
    assert!(
        Impact::between(&before, &moved, &enabled, &enabled, &instances)
            .unbind
            .is_empty()
    );
}
