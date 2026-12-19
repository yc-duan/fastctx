//! A release someone asked from elsewhere that this machine update to, when
//! an application carries its World program (`world-upgrade.md`, 别的机器的
//! 更新). The application here takes it once it is open, as an automatic
//! update would. Closed on Windows, the node installs it: it brings the
//! installer here, runs it silently for this user, and hands the World
//! program the new application carries to the renewal. Elsewhere it waits
//! for the application to be opened.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use fastctx_types::update::{Failed, FailureReason, Fetching, Manifest, Problem, Via};

use super::{AskedFile, Asker, dir, keep};
use crate::Node;

/// The interfaces open on this machine now.
static OPEN: AtomicUsize = AtomicUsize::new(0);
static INSTALLING_NOW: AtomicBool = AtomicBool::new(false);
struct Installing;
impl Drop for Installing {
    fn drop(&mut self) {
        INSTALLING_NOW.store(false, Ordering::Release);
    }
}
pub(super) fn busy() -> bool {
    INSTALLING_NOW.load(Ordering::Acquire)
}

/// An interface open on this machine, while it is.
pub(crate) struct Open(Arc<crate::topics::Topics>);

impl Open {
    pub(crate) fn new(node: &Node) -> Self {
        if OPEN.fetch_add(1, Ordering::Relaxed) == 0 {
            node.topics.changed(fastctx_types::topics::UPDATE);
        }
        Self(node.topics.clone())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        if OPEN.fetch_sub(1, Ordering::Relaxed) == 1 {
            self.0.changed(fastctx_types::topics::UPDATE);
        }
    }
}

/// Whether an interface on this machine is open now.
pub(crate) fn open() -> bool {
    OPEN.load(Ordering::Relaxed) > 0
}

/// A running interface installs its own updates. A kernel repair or a
/// repair of the installed version still belongs to the detached controller.
pub(super) fn handles(app: Option<&fastctx_types::update::App>, failed: &Failed) -> bool {
    app.is_some_and(|app| {
        app.target == failed.target
            && fastctx_types::kernel::later(&failed.version, &app.version)
            && !matches!(
                failed.reason,
                Some(FailureReason::NoPackage | FailureReason::Withdrawn | FailureReason::NotNewer)
            )
    })
}

/// What is kept of a release the application here is to take.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Take {
    pub version: String,
    #[serde(default)]
    pub manifest: Option<Manifest>,
    #[serde(default)]
    pub origin: Option<super::schedule::Origin>,
}

/// `asker` asks that the application here update to `manifest`, which is
/// newer than it: kept for it to take, and installed now on Windows when it
/// is closed.
pub(super) fn ask(node: &Arc<Node>, manifest: Manifest, asker: Asker, app: &str) -> Result<(), String> {
    super::withdrawal::check(node, &manifest.version).map_err(|problem| problem.why)?;
    let origin = super::schedule::Origin::from_asker(&asker);
    if super::schedule::withdrawn(node, &manifest.version, origin.as_ref()) {
        return Ok(());
    }
    let installing = if !open() && cfg!(windows) {
        if INSTALLING_NOW.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
            if node.updates.held.lock().take.as_deref() == Some(&manifest.version) {
                return Ok(());
            }
            return Err("the application is already being installed".to_string());
        }
        Some(Installing)
    } else {
        None
    };
    {
        let mut held = node.updates.held.lock();
        let origin =
            origin.or_else(|| (held.take.as_deref() == Some(&manifest.version)).then(|| held.origin.clone()).flatten());
        let asked = AskedFile { by: asker.by, from: env!("CARGO_PKG_VERSION").to_string(), hub: asker.hub };
        keep(node, "asked.json", &asked).map_err(|error| format!("keeping who asked for the update: {error}"))?;
        keep(
            node,
            "take.json",
            &Take { version: manifest.version.clone(), manifest: Some(manifest.clone()), origin: origin.clone() },
        )
        .map_err(|error| format!("keeping the release asked for: {error}"))?;
        held.take = Some(manifest.version.clone());
        held.origin = origin;
        held.chosen = Some(manifest.clone());
        held.activity = None;
    }
    node.topics.changed(fastctx_types::topics::UPDATE);
    super::report(node);
    let Some(installing) = installing else { return Ok(()) };
    let node = node.clone();
    let target = app.to_string();
    fastctx_platform::task::spawn(async move {
        let _installing = installing;
        if let Err(why) = install(&node, &manifest, &target).await {
            node.log.line(format_args!("installing Fastctx {} while it was closed: {why}", manifest.version));
            super::retry::failed(
                &node,
                Failed { version: manifest.version.clone(), target, why: why.why, reason: Some(why.reason) },
            );
        }
        super::report(&node);
    });
    Ok(())
}

/// The application here says it is `version`: a release asked for that it
/// is, or passes, is taken.
pub(super) fn took(node: &Node, version: &str) {
    if fastctx_types::update::release(env!("CARGO_PKG_VERSION")) >= fastctx_types::update::release(version) {
        super::retry::complete(node, version);
    }
    let mut held = node.updates.held.lock();
    let taken = held
        .take
        .as_deref()
        .is_some_and(|take| fastctx_types::update::release(version) >= fastctx_types::update::release(take));
    if taken {
        held.take = None;
        held.origin = None;
        drop(held);
        node.topics.changed(fastctx_types::topics::UPDATE);
        let _ = fastctx_platform::disk::remove_file(dir(node).join("take.json"));
    }
}

/// Brings the application's installer of `manifest` for `target` here, runs
/// it for this user without a word, and stages the World program the new
/// application carries.
async fn install(node: &Arc<Node>, manifest: &Manifest, target: &str) -> Result<(), Problem> {
    let program = node.updates.held.lock().program.clone();
    let program = program.ok_or("the application here never said where it keeps the World program it carries")?;
    {
        let mut held = node.updates.held.lock();
        if held.fetching.is_some() {
            return Err("a package is on its way here already".into());
        }
        held.activity = None;
        held.fetching = Some(Fetching {
            version: manifest.version.clone(),
            target: target.to_string(),
            via: Via::Github,
            received: 0,
            total: None,
        });
    }
    node.topics.changed(fastctx_types::topics::UPDATE);
    let brought = super::bring(node, manifest, target).await;
    node.updates.held.lock().fetching = None;
    node.topics.changed(fastctx_types::topics::UPDATE);
    let installer = brought?;
    let origin = node.updates.held.lock().origin.clone();
    if !signed_in(node, manifest, origin.as_ref()).await? {
        return Ok(());
    }
    super::withdrawal::check(node, &manifest.version)?;
    if open() || super::schedule::withdrawn(node, &manifest.version, origin.as_ref()) {
        return Ok(());
    }
    node.updates.held.lock().activity =
        Some(fastctx_types::update::Stage::Installing { version: manifest.version.clone() });
    node.topics.changed(fastctx_types::topics::UPDATE);
    super::report(node);
    let installed = run_installer(&installer, &node.root, manifest, target).await;
    node.updates.held.lock().activity = None;
    node.topics.changed(fastctx_types::topics::UPDATE);
    installed?;
    let inspecting = program.clone();
    let build = fastctx_platform::task::spawn_blocking(move || fastctx_install::program::inspect(&inspecting))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    if build.version != manifest.version {
        return Err(Problem::new(
            FailureReason::Other,
            format!("the installer left World {} instead of {}", build.version, manifest.version),
        ));
    }
    // Keep the kernel handover before acknowledging the application's version.
    // If staging fails, the existing take remains eligible for another attempt.
    let (root, staged) = (node.root.clone(), program.clone());
    let plan = fastctx_platform::task::spawn_blocking(move || fastctx_install::renewal::stage(&root, &staged, None))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    {
        let mut held = node.updates.held.lock();
        let mut app = held.app.clone().ok_or("the application's identity disappeared")?;
        app.version = manifest.version.clone();
        let file = super::AppFile {
            app: app.clone(),
            carried: held.carried.clone(),
            program: held.program.clone(),
            executable: held.app_executable.clone(),
        };
        keep(node, "app.json", &file).map_err(|e| Problem::new(FailureReason::Disk, e.to_string()))?;
        held.app = Some(app);
    }
    node.topics.changed(fastctx_types::topics::UPDATE);
    if plan.phase != fastctx_types::renewal::Phase::Complete {
        let root = node.root.clone();
        fastctx_platform::task::spawn_blocking(move || fastctx_install::renewal::request(&root, true))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?;
    }
    took(node, &manifest.version);
    node.log.line(format_args!(
        "installed Fastctx {} while it was closed; its World program takes over once the turns under way end",
        manifest.version
    ));
    Ok(())
}

/// How often a machine no one is signed in to is looked at again.
#[cfg(windows)]
const SIGN_IN_LOOK: std::time::Duration = std::time::Duration::from_secs(30);

/// Waits until this user is signed in: the installer runs in a session of
/// theirs (`fastctx_install::interactive`), and with no one signed in it
/// would only fail and wait hours for its next try (review 6.8). Asked every
/// half minute, so it installs within one of their signing in; false when
/// the application opened meanwhile, which updates itself, or the update
/// was withdrawn.
async fn signed_in(
    node: &Arc<Node>,
    manifest: &Manifest,
    origin: Option<&super::schedule::Origin>,
) -> Result<bool, Problem> {
    #[cfg(windows)]
    {
        let mut waiting = false;
        loop {
            let signed_in = fastctx_platform::task::spawn_blocking(fastctx_install::interactive::signed_in)
                .await
                .map_err(|e| format!("joining the sign-in check: {e}"))?
                .map_err(|e| Problem::new(FailureReason::Installer { code: None }, format!("{e:#}")))?;
            if signed_in || open() || super::schedule::withdrawn(node, &manifest.version, origin) {
                if waiting {
                    node.updates.held.lock().activity = None;
                    node.topics.changed(fastctx_types::topics::UPDATE);
                    super::report(node);
                }
                return Ok(signed_in && !open());
            }
            if !waiting {
                waiting = true;
                node.updates.held.lock().activity =
                    Some(fastctx_types::update::Stage::WaitingSignIn { version: manifest.version.clone() });
                node.topics.changed(fastctx_types::topics::UPDATE);
                super::retry::give_back(node, &manifest.version);
                super::report(node);
            }
            tokio::time::sleep(SIGN_IN_LOOK).await;
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (node, manifest, origin);
        Ok(true)
    }
}

/// Runs the installer silently, for this user alone, to its end.
async fn run_installer(installer: &Path, root: &Path, manifest: &Manifest, target: &str) -> Result<(), Problem> {
    #[cfg(windows)]
    {
        let signature = manifest.package(target).ok_or("manifest has no application installer")?.signature.clone();
        let (root, installer, version) = (root.to_owned(), installer.to_owned(), manifest.version.clone());
        fastctx_platform::task::spawn_blocking(move || {
            let _application = fastctx_install::repair::application::lock(&root)?;
            fastctx_install::interactive::install(&root, &installer, &signature, &version, false)
        })
        .await
        .map_err(|e| format!("joining application installer worker: {e}"))?
        .map_err(|e| Problem::new(FailureReason::Installer { code: None }, format!("{e:#}")))
    }
    #[cfg(not(windows))]
    {
        let _ = (installer, root, manifest, target);
        Err("closed-application installation is supported only on Windows".into())
    }
}
