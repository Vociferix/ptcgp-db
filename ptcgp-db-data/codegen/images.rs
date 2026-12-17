//! Image URLs, pinned to the `ptcgp-images` submodule's commit and tagged with each file's
//! content hash.
//!
//! Every URL points jsDelivr at the exact commit the submodule is checked out at, so the CDN
//! always serves the files this build was made against. A movable ref such as `@latest` is not
//! safe: jsDelivr stores a version's files permanently on first request, so a file changed after
//! that is never served again.
//!
//! Each URL also carries the file's Git blob hash as its fragment (`…/001.png#<hash>`). Browsers
//! never send a fragment, so the CDN request is unaffected, but the app keys its local image
//! cache on it: an image whose content did not change between two builds keeps its hash, and is
//! served from the cache even though its URL now names a newer commit.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// The submodule, relative to the package root (the build script's working directory).
const REPO_DIR: &str = "ptcgp-images";

/// jsDelivr's address for the image repository, without a version.
const CDN_BASE: &str = "https://cdn.jsdelivr.net/gh/Vociferix/ptcgp-images";

/// Hex digits of the blob hash kept in each URL. 64 bits is ample to tell a few thousand files
/// apart, and keeps the generated URLs short.
const HASH_LEN: usize = 16;

/// A file in the image repository.
struct Blob {
    hash: String,
    bytes: u32,
}

/// The image repository as of its checked-out commit.
pub struct ImageRepo {
    commit: String,
    /// Repository-relative path → blob.
    blobs: HashMap<String, Blob>,
    /// Every URL handed out for a file that exists, with its size: the images the data
    /// references.
    used: RefCell<BTreeMap<String, u32>>,
}

impl ImageRepo {
    /// Reads the submodule's commit and file listing with `git`.
    ///
    /// Uses the commit (`HEAD`), not the working tree: the CDN can only serve committed files.
    /// The commit must also be pushed, or jsDelivr cannot find it.
    pub fn load() -> Result<Self> {
        let commit = git(&["rev-parse", "HEAD"])?.trim().to_string();

        // `-z` entries: "<mode> <type> <hash> <size>\t<path>\0", size space-padded.
        let listing = git(&["ls-tree", "-r", "-l", "-z", "HEAD"])?;
        let mut blobs = HashMap::new();
        for entry in listing.split('\0').filter(|e| !e.is_empty()) {
            let Some((meta, path)) = entry.split_once('\t') else {
                bail!("unexpected ls-tree entry: {entry:?}");
            };
            let mut fields = meta.split_whitespace();
            let (Some(_mode), Some(kind), Some(hash), Some(size)) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                bail!("unexpected ls-tree entry: {entry:?}");
            };
            if kind != "blob" {
                continue;
            }
            let bytes = size
                .parse()
                .with_context(|| format!("bad size in ls-tree entry: {entry:?}"))?;
            let hash = hash.get(..HASH_LEN).unwrap_or(hash).to_string();
            blobs.insert(path.to_string(), Blob { hash, bytes });
        }

        rerun_on_commit_change()?;

        Ok(Self {
            commit,
            blobs,
            used: RefCell::new(BTreeMap::new()),
        })
    }

    /// The URL for an image, given its path from the package root (`ptcgp-images/…`).
    ///
    /// A path the repository has no file for still gets a commit-pinned URL, but no hash, and is
    /// left out of [`Self::used`]. Some images are referenced before anyone has added them.
    pub fn url(&self, path: &str) -> String {
        let rel = path.strip_prefix("ptcgp-images/").unwrap_or(path);
        let Some(blob) = self.blobs.get(rel) else {
            return format!("{CDN_BASE}@{}/{rel}", self.commit);
        };
        let url = format!("{CDN_BASE}@{}/{rel}#{}", self.commit, blob.hash);
        self.used.borrow_mut().insert(url.clone(), blob.bytes);
        url
    }

    /// Every existing image [`Self::url`] has been asked for so far, with its size in bytes,
    /// sorted by URL.
    pub fn used(&self) -> Vec<(String, u32)> {
        self.used
            .borrow()
            .iter()
            .map(|(url, bytes)| (url.clone(), *bytes))
            .collect()
    }
}

/// Runs `git` in the image submodule and returns its standard output.
fn git(args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(REPO_DIR)
        .args(args)
        .output()
        .context("failed to run git; it is needed to read the ptcgp-images submodule")?;
    if !output.status.success() {
        bail!(
            "`git {}` failed in {REPO_DIR} (is the submodule checked out?): {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    String::from_utf8(output.stdout).context("git output was not UTF-8")
}

/// Has Cargo re-run the build script when the submodule moves to another commit.
///
/// That is a change to its `HEAD` file when detached (how a submodule update leaves it), or to
/// the branch it names otherwise. Only existing files are named: Cargo treats a missing one as
/// always changed and would rebuild every time.
fn rerun_on_commit_change() -> Result<()> {
    let git_dir = git(&["rev-parse", "--absolute-git-dir"])?;
    let git_dir = Path::new(git_dir.trim());
    let mut watch = vec![git_dir.join("HEAD"), git_dir.join("packed-refs")];
    if let Ok(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watch.push(git_dir.join(branch.trim()));
    }
    for path in watch.iter().filter(|p| p.exists()) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    Ok(())
}
