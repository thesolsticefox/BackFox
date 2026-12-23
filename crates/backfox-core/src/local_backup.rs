use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use chrono::Utc;
use flate2::Compression;
use flate2::write::GzEncoder;
use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;
use serde::{Deserialize, Serialize};
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

use crate::config::{LocalBackupConfig, LocalBackupFormat};
use crate::error::{BackFoxError, Result};
use crate::model::{LocalBackupSummary, Repository};

const MANIFEST_FILENAME: &str = ".backfox-manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ManifestEntry {
    size: u64,
    mtime_secs: i64,
    blake3: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct BackupManifest {
    version: u32,
    repo_name: String,
    #[serde(default)]
    format: LocalBackupFormat,
    #[serde(default)]
    archive_blake3: Option<String>,
    files: BTreeMap<String, ManifestEntry>,
}

/// Perform an independent local source-only backup of a local working-tree `repo`.
pub fn run_local_source_backup<F>(
    repo: &Repository,
    config: &LocalBackupConfig,
    cancel: Option<&AtomicBool>,
    on_stage: F,
) -> Result<LocalBackupSummary>
where
    F: FnMut(&str, f32),
{
    if repo.local_path.as_os_str().is_empty() || !repo.local_path.is_dir() {
        return Err(BackFoxError::LocalBackup(format!(
            "Repository '{}' has no local working tree to back up ({})",
            repo.name,
            repo.local_path.display()
        )));
    }

    run_local_source_backup_from_dir(repo, &repo.local_path, config, false, cancel, on_stage)
}

/// Run an independent local source-only backup from an arbitrary source directory (either the
/// repository's local working tree or a clean temporary checkout exported from a remote mirror).
///
/// Guarantees:
/// - Always excludes `.git` directory/file regardless of user pattern edits.
/// - Excludes configured build artifacts, caches, and unwanted glob patterns.
/// - Optionally honors `.gitignore`.
/// - Supports compressed `.tar.gz`, compressed `.zip`, or uncompressed incremental `Directory` output.
/// - Incremental: skips unchanged files / skips re-archiving when source files have not changed.
pub fn run_local_source_backup_from_dir<F>(
    repo: &Repository,
    source_dir: &Path,
    config: &LocalBackupConfig,
    compare_content_hash: bool,
    cancel: Option<&AtomicBool>,
    mut on_stage: F,
) -> Result<LocalBackupSummary>
where
    F: FnMut(&str, f32),
{
    if !source_dir.is_dir() {
        return Err(BackFoxError::LocalBackup(format!(
            "Source directory '{}' is not accessible for '{}'",
            source_dir.display(),
            repo.name
        )));
    }

    if config.destination_root.as_os_str().is_empty() {
        return Err(BackFoxError::LocalBackup(
            "Local backup destination root is not configured".to_string(),
        ));
    }

    let source_root = fs::canonicalize(source_dir).unwrap_or_else(|_| source_dir.to_path_buf());
    let slug = repo.gitlab_slug();
    let target_path = config.format.target_path(&config.destination_root, &slug);
    let target_resolved = resolve_canonical_path(&target_path);

    // Guard against backing up into a subdirectory of the source repository itself.
    if target_resolved.starts_with(&source_root) {
        return Err(BackFoxError::LocalBackup(format!(
            "Destination '{}' cannot be inside the source repository '{}'",
            target_path.display(),
            source_root.display()
        )));
    }

    fs::create_dir_all(&config.destination_root)?;

    let exclude_matcher = compile_exclusions(&config.exclude_patterns)?;
    on_stage("Scanning source files…", 0.12);

    let (mut candidate_files, files_excluded) =
        collect_source_files(&source_root, config, &exclude_matcher, cancel)?;
    candidate_files.sort_by(|a, b| a.1.cmp(&b.1));

    match config.format {
        LocalBackupFormat::Directory => run_directory_backup(
            repo,
            &target_path,
            &candidate_files,
            files_excluded,
            config,
            compare_content_hash,
            cancel,
            on_stage,
        ),
        LocalBackupFormat::TarGz | LocalBackupFormat::Zip => run_archive_backup(
            repo,
            &slug,
            &target_path,
            &candidate_files,
            files_excluded,
            config,
            compare_content_hash,
            cancel,
            on_stage,
        ),
    }
}

fn collect_source_files(
    source_root: &Path,
    config: &LocalBackupConfig,
    exclude_matcher: &GlobSet,
    cancel: Option<&AtomicBool>,
) -> Result<(Vec<(PathBuf, String)>, usize)> {
    let mut candidate_files: Vec<(PathBuf, String)> = Vec::new();
    let mut files_excluded: usize = 0;

    let mut walker = WalkBuilder::new(source_root);
    walker
        .hidden(false)
        .follow_links(false)
        .git_ignore(config.respect_gitignore)
        .git_global(false)
        .git_exclude(config.respect_gitignore)
        .parents(false)
        .filter_entry({
            let source_root = source_root.to_path_buf();
            let matcher = exclude_matcher.clone();
            move |entry| {
                let path = entry.path();
                if path == source_root {
                    return true;
                }
                let Ok(rel) = path.strip_prefix(&source_root) else {
                    return false;
                };
                !is_excluded(rel, &matcher)
            }
        });

    for entry_res in walker.build() {
        check_cancelled(cancel)?;
        let Ok(entry) = entry_res else {
            continue;
        };
        let path = entry.path();
        if path == source_root {
            continue;
        }
        let Ok(ft) = entry.file_type().ok_or(()) else {
            continue;
        };
        if ft.is_symlink() || !ft.is_file() {
            continue;
        }
        let Ok(rel) = path.strip_prefix(source_root) else {
            continue;
        };
        if is_excluded(rel, exclude_matcher) {
            files_excluded += 1;
            continue;
        }
        let rel_key = normalize_rel_path(rel);
        if rel_key == MANIFEST_FILENAME {
            continue;
        }
        candidate_files.push((path.to_path_buf(), rel_key));
    }

    Ok((candidate_files, files_excluded))
}

#[allow(clippy::too_many_arguments)]
fn run_archive_backup<F>(
    repo: &Repository,
    slug: &str,
    archive_path: &Path,
    candidate_files: &[(PathBuf, String)],
    files_excluded: usize,
    config: &LocalBackupConfig,
    compare_content_hash: bool,
    cancel: Option<&AtomicBool>,
    mut on_stage: F,
) -> Result<LocalBackupSummary>
where
    F: FnMut(&str, f32),
{
    let manifest_path = config
        .destination_root
        .join(format!(".{slug}.backfox.json"));
    let prev_manifest = load_manifest(&manifest_path);

    on_stage("Checking incremental changes…", 0.22);

    let mut new_files: BTreeMap<String, ManifestEntry> = BTreeMap::new();
    let mut changed_count = 0usize;
    let mut unchanged_count = 0usize;

    for (src_path, rel_key) in candidate_files {
        check_cancelled(cancel)?;
        let meta = fs::metadata(src_path)?;
        let size = meta.len();
        let mtime_secs = file_mtime_secs(&meta);

        let prev_match = prev_manifest.files.get(rel_key).and_then(|prev| {
            if prev.size != size {
                return None;
            }
            if compare_content_hash {
                let h = hash_file(src_path).ok()?;
                if h == prev.blake3 {
                    Some(ManifestEntry {
                        size,
                        mtime_secs,
                        blake3: h,
                    })
                } else {
                    None
                }
            } else if prev.mtime_secs == mtime_secs {
                Some(prev.clone())
            } else {
                None
            }
        });

        if let Some(entry) = prev_match {
            unchanged_count += 1;
            new_files.insert(rel_key.clone(), entry);
        } else {
            changed_count += 1;
            let blake3 = hash_file(src_path)?;
            new_files.insert(
                rel_key.clone(),
                ManifestEntry {
                    size,
                    mtime_secs,
                    blake3,
                },
            );
        }
    }

    let removed_count = prev_manifest
        .files
        .keys()
        .filter(|k| !new_files.contains_key(*k))
        .count();

    let archive_intact = archive_path.is_file()
        && prev_manifest.format == config.format
        && prev_manifest
            .archive_blake3
            .as_deref()
            .is_some_and(|expected| {
                if config.verify_hashes {
                    hash_file(archive_path)
                        .map(|h| h == expected)
                        .unwrap_or(false)
                } else {
                    true
                }
            });

    if changed_count == 0 && removed_count == 0 && archive_intact {
        let archive_bytes = fs::metadata(archive_path).map(|m| m.len()).unwrap_or(0);
        on_stage("Archive already up to date (unchanged)", 1.0);
        return Ok(LocalBackupSummary {
            completed_at: Utc::now(),
            destination: archive_path.to_path_buf(),
            files_copied: 0,
            files_unchanged: unchanged_count,
            files_removed: 0,
            files_excluded,
            total_bytes: archive_bytes,
            verified: config.verify_hashes,
        });
    }

    let tmp_archive = config.destination_root.join(format!(
        ".{slug}.{}.tmp.{}",
        match config.format {
            LocalBackupFormat::TarGz => "tar.gz",
            LocalBackupFormat::Zip => "zip",
            LocalBackupFormat::Directory => "dir",
        },
        uuid::Uuid::new_v4()
    ));

    on_stage(
        &format!(
            "Compressing {} source file(s) into {}…",
            candidate_files.len(),
            config.format.label()
        ),
        0.38,
    );

    let write_res = match config.format {
        LocalBackupFormat::TarGz => {
            write_tar_gz(&tmp_archive, slug, candidate_files, cancel, &mut on_stage)
        }
        LocalBackupFormat::Zip => {
            write_zip(&tmp_archive, slug, candidate_files, cancel, &mut on_stage)
        }
        LocalBackupFormat::Directory => unreachable!(),
    };

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_archive);
        return Err(err);
    }

    on_stage("Verifying compressed archive…", 0.90);
    let archive_hash = hash_file(&tmp_archive)?;
    fs::rename(&tmp_archive, archive_path)?;

    if config.verify_hashes {
        let final_hash = hash_file(archive_path)?;
        if final_hash != archive_hash {
            return Err(BackFoxError::VerificationFailed(format!(
                "BLAKE3 checksum mismatch for archive '{}'",
                archive_path.display()
            )));
        }
    }

    let archive_bytes = fs::metadata(archive_path).map(|m| m.len()).unwrap_or(0);
    let new_manifest = BackupManifest {
        version: 2,
        repo_name: repo.name.clone(),
        format: config.format,
        archive_blake3: Some(archive_hash),
        files: new_files,
    };
    save_manifest(&manifest_path, &new_manifest)?;

    on_stage("Compressed source backup verified", 1.0);

    Ok(LocalBackupSummary {
        completed_at: Utc::now(),
        destination: archive_path.to_path_buf(),
        files_copied: changed_count.max(if archive_intact {
            0
        } else {
            candidate_files.len()
        }),
        files_unchanged: if archive_intact { unchanged_count } else { 0 },
        files_removed: removed_count,
        files_excluded,
        total_bytes: archive_bytes,
        verified: config.verify_hashes,
    })
}

fn write_tar_gz<F>(
    tmp_path: &Path,
    top_dir: &str,
    files: &[(PathBuf, String)],
    cancel: Option<&AtomicBool>,
    on_stage: &mut F,
) -> Result<()>
where
    F: FnMut(&str, f32),
{
    let out_file = File::create(tmp_path)?;
    let encoder = GzEncoder::new(out_file, Compression::default());
    let mut builder = tar::Builder::new(encoder);
    let total = files.len().max(1);

    for (idx, (src_path, rel_key)) in files.iter().enumerate() {
        check_cancelled(cancel)?;
        let archive_rel = format!("{top_dir}/{rel_key}");
        builder.append_path_with_name(src_path, &archive_rel)?;
        if idx.is_multiple_of(32) {
            let pct = 0.38 + 0.48 * ((idx + 1) as f32 / total as f32);
            on_stage(
                &format!("Archiving {}/{} files…", idx + 1, files.len()),
                pct,
            );
        }
    }

    let encoder = builder.into_inner()?;
    let mut out_file = encoder.finish()?;
    out_file.flush()?;
    Ok(())
}

fn write_zip<F>(
    tmp_path: &Path,
    top_dir: &str,
    files: &[(PathBuf, String)],
    cancel: Option<&AtomicBool>,
    on_stage: &mut F,
) -> Result<()>
where
    F: FnMut(&str, f32),
{
    let out_file = File::create(tmp_path)?;
    let mut writer = zip::ZipWriter::new(out_file);
    let total = files.len().max(1);
    let mut buf = [0u8; 64 * 1024];

    for (idx, (src_path, rel_key)) in files.iter().enumerate() {
        check_cancelled(cancel)?;
        #[allow(unused_mut)]
        let mut options =
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = fs::metadata(src_path) {
                options = options.unix_permissions(meta.permissions().mode() & 0o777);
            }
        }
        let archive_rel = format!("{top_dir}/{rel_key}");
        writer
            .start_file(&archive_rel, options)
            .map_err(|e| BackFoxError::LocalBackup(format!("ZIP write error: {e}")))?;

        let mut reader = File::open(src_path)?;
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
        }

        if idx.is_multiple_of(32) {
            let pct = 0.38 + 0.48 * ((idx + 1) as f32 / total as f32);
            on_stage(
                &format!("Compressing {}/{} files…", idx + 1, files.len()),
                pct,
            );
        }
    }

    let mut out_file = writer
        .finish()
        .map_err(|e| BackFoxError::LocalBackup(format!("ZIP finalize error: {e}")))?;
    out_file.flush()?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_directory_backup<F>(
    repo: &Repository,
    dest_root: &Path,
    candidate_files: &[(PathBuf, String)],
    files_excluded: usize,
    config: &LocalBackupConfig,
    compare_content_hash: bool,
    cancel: Option<&AtomicBool>,
    mut on_stage: F,
) -> Result<LocalBackupSummary>
where
    F: FnMut(&str, f32),
{
    fs::create_dir_all(dest_root)?;
    let manifest_path = dest_root.join(MANIFEST_FILENAME);
    let prev_manifest = load_manifest(&manifest_path);

    let total_candidates = candidate_files.len().max(1);
    let mut new_manifest = BackupManifest {
        version: 2,
        repo_name: repo.name.clone(),
        format: LocalBackupFormat::Directory,
        archive_blake3: None,
        files: BTreeMap::new(),
    };
    let mut seen_rel_paths: HashSet<String> = HashSet::with_capacity(candidate_files.len());

    let mut files_copied = 0usize;
    let mut files_unchanged = 0usize;
    let mut total_bytes = 0u64;

    on_stage(
        &format!("Syncing {} source file(s)…", candidate_files.len()),
        0.30,
    );

    for (idx, (src_path, rel_key)) in candidate_files.iter().enumerate() {
        check_cancelled(cancel)?;
        seen_rel_paths.insert(rel_key.clone());

        let meta = fs::metadata(src_path)?;
        let size = meta.len();
        let mtime_secs = file_mtime_secs(&meta);
        let dest_path = dest_root.join(rel_key);

        let unchanged = prev_manifest.files.get(rel_key).is_some_and(|prev| {
            if prev.size != size
                || !dest_path.is_file()
                || !fs::metadata(&dest_path)
                    .map(|m| m.len() == size)
                    .unwrap_or(false)
            {
                return false;
            }
            if compare_content_hash {
                hash_file(src_path)
                    .map(|h| h == prev.blake3)
                    .unwrap_or(false)
            } else {
                prev.mtime_secs == mtime_secs
            }
        });

        if unchanged {
            if let Some(prev) = prev_manifest.files.get(rel_key) {
                new_manifest.files.insert(rel_key.clone(), prev.clone());
            }
            files_unchanged += 1;
            total_bytes = total_bytes.saturating_add(size);
        } else {
            if let Some(parent) = dest_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let src_hash = copy_and_hash(src_path, &dest_path)?;
            if config.verify_hashes {
                let dst_hash = hash_file(&dest_path)?;
                if dst_hash != src_hash {
                    return Err(BackFoxError::VerificationFailed(format!(
                        "BLAKE3 checksum mismatch after copying '{rel_key}'"
                    )));
                }
            }
            new_manifest.files.insert(
                rel_key.clone(),
                ManifestEntry {
                    size,
                    mtime_secs,
                    blake3: src_hash,
                },
            );
            files_copied += 1;
            total_bytes = total_bytes.saturating_add(size);
        }

        if idx.is_multiple_of(32) {
            let pct = 0.30 + 0.58 * ((idx + 1) as f32 / total_candidates as f32);
            on_stage(
                &format!("Processed {}/{} files…", idx + 1, candidate_files.len()),
                pct,
            );
        }
    }

    let mut files_removed = 0usize;
    if config.prune_deleted {
        on_stage("Pruning deleted source files…", 0.90);
        for old_rel in prev_manifest.files.keys() {
            if !seen_rel_paths.contains(old_rel) {
                let old_path = dest_root.join(old_rel);
                if old_path.is_file() && fs::remove_file(&old_path).is_ok() {
                    files_removed += 1;
                    cleanup_empty_parents(old_path.parent(), dest_root);
                }
            }
        }
    }

    save_manifest(&manifest_path, &new_manifest)?;
    on_stage("Local source backup verified", 1.0);

    Ok(LocalBackupSummary {
        completed_at: Utc::now(),
        destination: dest_root.to_path_buf(),
        files_copied,
        files_unchanged,
        files_removed,
        files_excluded,
        total_bytes,
        verified: config.verify_hashes,
    })
}

fn file_mtime_secs(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn compile_exclusions(patterns: &[String]) -> Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    // Hard-enforce `.git` exclusion even if removed from config.
    builder.add(Glob::new(".git").unwrap());
    builder.add(Glob::new(".git/**").unwrap());
    builder.add(Glob::new("**/.git").unwrap());
    builder.add(Glob::new("**/.git/**").unwrap());

    for raw in patterns {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let glob = Glob::new(trimmed).map_err(|e| {
            BackFoxError::LocalBackup(format!("Invalid exclusion pattern '{trimmed}': {e}"))
        })?;
        builder.add(glob);
        if !trimmed.contains('/') {
            if let Ok(nested) = Glob::new(&format!("**/{trimmed}")) {
                builder.add(nested);
            }
            if let Ok(nested_dir) = Glob::new(&format!("**/{trimmed}/**")) {
                builder.add(nested_dir);
            }
        }
    }
    builder
        .build()
        .map_err(|e| BackFoxError::LocalBackup(format!("Failed to build exclusion rules: {e}")))
}

fn is_excluded(rel: &Path, matcher: &GlobSet) -> bool {
    for comp in rel.components() {
        if comp.as_os_str() == ".git" {
            return true;
        }
    }
    matcher.is_match(rel)
}

fn normalize_rel_path(rel: &Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn copy_and_hash(src: &Path, dst: &Path) -> Result<String> {
    let mut reader = File::open(src)?;
    let mut writer = File::create(dst)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        writer.write_all(&buf[..n])?;
    }
    writer.flush()?;
    Ok(hasher.finalize().to_hex().to_string())
}

fn hash_file(path: &Path) -> Result<String> {
    let mut reader = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

fn load_manifest(path: &Path) -> BackupManifest {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_manifest(path: &Path, manifest: &BackupManifest) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(manifest)
        .map_err(|e| BackFoxError::LocalBackup(format!("Failed to write manifest: {e}")))?;
    fs::write(path, bytes)?;
    Ok(())
}

fn cleanup_empty_parents(mut dir: Option<&Path>, stop_at: &Path) {
    while let Some(d) = dir {
        if d == stop_at || !d.starts_with(stop_at) {
            break;
        }
        let is_empty = fs::read_dir(d)
            .map(|mut it| it.next().is_none())
            .unwrap_or(false);
        if is_empty {
            let _ = fs::remove_dir(d);
            dir = d.parent();
        } else {
            break;
        }
    }
}

fn resolve_canonical_path(path: &Path) -> PathBuf {
    let mut existing = path.to_path_buf();
    let mut missing = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            break;
        };
        missing.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            break;
        };
        existing = parent.to_path_buf();
    }
    let mut resolved = fs::canonicalize(&existing).unwrap_or(existing);
    for seg in missing.into_iter().rev() {
        resolved.push(seg);
    }
    resolved
}

fn check_cancelled(cancel: Option<&AtomicBool>) -> Result<()> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        Err(BackFoxError::Cancelled)
    } else {
        Ok(())
    }
}

// Keep io::Error conversion ergonomic if needed.
#[allow(dead_code)]
fn _assert_io_error(_: io::Error) {}
