use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

const READ_EXTENSIONS: [&str; 4] = ["rs", "sol", "vy", "move"];
const READ_MANIFESTS: [&str; 6] = [
    "Cargo.toml",
    "Anchor.toml",
    "Move.toml",
    "foundry.toml",
    "moccasin.toml",
    "remappings.txt",
];
const SYMBOLIC_LINK: &str = "120000";

pub struct Range {
    pub old: String,
    pub new: String,
}

pub fn range(text: &str) -> Result<Range> {
    match text.split_once("..") {
        Some((old, new))
            if [old, new].iter().all(|rev| {
                !rev.is_empty()
                    && !rev.starts_with(['-', '.'])
                    && !rev.contains(char::is_whitespace)
            }) =>
        {
            Ok(Range {
                old: old.to_string(),
                new: new.to_string(),
            })
        }
        _ => bail!("expected <old-rev>..<new-rev>, got {text:?}"),
    }
}

fn git(repo: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(repo)
        .args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    command
}

fn output(command: &mut Command) -> Result<Vec<u8>> {
    let out = command.output().context("cannot run git")?;
    if !out.status.success() {
        bail!("git: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(out.stdout)
}

pub fn checkout(repo: &Path, rev: &str, into: &Path) -> Result<()> {
    let commit = output(git(repo).args([
        "rev-parse",
        "--verify",
        "--quiet",
        "--end-of-options",
        &format!("{rev}^{{commit}}"),
    ]))
    .with_context(|| format!("no commit named {rev:?} in {}", repo.display()))?;
    let commit = String::from_utf8(commit)?.trim().to_string();
    let listing = output(git(repo).args(["ls-tree", "-r", "-z", &commit]))?;
    let mut wanted: Vec<(String, PathBuf)> = Vec::new();
    for entry in listing.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let Ok(entry) = std::str::from_utf8(entry) else {
            continue;
        };
        let Some((meta, path)) = entry.split_once('\t') else {
            continue;
        };
        let mut meta = meta.split(' ');
        let (mode, kind, id) = (meta.next(), meta.next(), meta.next());
        if mode == Some(SYMBOLIC_LINK) || kind != Some("blob") || !is_read(path) {
            continue;
        }
        let path = Path::new(path);
        if path.components().all(|c| matches!(c, Component::Normal(_)))
            && let Some(id) = id
        {
            wanted.push((id.to_string(), path.to_path_buf()));
        }
    }
    write_blobs(repo, &wanted, into)
}

fn is_read(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    READ_MANIFESTS.contains(&name)
        || name
            .rsplit_once('.')
            .is_some_and(|(_, ext)| READ_EXTENSIONS.contains(&ext))
}

fn write_blobs(repo: &Path, wanted: &[(String, PathBuf)], into: &Path) -> Result<()> {
    let mut child = git(repo)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("cannot run git")?;
    let mut stdin = child.stdin.take().context("git has no input")?;
    let ids: String = wanted.iter().map(|(id, _)| format!("{id}\n")).collect();
    let writer = std::thread::spawn(move || stdin.write_all(ids.as_bytes()));
    let blobs = child.wait_with_output()?.stdout;
    if writer.join().is_err() {
        bail!("git stopped before it read the list of files");
    }
    let mut rest = blobs.as_slice();
    for (id, path) in wanted {
        let end = rest
            .iter()
            .position(|b| *b == b'\n')
            .with_context(|| format!("git did not return {}", path.display()))?;
        let header = std::str::from_utf8(&rest[..end])?;
        let size: usize = header
            .strip_prefix(id.as_str())
            .and_then(|h| h.strip_prefix(" blob "))
            .and_then(|size| size.parse().ok())
            .with_context(|| format!("git did not return {}", path.display()))?;
        let body = rest
            .get(end + 1..end + 1 + size)
            .with_context(|| format!("git returned only part of {}", path.display()))?;
        let target = into.join(path);
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&target, body)
            .with_context(|| format!("cannot write {}", target.display()))?;
        rest = rest.get(end + 2 + size..).unwrap_or_default();
    }
    Ok(())
}
