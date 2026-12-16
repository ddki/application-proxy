use crate::session::{Change, Session};
use crate::storage::{Problem, Store};
use proxy_core::model::{Auth, Kind, Policy};
use std::{fs, path::PathBuf};

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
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
        "{\"schemaVersion\":2,\"revision\":0,\"rules\":[],\"proxies\":[]}",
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
            field: proxy_core::model::Error::DuplicateApp(_)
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
    let after = Session::open(&dir.0).unwrap();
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
    let create = Change::Rule {
        id: None,
        selection_ids: choices.into_iter().map(|s| s.selection_id).collect(),
        proxy_id: saved.proxies[0].id.clone(),
        on_failure: Policy::Block,
    };
    assert!(matches!(
        state.apply(1, create, None),
        Err(Problem::InvalidSelection)
    ));
    drop(state);
    assert_eq!(Session::open(&dir.0).unwrap().config(), &saved);
}
