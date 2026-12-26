//! Worktree-shared identity links, compatible with gitVu and RedGit 2026.26.
//! The include contains public profile fields only. Git still handles authentication.
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FILE: &str = "gitvu.account";
const HEADER: &str = "# gitVu account v1";
const UNMANAGED: &str = "This gitvu.account file is not managed by RedGit. No changes were made.";

type Result<T> = std::result::Result<T, String>;

fn git(repo: &Path, args: &[&str], allow_missing: bool) -> Result<String> {
    let mut cmd = Command::new(crate::git_exe());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd
        .current_dir(repo)
        .stdin(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env_remove("GIT_CONFIG")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .args(args)
        .output()
        .map_err(|e| format!("Cannot run Git: {e}"))?;
    if allow_missing && out.status.code() == Some(1) && out.stderr.is_empty() {
        return Ok(String::new());
    }
    if !out.status.success() {
        let message = String::from_utf8_lossy(&out.stderr);
        return Err(if message.trim().is_empty() {
            "Git could not read or update the repository account.".into()
        } else {
            message.trim().to_owned()
        });
    }
    String::from_utf8(out.stdout).map_err(|_| "Git returned a non-UTF-8 name or path.".into())
}

fn safe_host(host: &str) -> bool {
    let domain = match host.split_once(':') {
        Some((domain, port))
            if port.parse::<u16>().is_ok_and(|n| n > 0)
                && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            domain
        }
        Some(_) => return false,
        None => host,
    };
    domain.len() <= 253
        && domain.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

pub fn validate(name: &str, email: &str, host: &str, login: &str) -> Result<()> {
    if [name, email].iter().any(|s| {
        s.trim().is_empty()
            || s.chars().count() > 256
            || s.chars().any(|c| c.is_control() || matches!(c, '<' | '>'))
    }) || email.contains(char::is_whitespace)
        || !email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
    {
        return Err("Enter a name and a valid commit email.".into());
    }
    if !login.is_empty() {
        let lower = login.to_ascii_lowercase();
        if !safe_host(host)
            || login.len() > 128
            || !login
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.+@-".contains(&b))
            || [
                "ghp_",
                "gho_",
                "ghu_",
                "ghs_",
                "ghr_",
                "github_pat_",
                "glpat-",
                "xoxb-",
                "xoxa-",
                "xoxp-",
                "xoxr-",
                "xoxs-",
            ]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        {
            return Err(
                "Check the HTTPS host and username. Never enter a password or token.".into(),
            );
        }
    }
    Ok(())
}

fn content(name: &str, email: &str, host: &str, login: &str) -> Result<String> {
    validate(name, email, host, login)?;
    let quote = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    let mut config = format!(
        "{HEADER}\n[user]\n\tname = {}\n\temail = {}\n",
        quote(name),
        quote(email)
    );
    if !login.is_empty() {
        config.push_str(&format!(
            "[credential \"https://{host}\"]\n\tusername = {}\n",
            quote(login)
        ));
    }
    Ok(config)
}

pub fn is_linked(repo: &Path) -> Result<bool> {
    let data = git(
        repo,
        &[
            "config",
            "--local",
            "--no-includes",
            "--null",
            "--get-all",
            "include.path",
        ],
        true,
    )?;
    Ok(data.split_terminator('\0').any(|p| p == FILE))
}

struct Lock(PathBuf);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Lock {
    fn acquire(repo: &Path) -> Result<(Self, PathBuf)> {
        let common = git(
            repo,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            false,
        )?;
        let dir = Path::new(common.trim_end_matches(['\r', '\n']));
        if !dir.is_absolute() {
            return Err("Cannot locate the repository's common Git directory.".into());
        }
        let path = dir.join("gitvu.account.lock");
        File::create_new(&path).map_err(|e| format!("Cannot lock gitvu.account: {e}"))?;
        Ok((Self(path), dir.join(FILE)))
    }
}

fn managed(path: &Path) -> Result<bool> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.to_string()),
    };
    if !meta.is_file() || meta.is_symlink() || meta.len() > 16384 {
        return Err(UNMANAGED.into());
    }
    let data = fs::read_to_string(path).map_err(|_| UNMANAGED)?;
    if data.lines().next() != Some(HEADER) {
        return Err(UNMANAGED.into());
    }
    Ok(true)
}

pub fn link(repo: &Path, name: &str, email: &str, host: &str, login: &str) -> Result<()> {
    let data = content(name, email, host, login)?;
    let (_lock, account) = Lock::acquire(repo)?;
    let linked = is_linked(repo)?;
    if managed(&account)? && !linked {
        return Err(UNMANAGED.into());
    }
    let tmp = account.with_file_name(format!("gitvu.account.{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let _cleanup = Lock(tmp.clone());
    file.write_all(data.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(tmp, &account).map_err(|e| e.to_string())?;
    if !linked
        && let Err(e) = git(
            repo,
            &[
                "config",
                "--local",
                "--no-includes",
                "--add",
                "include.path",
                FILE,
            ],
            false,
        )
    {
        if fs::read_to_string(&account).as_deref().ok() == Some(data.as_str()) {
            let _ = fs::remove_file(&account);
        }
        return Err(e);
    }
    Ok(())
}

pub fn unlink(repo: &Path) -> Result<()> {
    let (_lock, account) = Lock::acquire(repo)?;
    if !is_linked(repo)? {
        return Ok(());
    }
    let exists = managed(&account)?;
    git(
        repo,
        &[
            "config",
            "--local",
            "--no-includes",
            "--fixed-value",
            "--unset-all",
            "include.path",
            FILE,
        ],
        false,
    )?;
    if exists && managed(&account)? {
        fs::remove_file(account)
            .map_err(|e| format!("Link removed, but cannot delete gitvu.account: {e}"))?;
    }
    Ok(())
}

/// Reflog actors represent people who used this checkout, unlike arbitrary commit authors.
pub fn recover(repo: &Path) -> Result<Vec<(String, String)>> {
    let data = git(
        repo,
        &[
            "log",
            "-g",
            "-n",
            "300",
            "--no-notes",
            "--no-show-signature",
            "--format=%gn%x00%ge",
            "HEAD",
        ],
        false,
    )?;
    let mut results = Vec::new();
    for line in data.lines() {
        if let Some((name, email)) = line.split_once('\0')
            && validate(name, email, "", "").is_ok()
        {
            let pair = (name.to_owned(), email.to_owned());
            if !results.contains(&pair) {
                results.push(pair);
                if results.len() == 16 {
                    break;
                }
            }
        }
    }
    Ok(results)
}

pub fn github_users(repo: &Path) -> Result<Vec<String>> {
    let accounts = git(
        repo,
        &["credential-manager", "github", "list", "--no-ui"],
        false,
    )?;
    let mut users: Vec<String> = Vec::new();
    for user in accounts.lines().map(str::trim) {
        if !user.is_empty()
            && user.len() <= 39
            && user.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !users.iter().any(|u| u.eq_ignore_ascii_case(user))
        {
            users.push(user.to_owned());
        }
    }
    Ok(users)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn setup() -> Temp {
        static N: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "redgit-identity-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let t = Temp(root);
        run(&t.0, &["init", "--template=", "-b", "main", "."]);
        run(&t.0, &["config", "--local", "user.name", "Local"]);
        run(
            &t.0,
            &["config", "--local", "user.email", "local@example.invalid"],
        );
        t
    }
    fn run(repo: &Path, args: &[&str]) -> String {
        git(repo, args, false).unwrap().trim_end().to_owned()
    }
    #[test]
    fn rejects_malformed_and_secret_inputs() {
        assert!(validate("Vũ", "user@example.invalid", "github.com", "alice").is_ok());
        assert!(
            validate(
                "Alice",
                "user@example.invalid",
                "example.org:8443",
                "user.name"
            )
            .is_ok()
        );
        for host in [
            "user@github.com",
            "github.com\n[evil]",
            "host.invalid:99999",
            "https://host.invalid",
            "a.b/path",
        ] {
            assert!(validate("Alice", "user@example.invalid", host, "user").is_err());
        }
        for secret in [
            "ghp_secret",
            "github_pat_example",
            "GLPAT-secret",
            "xoxb-private",
        ] {
            assert!(validate("Alice", "user@example.invalid", "github.com", secret).is_err());
        }
        assert!(validate("Alice\n[core]", "user@example.invalid", "", "").is_err());
        assert!(validate("Alice", "user@@example.invalid", "", "").is_err());
    }
    #[test]
    fn shared_link_switch_reflog_and_unlink() {
        let tmp = setup();
        let repo = &tmp.0;
        let user = "Test \"Vũ\" #1";
        let email = "work@example.invalid";
        run(
            repo,
            &["config", "--local", "--add", "include.path", "other.config"],
        );
        link(repo, user, email, "github.com", "sample").unwrap();
        assert!(is_linked(repo).unwrap());
        assert_eq!(run(repo, &["config", "user.name"]), user);
        assert_eq!(
            run(
                repo,
                &[
                    "config",
                    "--get-urlmatch",
                    "credential.username",
                    "https://github.com/example/path"
                ]
            ),
            "sample"
        );
        run(
            repo,
            &[
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=.git/no-hooks",
                "commit",
                "--allow-empty",
                "-m",
                "First",
            ],
        );
        assert!(!recover(repo).unwrap().is_empty());
        run(
            repo,
            &[
                "-c",
                "core.hooksPath=.git/no-hooks",
                "worktree",
                "add",
                "--detach",
                "--no-checkout",
                "linked",
            ],
        );
        let linked = repo.join("linked");
        assert!(is_linked(&linked).unwrap());
        link(&linked, "Second", "second@example.invalid", "", "").unwrap();
        assert_eq!(run(repo, &["config", "user.name"]), "Second");
        assert_eq!(
            run(
                repo,
                &[
                    "config",
                    "--local",
                    "--no-includes",
                    "--get-all",
                    "include.path"
                ]
            ),
            "other.config\ngitvu.account"
        );
        unlink(&linked).unwrap();
        unlink(repo).unwrap();
        assert_eq!(run(repo, &["config", "user.name"]), "Local");
        assert_eq!(
            run(
                repo,
                &[
                    "config",
                    "--local",
                    "--no-includes",
                    "--get-all",
                    "include.path"
                ]
            ),
            "other.config"
        );
        assert!(!repo.join(".git").join(FILE).exists());
    }
    #[test]
    fn protects_unmanaged_files_and_rolls_back_failed_config() {
        let tmp = setup();
        let repo = &tmp.0;
        let path = repo.join(".git").join(FILE);
        let lock = repo.join(".git/config.lock");
        fs::write(&lock, "").unwrap();
        assert!(link(repo, "User", "u@example.invalid", "", "").is_err());
        assert!(!path.exists());
        assert!(!is_linked(repo).unwrap());
        fs::remove_file(lock).unwrap();
        fs::write(&path, "# custom\n").unwrap();
        assert!(link(repo, "User", "u@example.invalid", "", "").is_err());
        run(repo, &["config", "--local", "--add", "include.path", FILE]);
        assert!(unlink(repo).is_err());
        assert!(is_linked(repo).unwrap());
        assert_eq!(fs::read_to_string(path).unwrap(), "# custom\n");
    }
}
