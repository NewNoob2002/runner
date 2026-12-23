use super::*;

pub(super) fn git_cmd(git: &Git, dir: &Path) -> Command {
    let mut cmd = git.command(dir);
    cmd.args([
        "--no-optional-locks",
        "--no-pager",
        "--literal-pathspecs",
        "-c",
        "core.quotePath=false",
        "-c",
        "diff.relative=false",
    ]);
    cmd
}

pub(super) fn run_git(git: &Git, dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let sub = args.first().copied().unwrap_or_default();
    let mut cmd = git_cmd(git, dir);
    cmd.args(args);
    let output = git.run_command(dir, sub, cmd)?;
    if !output.status.success() {
        return Err(Error::msg(format!(
            "git {sub}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output.stdout)
}

pub(super) fn try_run_git(git: &Git, dir: &Path, args: &[&str]) -> Result<Option<Vec<u8>>> {
    let sub = args.first().copied().unwrap_or_default();
    let mut cmd = git_cmd(git, dir);
    cmd.args(args);
    let output = git.run_command(dir, sub, cmd)?;
    if output.status.success() {
        Ok(Some(output.stdout))
    } else {
        Ok(None)
    }
}

pub(super) fn run_git_diff_allow_changes(git: &Git, dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let sub = args.first().copied().unwrap_or_default();
    let mut cmd = git_cmd(git, dir);
    cmd.args(args);
    let output = git.run_command(dir, sub, cmd)?;
    if matches!(output.status.code(), Some(0 | 1)) {
        Ok(output.stdout)
    } else {
        Err(Error::msg(format!(
            "git {sub}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

pub(super) fn write_blob_to_temp(
    git: &Git,
    top: &Path,
    oid: &str,
    tmp: &mut tempfile::NamedTempFile,
) -> Result<()> {
    let out_file = tmp
        .as_file()
        .try_clone()
        .map_err(|error| Error::msg(format!("clone temp file: {error}")))?;
    let mut cmd = git_cmd(git, top);
    cmd.args(["cat-file", "blob", oid])
        .stdout(Stdio::from(out_file));
    let output = git.run_command(top, "cat-file", cmd)?;
    if !output.status.success() {
        return Err(Error::msg(format!(
            "git cat-file blob {oid}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

pub(super) fn trimmed_utf8(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

pub(super) fn short_sha(full: &str) -> String {
    full.chars().take(7).collect()
}

#[derive(Debug, Clone)]
pub(super) struct ResolvedRef {
    pub(super) short_name: String,
    pub(super) commit_sha: String,
}

#[derive(Debug, Clone)]
struct RefEntry {
    commit_sha: String,
    symref: Option<String>,
}

#[derive(Debug, Default)]
pub(super) struct BaseRefTable {
    refs: HashMap<String, RefEntry>,
}

impl BaseRefTable {
    fn get(&self, full_ref: &str) -> Option<&RefEntry> {
        self.refs.get(full_ref)
    }
}

enum RequestedSpec {
    Invalid,
    Fallback,
    Exact {
        short_name: String,
        full_ref: String,
    },
    Slashed {
        short_name: String,
        local_ref: String,
        remote_ref: String,
    },
}

fn requested_spec(requested: &str) -> RequestedSpec {
    if requested.is_empty()
        || requested.starts_with('-')
        || requested == "HEAD"
        || requested.bytes().any(|b| b <= 0x20 || b == 0x7f)
    {
        return RequestedSpec::Invalid;
    }
    if requested.contains(['*', '?', '[']) {
        return RequestedSpec::Fallback;
    }
    if let Some(short) = requested.strip_prefix("refs/heads/") {
        if short.is_empty() {
            RequestedSpec::Invalid
        } else {
            RequestedSpec::Exact {
                short_name: short.to_owned(),
                full_ref: requested.to_owned(),
            }
        }
    } else if let Some(short) = requested.strip_prefix("refs/remotes/") {
        if short.contains('/') && !short.ends_with("/HEAD") {
            RequestedSpec::Exact {
                short_name: short.to_owned(),
                full_ref: requested.to_owned(),
            }
        } else {
            RequestedSpec::Invalid
        }
    } else if requested.starts_with("refs/") {
        RequestedSpec::Invalid
    } else if requested.contains('/') && !requested.ends_with("/HEAD") {
        RequestedSpec::Slashed {
            short_name: requested.to_owned(),
            local_ref: format!("refs/heads/{requested}"),
            remote_ref: format!("refs/remotes/{requested}"),
        }
    } else if !requested.contains('/') {
        RequestedSpec::Exact {
            short_name: requested.to_owned(),
            full_ref: format!("refs/heads/{requested}"),
        }
    } else {
        RequestedSpec::Invalid
    }
}

/// Fetches candidate auto-base refs and any requested base ref candidates in a
/// single `git for-each-ref` process, peeling commit-pointing tags and omitting
/// dangling symrefs (#1631).
pub(super) fn fetch_base_ref_table(
    git: &Git,
    top: &Path,
    requested: Option<&str>,
    include_auto: bool,
) -> Result<BaseRefTable> {
    let mut patterns: Vec<String> = Vec::with_capacity(7);
    let mut push_unique = |pattern: &str| {
        if !patterns.iter().any(|existing| existing == pattern) {
            patterns.push(pattern.to_owned());
        }
    };
    if include_auto {
        for auto_ref in [
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
            "refs/remotes/origin/master",
            "refs/heads/main",
            "refs/heads/master",
        ] {
            push_unique(auto_ref);
        }
    }
    if let Some(req) = requested {
        match requested_spec(req) {
            RequestedSpec::Exact { full_ref, .. } => push_unique(&full_ref),
            RequestedSpec::Slashed {
                local_ref,
                remote_ref,
                ..
            } => {
                push_unique(&local_ref);
                push_unique(&remote_ref);
            }
            RequestedSpec::Invalid | RequestedSpec::Fallback => {}
        }
    }
    if patterns.is_empty() {
        return Ok(BaseRefTable::default());
    }

    let mut args: Vec<&str> = Vec::with_capacity(patterns.len() + 2);
    args.push("for-each-ref");
    args.push(
        "--format=%(refname)%00%(objecttype)%00%(symref)%00%(objectname)%00%(*objecttype)%00%(*objectname)",
    );
    for pattern in &patterns {
        args.push(pattern.as_str());
    }
    let raw = run_git(git, top, &args)?;
    Ok(parse_base_ref_table(&raw))
}

fn parse_base_ref_table(raw: &[u8]) -> BaseRefTable {
    let mut refs = HashMap::new();
    for line in raw.split(|&b| b == b'\n').filter(|line| !line.is_empty()) {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let mut parts = line.split(|&b| b == 0);
        let refname = String::from_utf8_lossy(parts.next().unwrap_or_default());
        let obj_type = String::from_utf8_lossy(parts.next().unwrap_or_default());
        let symref = String::from_utf8_lossy(parts.next().unwrap_or_default());
        let oid = String::from_utf8_lossy(parts.next().unwrap_or_default());
        let peeled_type = String::from_utf8_lossy(parts.next().unwrap_or_default());
        let peeled_oid = String::from_utf8_lossy(parts.next().unwrap_or_default());

        let commit_sha = if obj_type == "commit" && !oid.is_empty() {
            oid.into_owned()
        } else if obj_type == "tag" && peeled_type == "commit" && !peeled_oid.is_empty() {
            peeled_oid.into_owned()
        } else {
            continue;
        };
        refs.insert(
            refname.into_owned(),
            RefEntry {
                commit_sha,
                symref: (!symref.is_empty()).then(|| symref.into_owned()),
            },
        );
    }
    BaseRefTable { refs }
}

fn cached_remotes<'a>(
    git: &Git,
    top: &Path,
    remotes_cache: &'a mut Option<Vec<String>>,
) -> Result<&'a [String]> {
    if remotes_cache.is_none() {
        *remotes_cache = Some(list_remotes(git, top)?);
    }
    Ok(remotes_cache.as_deref().unwrap_or(&[]))
}

pub(super) fn select_auto_base(
    git: &Git,
    top: &Path,
    table: &BaseRefTable,
    remotes_cache: &mut Option<Vec<String>>,
) -> Result<Option<ResolvedRef>> {
    if let Some(entry) = table.get("refs/remotes/origin/HEAD") {
        let short_name = match entry.symref.as_deref() {
            Some(target) => target
                .strip_prefix("refs/remotes/")
                .unwrap_or(target)
                .to_owned(),
            None => "origin/HEAD".to_owned(),
        };
        return Ok(Some(ResolvedRef {
            short_name,
            commit_sha: entry.commit_sha.clone(),
        }));
    }
    if let Some(entry) = table.get("refs/remotes/origin/main") {
        return Ok(Some(ResolvedRef {
            short_name: "origin/main".to_owned(),
            commit_sha: entry.commit_sha.clone(),
        }));
    }
    if let Some(entry) = table.get("refs/remotes/origin/master") {
        return Ok(Some(ResolvedRef {
            short_name: "origin/master".to_owned(),
            commit_sha: entry.commit_sha.clone(),
        }));
    }
    let local_candidate = table
        .get("refs/heads/main")
        .map(|entry| ("main", entry))
        .or_else(|| {
            table
                .get("refs/heads/master")
                .map(|entry| ("master", entry))
        });
    if let Some((short_name, entry)) = local_candidate {
        let remotes = cached_remotes(git, top, remotes_cache)?;
        if !remotes.iter().any(|remote| remote == "origin") {
            return Ok(Some(ResolvedRef {
                short_name: short_name.to_owned(),
                commit_sha: entry.commit_sha.clone(),
            }));
        }
    }
    Ok(None)
}

/// Resolves `requested` as a real local (`refs/heads/…`) or remote-tracking
/// (`refs/remotes/…`) branch ref from `table`, refusing tags, commit ids,
/// revision suffixes and `HEAD` symrefs. Only queries `git remote` on the rare
/// collision where both `refs/heads/<req>` and `refs/remotes/<req>` exist.
pub(super) fn select_requested_base(
    git: &Git,
    top: &Path,
    requested: &str,
    table: &BaseRefTable,
    remotes_cache: &mut Option<Vec<String>>,
) -> Result<Option<ResolvedRef>> {
    // An alias for another ref (`git symbolic-ref`) is not a branch of its own.
    let branch = |full_ref: &str| table.get(full_ref).filter(|entry| entry.symref.is_none());
    match requested_spec(requested) {
        RequestedSpec::Invalid => Ok(None),
        RequestedSpec::Fallback => verify_branch_ref(git, top, requested),
        RequestedSpec::Exact {
            short_name,
            full_ref,
        } => Ok(branch(&full_ref).map(|entry| ResolvedRef {
            short_name,
            commit_sha: entry.commit_sha.clone(),
        })),
        RequestedSpec::Slashed {
            short_name,
            local_ref,
            remote_ref,
        } => match (branch(&local_ref), branch(&remote_ref)) {
            (Some(local), None) => Ok(Some(ResolvedRef {
                short_name,
                commit_sha: local.commit_sha.clone(),
            })),
            (None, Some(remote)) => Ok(Some(ResolvedRef {
                short_name,
                commit_sha: remote.commit_sha.clone(),
            })),
            (None, None) => Ok(None),
            (Some(local), Some(remote)) => {
                let remotes = cached_remotes(git, top, remotes_cache)?;
                let starts_with_remote = remotes.iter().any(|remote_name| {
                    requested
                        .strip_prefix(remote_name.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
                });
                let chosen = if starts_with_remote { remote } else { local };
                Ok(Some(ResolvedRef {
                    short_name,
                    commit_sha: chosen.commit_sha.clone(),
                }))
            }
        },
    }
}

pub(super) fn merge_base_with_head(
    git: &Git,
    top: &Path,
    head_full: &str,
    target: &ResolvedRef,
) -> Result<Option<String>> {
    if head_full == target.commit_sha {
        return Ok(Some(head_full.to_owned()));
    }
    Ok(
        try_run_git(git, top, &["merge-base", head_full, &target.commit_sha])?
            .map(trimmed_utf8)
            .filter(|s| !s.is_empty()),
    )
}

pub(super) fn resolve_auto_base(git: &Git, top: &Path) -> Result<Option<(String, String)>> {
    let table = fetch_base_ref_table(git, top, None, true)?;
    let mut remotes_cache = None;
    let Some(chosen) = select_auto_base(git, top, &table, &mut remotes_cache)? else {
        return Ok(None);
    };
    let Some(merge_base) = try_run_git(git, top, &["merge-base", "HEAD", &chosen.commit_sha])?
    else {
        return Ok(None);
    };
    let merge_base = trimmed_utf8(merge_base);
    if merge_base.is_empty() {
        return Ok(None);
    }
    Ok(Some((chosen.short_name, merge_base)))
}

pub(crate) fn worktree_auto_base_with_deadline(
    files: &super::FilesService,
    top: &Path,
    deadline: Option<std::time::Instant>,
) -> Result<Option<String>> {
    if files.stopped_wsl_distro(top).is_some() {
        return Ok(None);
    }
    let git_lookup = files.git_lookup();
    let top_owned = top.to_path_buf();
    files
        .path_lookup
        .run_with_deadline(top, deadline, move |budget| {
            let op_deadline = std::time::Instant::now() + budget;
            let Some(git) = git_lookup.find_for(&top_owned) else {
                return Ok(None);
            };
            let git =
                git.with_timeout(op_deadline.saturating_duration_since(std::time::Instant::now()));
            Ok(resolve_auto_base(&git, &top_owned)?.map(|(name, _)| name))
        })
}

#[cfg(test)]
pub(crate) fn worktree_auto_base(files: &super::FilesService, top: &Path) -> Option<String> {
    worktree_auto_base_with_deadline(files, top, None)
        .ok()
        .flatten()
}

/// Fallback verifier for branch names containing glob metacharacters (`*`, `?`,
/// `[`) that cannot be passed literally as `git for-each-ref` patterns.
fn verify_branch_ref(git: &Git, top: &Path, requested: &str) -> Result<Option<ResolvedRef>> {
    if requested.is_empty()
        || requested.starts_with('-')
        || requested == "HEAD"
        || requested.bytes().any(|b| b <= 0x20 || b == 0x7f)
    {
        return Ok(None);
    }

    let mut candidates: Vec<(String, String)> = Vec::new();
    if let Some(short) = requested.strip_prefix("refs/heads/") {
        if !short.is_empty() {
            candidates.push((short.to_owned(), requested.to_owned()));
        }
    } else if let Some(short) = requested.strip_prefix("refs/remotes/") {
        if short.contains('/') && !short.ends_with("/HEAD") {
            candidates.push((short.to_owned(), requested.to_owned()));
        }
    } else if requested.starts_with("refs/") {
        return Ok(None);
    } else if requested.contains('/') && !requested.ends_with("/HEAD") {
        let remotes = list_remotes(git, top)?;
        let starts_with_remote = remotes.iter().any(|remote| {
            requested
                .strip_prefix(remote.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        });
        let local_candidate = (requested.to_owned(), format!("refs/heads/{requested}"));
        let remote_candidate = (requested.to_owned(), format!("refs/remotes/{requested}"));
        if starts_with_remote {
            candidates.push(remote_candidate);
            candidates.push(local_candidate);
        } else {
            candidates.push(local_candidate);
            candidates.push(remote_candidate);
        }
    } else if !requested.contains('/') {
        candidates.push((requested.to_owned(), format!("refs/heads/{requested}")));
    }

    for (short_name, full_ref) in candidates {
        let Some(sym) = try_run_git(
            git,
            top,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                "--symbolic-full-name",
                &full_ref,
            ],
        )?
        else {
            continue;
        };
        if trimmed_utf8(sym) != full_ref {
            continue;
        }
        let commit_query = format!("{full_ref}^{{commit}}");
        let Some(sha) = try_run_git(
            git,
            top,
            &["rev-parse", "--verify", "--quiet", &commit_query],
        )?
        else {
            continue;
        };
        let commit_sha = trimmed_utf8(sha);
        if !commit_sha.is_empty() {
            return Ok(Some(ResolvedRef {
                short_name,
                commit_sha,
            }));
        }
    }
    Ok(None)
}

pub(super) fn list_remotes(git: &Git, top: &Path) -> Result<Vec<String>> {
    let remotes = run_git(git, top, &["remote"])?;
    let text = String::from_utf8_lossy(&remotes);
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

pub(super) fn git_blob_size(git: &Git, top: &Path, oid: &str) -> Result<u64> {
    let raw = run_git(git, top, &["cat-file", "-s", oid])?;
    trimmed_utf8(raw)
        .parse::<u64>()
        .map_err(|error| Error::msg(format!("parse blob size for {oid}: {error}")))
}

pub(super) fn git_cat_blob(git: &Git, top: &Path, oid: &str) -> Result<Vec<u8>> {
    run_git(git, top, &["cat-file", "blob", oid])
}
