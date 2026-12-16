use crate::identity::Application;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::IpAddr;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "ruleId", rename_all = "camelCase")]
pub enum Error {
    InvalidName,
    InvalidHost,
    InvalidPort,
    InvalidUsername,
    InvalidApp,
    InvalidId,
    DuplicateApp(String),
    MissingProxy,
    MissingRule,
    InUse,
    InvalidConfig,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Http,
    Socks5,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "lowercase", deny_unknown_fields)]
pub enum Auth {
    None,
    Password { username: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Proxy {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub host: String,
    pub port: u16,
    pub auth: Auth,
}

pub(crate) fn valid_host(host: &str) -> bool {
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    !name.is_empty()
        && name.len() <= 253
        && !name.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

impl Proxy {
    pub fn validate(&self) -> Result<(), Error> {
        if self.id.is_empty() {
            return Err(Error::InvalidId);
        }
        if self.name.trim().is_empty() || self.name.chars().any(char::is_control) {
            return Err(Error::InvalidName);
        }
        if !valid_host(&self.host) {
            return Err(Error::InvalidHost);
        }
        if self.port == 0 {
            return Err(Error::InvalidPort);
        }
        if let Auth::Password { username } = &self.auth
            && (username.trim().is_empty() || username.chars().any(char::is_control))
        {
            return Err(Error::InvalidUsername);
        }
        Ok(())
    }

    pub fn same_binding(&self, other: &Self) -> bool {
        self.id == other.id
            && self.kind == other.kind
            && self.host == other.host
            && self.port == other.port
            && self.auth == other.auth
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    #[default]
    Block,
    Restore,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub app: Application,
    pub proxy_id: String,
    #[serde(default)]
    pub on_failure: Policy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub schema_version: u32,
    pub revision: u64,
    pub proxies: Vec<Proxy>,
    pub rules: Vec<Rule>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: 1,
            revision: 0,
            proxies: vec![],
            rules: vec![],
        }
    }
}

impl Config {
    pub fn validate(&self) -> Result<(), Error> {
        if self.schema_version != 1 || self.revision > 9_007_199_254_740_991 {
            return Err(Error::InvalidConfig);
        }
        let mut ids = HashSet::new();
        for p in &self.proxies {
            p.validate()?;
            if !ids.insert(&p.id) {
                return Err(Error::InvalidId);
            }
        }
        let mut rules = HashSet::new();
        let mut apps = HashSet::new();
        for r in &self.rules {
            if !ids.contains(&r.proxy_id) {
                return Err(Error::MissingProxy);
            }
            if r.id.is_empty() || !rules.insert(&r.id) {
                return Err(Error::InvalidId);
            }
            r.app.validate()?;
            if !apps.insert(&r.app.app_key) {
                return Err(Error::DuplicateApp(r.id.clone()));
            }
        }
        Ok(())
    }

    pub fn put_proxy(&mut self, mut proxy: Proxy) -> Result<(), Error> {
        proxy.name = proxy.name.trim().into();
        proxy.host = proxy.host.trim().into();
        proxy.validate()?;
        if let Some(p) = self.proxies.iter_mut().find(|p| p.id == proxy.id) {
            *p = proxy
        } else {
            self.proxies.push(proxy)
        }
        Ok(())
    }

    pub fn put_rule(&mut self, rule: Rule) -> Result<(), Error> {
        if rule.id.is_empty() {
            return Err(Error::InvalidId);
        }
        rule.app.validate()?;
        if !self.proxies.iter().any(|p| p.id == rule.proxy_id) {
            return Err(Error::MissingProxy);
        }
        if let Some(r) = self
            .rules
            .iter()
            .find(|r| r.id != rule.id && r.app.app_key == rule.app.app_key)
        {
            return Err(Error::DuplicateApp(r.id.clone()));
        }
        if let Some(r) = self.rules.iter_mut().find(|r| r.id == rule.id) {
            *r = rule
        } else {
            self.rules.push(rule)
        }
        Ok(())
    }

    pub fn remove_proxy(&mut self, id: &str) -> Result<(), Error> {
        if self.rules.iter().any(|r| r.proxy_id == id) {
            return Err(Error::InUse);
        }
        let pos = self
            .proxies
            .iter()
            .position(|p| p.id == id)
            .ok_or(Error::MissingProxy)?;
        self.proxies.remove(pos);
        Ok(())
    }

    pub fn remove_rule(&mut self, id: &str) -> Result<(), Error> {
        let pos = self
            .rules
            .iter()
            .position(|r| r.id == id)
            .ok_or(Error::MissingRule)?;
        self.rules.remove(pos);
        Ok(())
    }
}
