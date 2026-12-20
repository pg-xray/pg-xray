//! Administration commands (run instead of the server):
//!
//!   pg-xray user list
//!   pg-xray user add <name> <viewer|admin>     (password read from the terminal or stdin)
//!   pg-xray user passwd <name>
//!   pg-xray user role <name> <viewer|admin>
//!   pg-xray user del <name>
//!   pg-xray check-config                       (also connects to each PostgreSQL target)
//!   pg-xray hash-password | verify-audit <file>
//!
//! The users file is `XRAY_USERS_FILE`, else `<XRAY_DATA_DIR>/users.txt` (or `--file <path>`). It is rewritten in place of a
//! temporary file (mode 600), so a running server never reads half a file; the server picks
//! the change up within seconds. Every change is written to the audit log.

use crate::auth::{hash_password, parse_users, Role};
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

/// Runs a command if the arguments name one; None means: start the server.
pub async fn run(args: &[String]) -> Option<anyhow::Result<()>> {
    let cmd = args.first()?.as_str();
    Some(match cmd {
        "user" => user(&args[1..]),
        "check-config" => check_config().await,
        "hash-password" => read_password(false).and_then(|pw| hash_password(&pw)).map(|h| println!("{h}")),
        "verify-audit" => match args.get(1) {
            Some(p) => crate::audit::verify(Path::new(p)).map(|n| println!("{p}: {n} entries, chain intact")),
            None => Err(anyhow::anyhow!("usage: pg-xray verify-audit <audit.log>")),
        },
        "help" | "--help" | "-h" => {
            println!("{}", HELP);
            Ok(())
        }
        "version" | "--version" | "-V" => {
            println!("pg-xray {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => return None,
    })
}

const HELP: &str = "PG X-Ray server

  pg-xray                       start (configured by environment variables, see README)
  pg-xray user list
  pg-xray user add <name> <viewer|admin>
  pg-xray user passwd <name>
  pg-xray user role <name> <viewer|admin>
  pg-xray user del <name>
  pg-xray check-config          check every setting and connect to each target
  pg-xray hash-password         print an argon2 hash of a password read from stdin
  pg-xray verify-audit <file>   check the audit log's hash chain
  pg-xray version";

/// Reads a password without echo on a terminal (asked twice), or one line from stdin.
fn read_password(confirm: bool) -> anyhow::Result<String> {
    let tty = std::io::stdin().is_terminal();
    let ask = |prompt: &str| -> anyhow::Result<String> {
        if tty {
            eprint!("{prompt}");
            std::io::stderr().flush()?;
            let _ = std::process::Command::new("stty").arg("-echo").stdin(std::process::Stdio::inherit()).status();
        }
        let mut pw = String::new();
        let r = std::io::stdin().lock().read_line(&mut pw);
        if tty {
            let _ = std::process::Command::new("stty").arg("echo").stdin(std::process::Stdio::inherit()).status();
            eprintln!();
        }
        r?;
        Ok(pw.trim_end_matches(['\r', '\n']).to_string())
    };
    let pw = ask("password: ")?;
    anyhow::ensure!(pw.chars().count() >= 10, "use at least 10 characters");
    if confirm && tty {
        anyhow::ensure!(ask("again: ")? == pw, "the two passwords differ");
    }
    Ok(pw)
}

fn users_path(args: &[String]) -> anyhow::Result<PathBuf> {
    if let Some(i) = args.iter().position(|a| a == "--file") {
        return args.get(i + 1).map(PathBuf::from).ok_or_else(|| anyhow::anyhow!("--file needs a path"));
    }
    Ok(crate::auth::users_file())
}

fn role_of(s: Option<&String>) -> anyhow::Result<Role> {
    match s.map(String::as_str) {
        Some("viewer") => Ok(Role::Viewer),
        Some("admin") => Ok(Role::Admin),
        other => anyhow::bail!("role must be viewer or admin (got {})", other.unwrap_or("nothing")),
    }
}

pub(crate) fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.chars().all(|c| c.is_alphanumeric() || "._-@".contains(c))
}

pub(crate) fn role_name(r: Role) -> &'static str {
    match r {
        Role::Admin => "admin",
        Role::Viewer => "viewer",
    }
}

/// The file's lines with one account changed (None: removed). Comments and order are kept.
pub fn set_account(text: &str, name: &str, entry: Option<(Role, &str)>) -> String {
    let mut out = Vec::new();
    let mut done = false;
    for line in text.lines() {
        let is_it = !line.trim_start().starts_with('#') && line.split(':').next() == Some(name);
        if !is_it {
            out.push(line.to_string());
        } else if let (Some((role, hash)), false) = (entry, done) {
            out.push(format!("{name}:{}:{hash}", role_name(role)));
            done = true;
        }
    }
    if let (Some((role, hash)), false) = (entry, done) {
        out.push(format!("{name}:{}:{hash}", role_name(role)));
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

fn write_atomic(path: &Path, text: &str) -> anyhow::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn audit_cli(action: &str, detail: String) {
    let dir = std::env::var("XRAY_DATA_DIR").unwrap_or_else(|_| "./data".into());
    crate::audit::init_quiet(&dir);
    let who = std::env::var("SUDO_USER").or_else(|_| std::env::var("USER")).unwrap_or_else(|_| "cli".into());
    crate::audit::record(&who, "cli", "local", action, true, detail);
}

fn user(args: &[String]) -> anyhow::Result<()> {
    let path = users_path(args)?;
    let shown = path.display().to_string();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::from("# PG X-Ray accounts: name:role:argon2-hash\n"),
        Err(e) => anyhow::bail!("{shown}: {e}"),
    };
    let users = parse_users(&text, &shown)?;
    let name = args.get(1).filter(|a| !a.starts_with("--"));
    let need_name = || -> anyhow::Result<&String> { name.ok_or_else(|| anyhow::anyhow!("name the account")) };
    match args.first().map(String::as_str) {
        Some("list") => {
            let mut names: Vec<_> = users.iter().collect();
            names.sort_by_key(|(n, _)| n.as_str());
            for (n, u) in names {
                println!("{n}\t{}", role_name(u.role));
            }
            if users.is_empty() {
                eprintln!("{shown}: no accounts");
            }
            Ok(())
        }
        Some("add") => {
            let n = need_name()?;
            anyhow::ensure!(valid_name(n), "account names use letters, digits and . _ - @ (up to 64)");
            anyhow::ensure!(!users.contains_key(n.as_str()), "{n} exists: use passwd or role");
            let role = role_of(args.get(2))?;
            let hash = hash_password(&read_password(true)?)?;
            write_atomic(&path, &set_account(&text, n, Some((role, &hash))))?;
            audit_cli("user_add", format!("{n} ({})", role_name(role)));
            println!("added {n} ({}) to {shown}", role_name(role));
            Ok(())
        }
        Some("passwd") => {
            let n = need_name()?;
            let u = users.get(n.as_str()).ok_or_else(|| anyhow::anyhow!("no account {n}"))?;
            let hash = hash_password(&read_password(true)?)?;
            write_atomic(&path, &set_account(&text, n, Some((u.role, &hash))))?;
            audit_cli("user_passwd", n.to_string());
            println!("password of {n} changed; its open sessions end");
            Ok(())
        }
        Some("role") => {
            let n = need_name()?;
            let u = users.get(n.as_str()).ok_or_else(|| anyhow::anyhow!("no account {n}"))?;
            let role = role_of(args.get(2))?;
            anyhow::ensure!(
                role == Role::Admin || users.iter().any(|(k, v)| k != n && v.role == Role::Admin),
                "{n} is the last admin; add another admin first"
            );
            write_atomic(&path, &set_account(&text, n, Some((role, &u.hash))))?;
            audit_cli("user_role", format!("{n} -> {}", role_name(role)));
            println!("{n} is now {}; its open sessions end", role_name(role));
            Ok(())
        }
        Some("del") => {
            let n = need_name()?;
            let u = users.get(n.as_str()).ok_or_else(|| anyhow::anyhow!("no account {n}"))?;
            anyhow::ensure!(
                u.role != Role::Admin || users.iter().any(|(k, v)| k != n && v.role == Role::Admin),
                "{n} is the last admin; add another admin first"
            );
            anyhow::ensure!(users.len() > 1, "{n} is the last account; the server needs at least one");
            write_atomic(&path, &set_account(&text, n, None))?;
            audit_cli("user_del", n.to_string());
            println!("removed {n}; its open sessions end");
            Ok(())
        }
        _ => anyhow::bail!(
            "usage: pg-xray user list | add <name> <viewer|admin> | passwd <name> | role <name> <viewer|admin> | del <name>"
        ),
    }
}

struct Report {
    errors: usize,
    warnings: usize,
}

impl Report {
    fn ok(&self, what: &str) {
        println!("  OK    {what}");
    }
    fn warn(&mut self, what: &str) {
        self.warnings += 1;
        println!("  WARN  {what}");
    }
    fn err(&mut self, what: &str) {
        self.errors += 1;
        println!("  ERROR {what}");
    }
}

#[cfg(unix)]
fn private(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).map(|m| m.permissions().mode() & 0o077 == 0).unwrap_or(true)
}
#[cfg(not(unix))]
fn private(_: &Path) -> bool {
    true
}

/// Checks every setting the server reads, and connects to each target.
async fn check_config() -> anyhow::Result<()> {
    let mut r = Report { errors: 0, warnings: 0 };
    let base = crate::server_settings::data_dir();
    let data_dir = base.display().to_string();

    println!("storage");
    match std::fs::create_dir_all(&base).and_then(|_| std::fs::write(base.join(".write-test"), b"x")) {
        Ok(()) => {
            let _ = std::fs::remove_file(base.join(".write-test"));
            r.ok(&format!("data folder {data_dir} is writable"));
        }
        Err(e) => r.err(&format!("data folder {data_dir}: {e}")),
    }
    match crate::server_settings::load(&base) {
        Ok(st) if st != Default::default() => r.ok(&format!(
            "{}: {} value(s) and {} instance(s) set in the web UI (they win over the environment)",
            crate::server_settings::path(&base).display(),
            st.values.len(),
            st.instances.len()
        )),
        Ok(_) => {}
        Err(e) => r.err(&format!("{e:#}")),
    }
    if let Some(d) = std::env::var("XRAY_STORE_DIR").ok().filter(|s| !s.is_empty()) {
        match crate::server_settings::check_value("XRAY_STORE_DIR", &d) {
            Ok(_) => r.ok(&format!("store folder {d} is writable")),
            Err(e) => r.err(&format!("{e:#}")),
        }
    }
    for b in crate::config::ALL {
        if let Ok(raw) = std::env::var(b.env) {
            match raw.trim().parse::<i64>() {
                Ok(v) if (b.min..=b.max).contains(&v) => r.ok(&format!("{}={v} {}", b.env, b.unit())),
                Ok(v) => r.warn(&format!("{}={v} is outside {}..{} {}: {} is used", b.env, b.min, b.max, b.unit(), v.clamp(b.min, b.max))),
                Err(_) => r.warn(&format!("{}='{raw}' is not a number: the default {} is used", b.env, b.default)),
            }
        }
    }

    if let Some(addon) = crate::addon::get() {
        println!("licence");
        for (warn, line) in addon.check_lines(&base) {
            if warn {
                r.warn(&line)
            } else {
                r.ok(&line)
            }
        }
    }

    println!("login and network");
    let users = crate::auth::users_file();
    let p = users.display().to_string();
    match std::fs::read_to_string(&users) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            r.ok(&format!("no account yet ({p}): the login page creates the first admin with the setup code in the server log"))
        }
        Err(e) => r.err(&format!("{p}: {e}")),
        Ok(t) => match parse_users(&t, &p) {
            Ok(u) if u.is_empty() => r.ok(&format!("no account yet ({p}): the login page creates the first admin")),
            Ok(u) => {
                let admins = u.values().filter(|x| x.role == Role::Admin).count();
                r.ok(&format!("{p}: {} account(s), {admins} admin(s)", u.len()));
                if admins == 0 {
                    r.warn("no admin account: nobody can change settings or see the audit log");
                }
                if !private(&users) {
                    r.warn(&format!("{p} can be read by other users: chmod 600"));
                }
            }
            Err(e) => r.err(&format!("{e:#}")),
        },
    }
    if std::env::var("XRAY_ALLOW_OPEN").as_deref() == Ok("1") {
        r.warn("XRAY_ALLOW_OPEN=1: no login while there is no account (test setups only)");
    }
    let listen = std::env::var("XRAY_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let loopback = listen.starts_with("127.") || listen.starts_with("localhost") || listen.starts_with("[::1]");
    let tls = crate::tls::TlsFiles::from_env();
    match &tls {
        Ok(Some(_)) => r.ok("HTTPS certificate and key read"),
        Ok(None) if loopback => r.ok(&format!("listening on {listen} (loopback, HTTP)")),
        Ok(None) => r.warn(&format!("{listen} is reachable from other machines over plain HTTP: set XRAY_TLS_CERT and XRAY_TLS_KEY")),
        Err(e) => r.err(&format!("TLS: {e:#}")),
    }

    println!("alerts and rules");
    let mut alerts = crate::alerts::AlertManager::new(crate::alerts::path_from_env());
    alerts.reload_if_changed();
    let st = alerts.status(0);
    if st["loaded"].as_bool() == Some(true) {
        r.ok(&format!("alerts: {} channel(s)", alerts.cfg.channels.len()));
        for p in alerts.cfg.check() {
            r.warn(&format!("alerts: {p}"));
        }
    } else {
        r.ok("alerts: no alerts.json (alerts off)");
    }
    let mut rules = crate::engine::rules::RuleEngine::new(crate::engine::rules::RuleEngine::path_from_env());
    rules.reload_if_changed();
    let bad: Vec<_> = rules.file.rules.iter().filter_map(|x| x.problem().map(|p| format!("'{}': {p}", x.name))).collect();
    r.ok(&format!("rules: {} rule(s)", rules.file.rules.len()));
    for b in bad {
        r.warn(&format!("rule {b}"));
    }

    println!("PostgreSQL");
    match crate::targets::from_env(&base) {
        Ok(targets) => {
            for (n, t) in targets.iter().enumerate() {
                let label = if t.name.is_empty() { "PG_DSN".to_string() } else { t.name.clone() };
                let max = match crate::addon::get() {
                    Some(a) => a.licence(&base).instance_limit(),
                    None => Some(crate::addon::BASE_INSTANCES),
                };
                if max.is_some_and(|max| n >= max) {
                    r.warn(&format!("{label}: beyond {} instance(s), not watched", max.unwrap_or(0)));
                    continue;
                }
                let Some(dsn) = &t.dsn else {
                    r.warn("PG_DSN is not set: the server runs its demo");
                    continue;
                };
                match crate::collector::pgconn::parse_dsn(dsn) {
                    Ok(target) => match tokio::time::timeout(std::time::Duration::from_secs(8), check_target(&target)).await {
                        Ok(Ok(lines)) => {
                            for (ok, l) in lines {
                                if ok {
                                    r.ok(&format!("{label}: {l}"))
                                } else {
                                    r.warn(&format!("{label}: {l}"))
                                }
                            }
                        }
                        Ok(Err(e)) => r.err(&format!("{label}: {e:#}")),
                        Err(_) => r.err(&format!("{label}: no answer in 8 s")),
                    },
                    Err(e) => r.err(&format!("{label}: connection string: {e}")),
                }
            }
        }
        Err(e) => r.err(&format!("{e:#}")),
    }

    println!("\n{} error(s), {} warning(s)", r.errors, r.warnings);
    anyhow::ensure!(r.errors == 0, "fix the errors above before starting the server");
    Ok(())
}

pub(crate) async fn check_target(t: &crate::collector::pgconn::PgTarget) -> anyhow::Result<Vec<(bool, String)>> {
    let c = crate::collector::pgconn::connect(t).await?;
    let mut out = vec![];
    let row = c
        .query_one(
            "SELECT current_setting('server_version'), current_user::text,
                    pg_has_role(current_user, 'pg_monitor', 'MEMBER'),
                    (SELECT extname || ' ' || extversion FROM pg_extension WHERE extname = 'pg_xray'),
                    current_setting('shared_preload_libraries')",
            &[],
        )
        .await?;
    let (ver, user, monitor, ext, preload): (String, String, bool, Option<String>, String) =
        (row.get(0), row.get(1), row.get(2), row.get(3), row.get(4));
    out.push((true, format!("connected as {user}, PostgreSQL {ver}")));
    out.push((
        monitor,
        if monitor { "role has pg_monitor".into() } else { format!("GRANT pg_monitor TO {user}; (needed to see other sessions)") },
    ));
    match ext {
        Some(v) => out.push((true, format!("extension {v}"))),
        None if preload.contains("pg_xray") => {
            out.push((false, "library loaded but extension missing: CREATE EXTENSION pg_xray;".into()))
        }
        None => out.push((false, "extension not installed: the server reads sessions and metrics with SQL instead; judgments and alerts work, planner/execution times and host CPU, memory and disk do not (README: Running without the extension)".into())),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_are_added_changed_and_removed_keeping_comments() {
        let t = "# accounts\nkim:admin:H1\n\nlee:viewer:H2\n";
        let t2 = set_account(t, "park", Some((Role::Viewer, "H3")));
        assert_eq!(t2, "# accounts\nkim:admin:H1\n\nlee:viewer:H2\npark:viewer:H3\n");
        let t3 = set_account(&t2, "lee", Some((Role::Admin, "H9")));
        assert_eq!(t3, "# accounts\nkim:admin:H1\n\nlee:admin:H9\npark:viewer:H3\n");
        let t4 = set_account(&t3, "kim", None);
        assert_eq!(t4, "# accounts\n\nlee:admin:H9\npark:viewer:H3\n");
        // a comment that looks like an account is left alone
        assert_eq!(set_account("#kim:admin:x\n", "kim", None), "#kim:admin:x\n");
        assert!(valid_name("ops.kim@corp") && !valid_name("a:b") && !valid_name(""));
    }
}
