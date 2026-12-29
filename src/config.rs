use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Profile {
    pub name: String,
    pub email: String,
    pub login: String,
    pub host: String,
}
impl Profile {
    pub fn valid(&self) -> bool {
        redgit::identity::validate(&self.name, &self.email, &self.host, &self.login).is_ok()
    }
    pub fn env(&self) -> Vec<(String, String)> {
        if !self.valid() {
            return vec![];
        }
        let mut n: usize = env::var("GIT_CONFIG_COUNT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut out = vec![];
        let mut add = |k: String, v: &str| {
            out.push((format!("GIT_CONFIG_KEY_{n}"), k));
            out.push((format!("GIT_CONFIG_VALUE_{n}"), v.to_owned()));
            n += 1
        };
        add("user.name".into(), &self.name);
        add("user.email".into(), &self.email);
        if !self.login.is_empty() {
            add(
                format!("credential.https://{}.username", self.host),
                &self.login,
            );
        }
        out.push(("GIT_CONFIG_COUNT".into(), n.to_string()));
        out
    }
}
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default, rename_all = "PascalCase")]
pub struct Workspace {
    pub name: String,
    pub repositories: Vec<PathBuf>,
    pub active_idx: usize,
    pub is_active: bool,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub workspaces: Vec<Workspace>,
    pub recent: Vec<PathBuf>,
    pub pinned: Vec<PathBuf>,
    pub scan_roots: Vec<PathBuf>,
    pub accounts: Vec<Profile>,
    pub hidden: BTreeMap<PathBuf, BTreeSet<String>>,
    pub dark: bool,
    pub system: bool,
    pub motion: bool,
    pub split: bool,
    pub compact: bool,
    pub right: bool,
    pub sidebar: f32,
    pub manager_width: f32,
    pub history: f32,
    pub file_width: f32,
    pub commit_h: f32,
    pub stage_ratio: f32,
    pub detail_width: f32,
    pub limit: usize,
    pub tree: bool,
    pub restore: bool,
    pub keep_repo_view: bool,
    pub watch: bool,
    pub fetch_minutes: u64,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            workspaces: vec![Workspace {
                name: "Default".into(),
                is_active: true,
                ..Default::default()
            }],
            accounts: vec![],
            hidden: Default::default(),
            recent: vec![],
            pinned: vec![],
            scan_roots: vec![],
            dark: false,
            system: false,
            motion: true,
            split: false,
            compact: false,
            right: false,
            sidebar: 246.,
            manager_width: 320.,
            history: 0.546,
            file_width: 310.,
            commit_h: 164.,
            stage_ratio: 0.52,
            detail_width: 255.,
            limit: 20000,
            tree: true,
            restore: true,
            keep_repo_view: true,
            watch: true,
            fetch_minutes: 5,
        }
    }
}
fn dir() -> PathBuf {
    if let Some(d) = env::var_os("REDGIT_DATA") {
        return d.into();
    }
    if let Some(p) = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("data")))
        .filter(|p| p.is_dir())
    {
        return p;
    }
    env::var_os("APPDATA")
        .or_else(|| env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
        .unwrap_or_else(env::temp_dir)
        .join("gitVu")
}
fn json(path: PathBuf) -> Option<serde_json::Value> {
    let data = fs::read_to_string(path).ok()?;
    serde_json::from_str(data.trim_start_matches('\u{feff}')).ok()
}
impl Config {
    pub fn load() -> Self {
        if let Some(v) = json(dir().join("redgit-rust.json"))
            && let Ok(c) = serde_json::from_value::<Self>(v)
            && !c.workspaces.is_empty()
        {
            return c;
        }
        json(dir().join("preference.json"))
            .as_ref()
            .map(Self::from_legacy)
            .unwrap_or_default()
    }

    fn from_legacy(v: &serde_json::Value) -> Self {
        let mut c = Self::default();
        if let Ok(w) = serde_json::from_value::<Vec<Workspace>>(v["Workspaces"].clone())
            && !w.is_empty()
        {
            let active = w.iter().position(|ws| ws.is_active).unwrap_or(0);
            c.restore = v["Workspaces"][active]["RestoreOnStartup"]
                .as_bool()
                .unwrap_or(c.restore);
            c.workspaces = w
        }
        c.accounts = serde_json::from_value(v["Accounts"].clone()).unwrap_or_default();
        c.accounts.retain(Profile::valid);
        c.split = v["UseSideBySideDiff"].as_bool().unwrap_or_default();
        c.motion = !v["ReduceMotion"].as_bool().unwrap_or_default();
        c.compact = v["CompactSidebar"].as_bool().unwrap_or(c.compact);
        c.right = v["UseTwoColumnsLayoutInHistories"]
            .as_bool()
            .unwrap_or(c.right);
        if let Some(limit) = v["MaxHistoryCommits"].as_u64() {
            c.limit = limit.clamp(100, 100_000) as usize;
        }
        if let Some(mode) = v["ChangeViewMode"].as_u64() {
            c.tree = mode == 2;
        }
        if let Some(theme) = v["Theme"].as_str() {
            c.dark = theme.eq_ignore_ascii_case("dark");
            c.system = !c.dark && !theme.eq_ignore_ascii_case("light");
        }
        // Legacy config serialized pixel lengths as numbers and proportional
        // GridLength values as strings such as "55*".
        let layout = &v["Layout"];
        let length = |key: &str| {
            let x = &layout[key];
            x.as_f64()
                .or_else(|| x.as_str()?.strip_suffix('*')?.parse().ok())
                .filter(|n| n.is_finite() && *n > 0. && *n < 1_000_000.)
                .map(|n| n as f32)
        };
        let ratio = |a: &str, b: &str| {
            let a = length(a)?;
            Some(a / (a + length(b)?))
        };
        c.sidebar = length("RepositorySidebarWidth").unwrap_or(c.sidebar);
        c.file_width = length("WorkingCopyLeftWidth").unwrap_or(c.file_width);
        c.detail_width = length("CommitDetailChangesLeftWidth").unwrap_or(c.detail_width);
        c.commit_h = length("CommitEditorHeight").unwrap_or(c.commit_h);
        c.stage_ratio = ratio("UnstagedHeight", "StagedHeight")
            .unwrap_or(c.stage_ratio)
            .clamp(0.2, 0.8);
        c.history = if c.right {
            ratio("HistoryLeft", "HistoryRight")
        } else {
            ratio("HistoryTop", "HistoryBottom")
        }
        .unwrap_or(c.history)
        .clamp(0.26, 0.77);
        fn nodes(v: &serde_json::Value, r: &mut Vec<PathBuf>) {
            if let Some(nodes_list) = v.as_array() {
                for node in nodes_list {
                    if let Some(p) = node["Id"].as_str()
                        && Path::new(p).is_absolute()
                    {
                        r.push(p.into())
                    }
                    nodes(&node["SubNodes"], r)
                }
            }
        }
        nodes(&v["RepositoryNodes"], &mut c.recent);
        c
    }
    pub fn save(&self) -> std::io::Result<()> {
        let d = dir();
        fs::create_dir_all(&d)?;
        let tmp = d.join(format!("redgit-rust.{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, d.join("redgit-rust.json"))
    }
    pub fn remember(&mut self, p: &Path) {
        self.recent.retain(|r| r != p);
        self.recent.insert(0, p.to_owned());
        self.recent.truncate(512);
    }
    pub fn import_fork(&mut self) -> Result<usize, String> {
        let dir = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA not found")?);
        let text = fs::read_to_string(dir.join("ForkData/repositories.toml"))
            .map_err(|e| format!("Cannot read Fork repositories.toml · {e}"))?;
        let mut in_repo = false;
        let mut added = 0;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                in_repo = line == "[[repository]]"
            }
            if in_repo
                && let Some((k, v)) = line.split_once('=')
                && k.trim() == "path"
            {
                let v = v.trim();
                let path =
                    if let Some(raw) = v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                        PathBuf::from(raw)
                    } else if let Ok(p) = serde_json::from_str::<PathBuf>(v) {
                        p
                    } else {
                        continue;
                    };
                if path.is_absolute()
                    && !path.to_string_lossy().starts_with(['\\', '/'])
                    && path.join(".git").exists()
                    && !self.recent.contains(&path)
                {
                    self.remember(&path);
                    added += 1
                }
            }
        }
        Ok(added)
    }
}
pub fn git_dir(repo: &Path) -> PathBuf {
    let d = repo.join(".git");
    if d.is_file()
        && let Ok(t) = fs::read_to_string(&d)
        && let Some(p) = t.strip_prefix("gitdir: ")
    {
        let d = repo.join(p.trim());
        return d.canonicalize().unwrap_or(d);
    }
    d
}
pub fn legacy_hidden(dir: &Path) -> BTreeSet<String> {
    json(dir.join("gitvu.uistates"))
        .and_then(|v| serde_json::from_value(v["HiddenChangePaths"].clone()).ok())
        .unwrap_or_default()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_legacy_settings_and_relative_panel_lengths() {
        let old = serde_json::json!({
            "Theme":"Default","CompactSidebar":true,"UseTwoColumnsLayoutInHistories":true,
            "ReduceMotion":true,"UseSideBySideDiff":true,"MaxHistoryCommits":4200,"ChangeViewMode":0,
            "Workspaces":[{"Name":"One"},{"Name":"Two","IsActive":true,"RestoreOnStartup":false}],
            "Accounts":[{"Name":"Example","Email":"person@example.invalid"}],
            "Layout":{"HistoryTop":"45*","HistoryLeft":"60*","HistoryRight":"40*",
            "WorkingCopyLeftWidth":355,"CommitEditorHeight":156,"RepositorySidebarWidth":217,
            "UnstagedHeight":"3*","StagedHeight":"1*","CommitDetailChangesLeftWidth":265}
        });
        let c = Config::from_legacy(&old);
        assert!(c.compact && c.system && c.split && c.right);
        assert!(!c.restore && !c.motion && !c.tree);
        assert_eq!(c.limit, 4200);
        assert_eq!(c.accounts.len(), 1);
        assert_eq!(c.workspaces[1].name, "Two");
        assert_eq!(
            (c.sidebar, c.file_width, c.detail_width, c.commit_h),
            (217., 355., 265., 156.)
        );
        assert_eq!((c.history, c.stage_ratio), (0.6, 0.75));
    }
    #[test]
    fn existing_profiles_keep_the_view_by_default_and_can_opt_out() {
        let mut cfg: Config = serde_json::from_str("{}").unwrap();
        assert!(cfg.keep_repo_view);
        cfg.keep_repo_view = false;
        let saved = serde_json::to_string(&cfg).unwrap();
        assert!(
            !serde_json::from_str::<Config>(&saved)
                .unwrap()
                .keep_repo_view
        );
    }
    #[test]
    fn rejects_tokens_and_invalid_fields() {
        let mut p = Profile {
            name: "Vũ".into(),
            email: "self@example.org".into(),
            ..Default::default()
        };
        assert!(p.valid());
        assert!(!p.env().iter().any(|(k, _)| k.starts_with("GIT_AUTHOR")));
        p.host = "github.com".into();
        p.login = "ghp_block".into();
        assert!(!p.valid());
        p.login.clear();
        p.email.push('\n');
        assert!(p.env().is_empty())
    }
}
