//! Compare lookup and the pre-commit impact calculation without platform effects.
use proxy_core::{
    changes::Impact,
    identity::{Application, Instance, Parent, Process},
    matching::{Active, Route},
    model::{Auth, Config, Kind, Policy, Proxy, Rule},
};
use std::{hint::black_box, time::Instant};

fn measure(mut f: impl FnMut(), repeats: u32) -> (u128, u128) {
    let mut times = Vec::with_capacity(101);
    for _ in 0..101 {
        let start = Instant::now();
        for _ in 0..repeats {
            f()
        }
        times.push(start.elapsed().as_nanos() / u128::from(repeats));
    }
    times.sort_unstable();
    (times[50], times[95])
}

fn main() {
    // Select one size when profiling peak memory in a fresh process.
    let size = std::env::args()
        .nth(1)
        .map(|value| value.parse::<u32>().expect("expected 1, 100 or 1000"));
    let sizes = [1, 100, 1000];
    assert!(
        size.is_none_or(|n| sizes.contains(&n)),
        "expected 1, 100 or 1000"
    );
    for count in sizes {
        if size.is_some_and(|n| n != count) {
            continue;
        }
        let mut before = Config::default();
        before.proxies.push(Proxy {
            id: "a".into(),
            name: "test".into(),
            kind: Kind::Http,
            host: "localhost".into(),
            port: 8080,
            auth: Auth::None,
        });
        let root = std::env::current_dir().unwrap();
        let mut processes = Vec::new();
        for i in 1..=count {
            let app = Application::from_path(&root.join(format!("app-{i}.exe"))).unwrap();
            processes.push(Process::new(
                Instance {
                    user: "fixture".into(),
                    boot: 1,
                    pid: i,
                    birth: 1,
                },
                app.app_key.clone(),
                Parent::Root,
            ));
            before.rules.push(Rule {
                id: i.to_string(),
                app,
                proxy_id: "a".into(),
                on_failure: Policy::Block,
                selected: true,
            });
        }
        let mut after = before.clone();
        after.rules.last_mut().unwrap().on_failure = Policy::Restore;
        let mut active = Active::default();
        let ids: Vec<_> = before
            .rules
            .iter()
            .map(|rule| {
                active.insert(rule);
                rule.id.as_str()
            })
            .collect();
        let target = processes.last().unwrap();
        assert!(matches!(active.resolve(target), Route::Own(_)));
        let (p50, p95) = measure(
            || {
                black_box(active.resolve(black_box(target)));
            },
            1000,
        );
        let impact = || Impact::between(&before, &after, &ids, &ids, &processes);
        assert_eq!(impact().instances.len(), 1);
        let (mid, high) = measure(
            || {
                black_box(impact());
            },
            1,
        );
        println!("rules={count} lookup_ns={p50}/{p95} impact_ns={mid}/{high}");
    }
}
