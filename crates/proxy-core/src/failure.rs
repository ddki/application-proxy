use crate::model::Policy;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Failure {
    Connect,
    Unsupported,
    Login,
    Target,
    Sent,
    NoReply,
    Unauthorized,
    Lost,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Block,
    RestoreOnce,
    KeepResult,
    Unavailable,
}

/// RestoreOnce only applies before any application data has been forwarded.
pub fn decide(policy: Policy, failure: Failure) -> Action {
    match failure {
        Failure::Unauthorized | Failure::Lost => Action::Unavailable,
        Failure::Target | Failure::Sent | Failure::NoReply => Action::KeepResult,
        Failure::Connect | Failure::Unsupported | Failure::Login => match policy {
            Policy::Block => Action::Block,
            Policy::Restore => Action::RestoreOnce,
        },
    }
}
