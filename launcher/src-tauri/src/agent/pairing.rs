//! An invitation only admits a name into the approval queue. Credentials
//! are minted after a native user decision. Neither code is an API key.
use super::*;
use navigator_core::{id, library::private_text};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    time::{Duration, Instant},
};

const WINDOW: Duration = Duration::from_secs(600);
const STORAGE: &str = "无法读写本机 Agent 授权记录，请检查应用数据目录权限。";

pub(super) fn valid_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(super) fn directory(dir: &Path) -> Result<(), String> {
    if !dir.is_absolute() {
        return Err(STORAGE.into());
    }
    fs::create_dir_all(dir).map_err(|_| STORAGE)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|_| STORAGE)?;
    }
    Ok(())
}
fn path(dir: &Path, profile: &str) -> Result<PathBuf, String> {
    if !valid_id(profile) {
        return Err("无效的连接编号。".into());
    }
    Ok(dir.join(format!("profile-{profile}.key")))
}
pub(super) fn credential(dir: &Path, profile: &str) -> Result<String, String> {
    let key = fs::read_to_string(path(dir, profile)?).unwrap_or_default();
    Ok(key)
}

struct Invitation {
    id: String,
    expires: Instant,
}
struct Applicant {
    profile: String,
    name: String,
    code: String,
    expires: Instant,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Grant {
    pub profile: String,
    name: String,
    digest: [u8; 32],
    pub replace: bool,
    approved: String,
}
impl Grant {
    fn public(&self) -> V {
        json!({"profile":self.profile,"name":self.name,"replace":self.replace,"approved":self.approved})
    }
}

#[derive(Default)]
pub(super) struct Registry {
    invitation: Option<Invitation>,
    pending: Vec<Applicant>,
    grants: Vec<Grant>,
}
impl Registry {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let grants: Vec<Grant> = match fs::read(dir.join("grants.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| STORAGE)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(_) => return Err(STORAGE.into()),
        };
        if grants.iter().any(|g| !valid_id(&g.profile)) {
            return Err(STORAGE.into());
        }
        Ok(Self {
            grants,
            ..Default::default()
        })
    }
    fn save(dir: &Path, grants: &[Grant]) -> Result<(), String> {
        private_text(
            &dir.join("grants.json"),
            &serde_json::to_string(&grants).map_err(|_| STORAGE)?,
        )
        .map_err(|_| STORAGE.into())
    }
    pub fn needed(&mut self) -> bool {
        self.prune();
        self.invitation.is_some() || !self.pending.is_empty() || !self.grants.is_empty()
    }
    fn prune(&mut self) {
        let now = Instant::now();
        self.pending.retain(|a| a.expires > now);
        if self.invitation.as_ref().is_some_and(|a| a.expires <= now) {
            self.invitation = None
        }
    }
    pub fn panel(&mut self) -> V {
        self.prune();
        let now = Instant::now();
        let pending:Vec<_>=self.pending.iter().map(|a|json!({
            "profile":a.profile,"name":a.name,"code":a.code,"seconds":a.expires.saturating_duration_since(now).as_secs()
        })).collect();
        json!({"pending":pending,"paired":self.grants.iter().map(Grant::public).collect::<Vec<_>>(),
            "inviteSeconds":self.invitation.as_ref().map_or(0,|i|i.expires.saturating_duration_since(now).as_secs())})
    }
    pub fn invite(&mut self) -> Result<String, String> {
        self.prune();
        if self.pending.len() >= 8 {
            return Err("请先处理待批准的连接。".into());
        }
        let nonce = id();
        self.invitation = Some(Invitation {
            id: nonce.clone(),
            expires: Instant::now() + WINDOW,
        });
        Ok(nonce)
    }
    pub fn apply(&mut self, nonce: &str, raw: &str) -> Result<V, String> {
        self.prune();
        let name = raw.trim();
        if name.is_empty() || name.chars().count()>48 || raw.chars().any(|c|c.is_control()||
            matches!(c,'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{feff}')) {
            return Err("请使用 1 至 48 个字符的可见名称。".into());
        }
        if !self.invitation.as_ref().is_some_and(|a| a.id == nonce) {
            return Err("邀请已失效或使用过，请在启动器重新复制邀请。".into());
        }
        self.invitation = None;
        let a = Applicant {
            profile: id(),
            name: name.into(),
            expires: Instant::now() + WINDOW,
            code: id()[..6].to_ascii_uppercase(),
        };
        let result = json!({"status":"pending","profile":a.profile,"name":a.name,"code":a.code});
        self.pending.push(a);
        Ok(result)
    }
    pub fn decide(
        &mut self,
        dir: &Path,
        profile: &str,
        approve: bool,
        replace: bool,
    ) -> Result<(), String> {
        self.prune();
        let index = self
            .pending
            .iter()
            .position(|a| a.profile == profile)
            .ok_or("申请已失效。")?;
        if approve {
            let a = &self.pending[index];
            let key = id() + &id();
            let mut next = self.grants.clone();
            next.push(Grant {
                profile: a.profile.clone(),
                name: a.name.clone(),
                replace,
                digest: Sha256::digest(&key).into(),
                approved: navigator_core::now(),
            });
            let target = path(dir, profile)?;
            private_text(&target, &key).map_err(|_| STORAGE)?;
            if let Err(error) = Self::save(dir, &next) {
                let _ = fs::remove_file(target);
                return Err(error);
            }
            self.grants = next;
        }
        self.pending.remove(index);
        Ok(())
    }
    pub fn revoke(&mut self, dir: &Path, profile: &str) -> Result<(), String> {
        let target = path(dir, profile)?;
        let mut next = self.grants.clone();
        next.retain(|g| g.profile != profile);
        if next.len() == self.grants.len() {
            return Err("此连接已撤销。".into());
        }
        Self::save(dir, &next)?;
        self.grants = next;
        // A stale private file is inert once the grant is gone.
        let _ = fs::remove_file(target);
        Ok(())
    }
    pub fn access(&mut self, profile: &str, key: &str) -> Result<Grant, String> {
        self.prune();
        if self.pending.iter().any(|a| a.profile == profile) {
            return Err("请在课程导航启动器核对名称和核对码，等待用户批准。".into());
        }
        self.grants
            .iter()
            .find(|g| {
                g.profile == profile
                    && key.len() == 64
                    && g.digest == <[u8; 32]>::from(Sha256::digest(key))
            })
            .cloned()
            .ok_or_else(|| "连接无效、已拒绝、已过期或已撤销。请重新配对。".into())
    }
    pub fn status(&mut self, profile: &str, key: &str) -> Result<V, String> {
        self.prune();
        if let Some(a) = self.pending.iter().find(|a| a.profile == profile) {
            return Ok(json!({"status":"pending","name":a.name,"code":a.code}));
        }
        let g = self.access(profile, key)?;
        Ok(json!({"status":"approved","name":g.name,"replace_existing":g.replace}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grants_are_local_one_shot_and_revocable() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let mut reg = Registry::load(dir).unwrap();
        let nonce = reg.invite().unwrap();
        assert!(reg.apply(&nonce, "name\nanother").is_err());
        let a = reg.apply(&nonce, "Test Agent").unwrap();
        let profile = string(&a["profile"]);
        assert!(reg.apply(&nonce, "Replay").is_err());
        assert!(reg.access(profile, "").is_err());
        assert!(!path(dir, profile).unwrap().exists());
        assert!(path(dir, "../x").is_err());
        reg.decide(dir, profile, true, false).unwrap();
        let token = credential(dir, profile).unwrap();
        let mut reg = Registry::load(dir).unwrap();
        assert!(reg.access(profile, "").is_err());
        assert!(!reg.access(profile, &token).unwrap().replace);
        assert!(!reg.panel().to_string().contains(&token));
        reg.revoke(dir, profile).unwrap();
        assert!(Registry::load(dir)
            .unwrap()
            .access(profile, &token)
            .is_err());
        assert!(credential(dir, profile).unwrap().is_empty());
    }
    #[test]
    fn pending_expires_or_can_be_refused() {
        let temp = tempfile::tempdir().unwrap();
        let mut reg = Registry::default();
        let nonce = reg.invite().unwrap();
        reg.invitation.as_mut().unwrap().expires = Instant::now();
        assert!(reg.apply(&nonce, "Late").is_err());
        for expired in [false, true] {
            let nonce = reg.invite().unwrap();
            let a = reg.apply(&nonce, "Local").unwrap();
            let profile = string(&a["profile"]);
            if expired {
                reg.pending[0].expires = Instant::now()
            }
            assert_eq!(
                reg.decide(temp.path(), profile, false, true).is_err(),
                expired
            );
            assert!(!reg.needed());
            assert!(reg.status(profile, "").is_err());
        }
    }
}
