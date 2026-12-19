use clap::{Args, Subcommand};
use fastctx_install::uninstall::Installation;
use fastctx_types::uninstall::{Event, Result as Outcome};
use std::io::Write as _;
use std::path::PathBuf;

#[derive(Args)]
pub struct Options {
    /// Include local data, logins and any hub hosted on this computer.
    #[arg(long)]
    everything: bool,
    /// Print the plan as JSON or stream one JSON object for each result.
    #[arg(long)]
    json: bool,
    /// The list of local changes approved by the application.
    #[arg(long, hide = true)]
    reviewed: Option<String>,
    /// Package-owned data directories, passed only by the graphical shell.
    #[arg(long, hide = true)]
    application_dir: Vec<PathBuf>,
    #[arg(long, hide = true)]
    application: Option<PathBuf>,
    #[arg(long, hide = true)]
    application_image: Option<PathBuf>,
    #[arg(long, hide = true)]
    application_process: Option<String>,
    #[arg(long, hide = true)]
    application_control: Option<PathBuf>,
    #[arg(long, hide = true)]
    graphical: bool,
    /// The membership whose hub took this machine off and asked for this
    /// removal, passed only by the node: what is left undone is told it.
    #[arg(long, hide = true)]
    after_removal: Option<PathBuf>,
}

#[derive(Subcommand)]
pub enum Uninstall {
    /// Read the installation and report every intended step; changes nothing.
    Plan(Options),
    /// Remove the local World's programs and connections, retaining data unless requested.
    Run(Options),
    #[command(hide = true)]
    Worker {
        #[arg(long)]
        request: PathBuf,
    },
    #[command(hide = true)]
    System {
        #[arg(long)]
        request: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        control: PathBuf,
        #[arg(long)]
        controller: String,
    },
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    Package,
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    Application {
        #[arg(long)]
        image: PathBuf,
        #[arg(long)]
        process: String,
        #[arg(long)]
        temporary: PathBuf,
        #[arg(long)]
        data: Vec<PathBuf>,
    },
    /// Removes the macOS application bundle once the application exited.
    #[cfg(target_os = "macos")]
    #[command(hide = true)]
    Bundle {
        #[arg(long)]
        bundle: PathBuf,
        #[arg(long)]
        process: String,
        #[arg(long)]
        temporary: PathBuf,
        #[arg(long)]
        data: Vec<PathBuf>,
    },
    #[command(hide = true)]
    ApplicationFinish,
}

pub fn run(command: Uninstall) -> anyhow::Result<()> {
    match command {
        Uninstall::ApplicationFinish => fastctx_uninstall::finish_application(&fastctx_platform::fastctx_root()?),
        #[cfg(target_os = "linux")]
        Uninstall::Package => fastctx_uninstall::package::before_remove(),
        #[cfg(target_os = "linux")]
        Uninstall::Application { image, process, temporary, data } => tokio::runtime::Runtime::new()?.block_on(
            fastctx_uninstall::package::remove_image(&image, &serde_json::from_str(&process)?, &temporary, data),
        ),
        #[cfg(target_os = "macos")]
        Uninstall::Bundle { bundle, process, temporary, data } => tokio::runtime::Runtime::new()?.block_on(
            fastctx_uninstall::bundle::remove_bundle(&bundle, &serde_json::from_str(&process)?, &temporary, data),
        ),
        Uninstall::System { request, output, control, controller } => {
            let request: fastctx_uninstall::Request = serde_json::from_slice(&std::fs::read(request)?)?;
            let controller = serde_json::from_str(&controller)?;
            tokio::runtime::Runtime::new()?.block_on(fastctx_uninstall::system_worker(
                &request,
                &output,
                &control,
                &controller,
            ))
        }
        Uninstall::Plan(options) => {
            let request = request(&options)?;
            if options.json {
                println!("{}", serde_json::to_string(&request.plan)?);
            } else {
                for step in request.plan.steps {
                    println!(
                        "{}: {} ({}){}",
                        step.id,
                        step.what,
                        step.location.unwrap_or_default(),
                        if step.admin { " [administrator]" } else { "" }
                    );
                }
                for item in request.plan.keeps {
                    println!("Keep: {} ({})", item.what, item.location.unwrap_or_default());
                }
            }
            Ok(())
        }
        Uninstall::Run(options) => {
            let request = request(&options)?;
            if let Some(reviewed) = &options.reviewed {
                anyhow::ensure!(request.plan.fingerprint()? == *reviewed, "the removal list changed; review it again");
            }
            match &options.after_removal {
                Some(membership) => fastctx_uninstall::after_removal(&request, membership),
                None if options.json => fastctx_uninstall::run_outside(&request),
                None => run_told(&request),
            }
        }
        Uninstall::Worker { request } => {
            let request = fastctx_uninstall::read_request(&request)?;
            tokio::runtime::Runtime::new()?.block_on(fastctx_uninstall::run(request, |event| {
                println!("{}", serde_json::to_string(&event).expect("uninstall events serialize"));
                if let Err(error) = std::io::stdout().flush() {
                    eprintln!("uninstall progress could not be displayed: {error}");
                }
            }))
        }
    }
}

/// Takes Fastctx off this computer once its terminal interface closed for
/// it (`fastctx ui`, 卸载), as `fastctx uninstall run` does: the removal ends
/// every Fastctx program here, the interface among them.
pub fn after_interface(reviewed: &fastctx_types::uninstall::Plan) -> anyhow::Result<()> {
    let options = Options {
        everything: reviewed.everything,
        reviewed: None,
        json: false,
        application_dir: Vec::new(),
        application: None,
        application_image: None,
        application_process: None,
        application_control: None,
        graphical: false,
        after_removal: None,
    };
    let current = request(&options)?;
    anyhow::ensure!(&current.plan == reviewed, "the removal list changed; review it again");
    run_told(&current)
}

/// Runs the removal outside the installation, saying each step as it goes.
fn run_told(request: &fastctx_uninstall::Request) -> anyhow::Result<()> {
    let named = |step: &str| match request.plan.steps.iter().find(|item| item.id == step) {
        Some(item) => match &item.location {
            Some(location) => format!("{} ({location})", item.what),
            None => item.what.clone(),
        },
        None => step.to_string(),
    };
    fastctx_uninstall::run_outside_reading(request, &mut |line| match serde_json::from_str::<Event>(line) {
        Ok(Event::Step { step, result, why }) => {
            let how = match result {
                Outcome::Done => "removed",
                Outcome::Failed => "failed",
                Outcome::Skipped => "skipped",
            };
            match why {
                Some(why) => println!("{how:<8} {}: {why}", named(&step)),
                None => println!("{how:<8} {}", named(&step)),
            }
        }
        Ok(Event::Finished { left }) if left.is_empty() => println!("Fastctx is removed from this computer"),
        Ok(Event::Finished { left }) => {
            println!("left in place:");
            for item in left {
                match item.location {
                    Some(location) => println!("  {} ({location}): {}", item.what, item.why),
                    None => println!("  {}: {}", item.what, item.why),
                }
            }
        }
        Err(_) => println!("{line}"),
    })
}

fn request(options: &Options) -> anyhow::Result<fastctx_uninstall::Request> {
    let mut installation = Installation::here()?;
    installation.application_dirs.extend(options.application_dir.clone());
    installation.application_dirs.sort();
    installation.application_dirs.dedup();
    installation.application = options.application.clone();
    installation.application_image = options.application_image.clone();
    installation.application_process = options.application_process.as_deref().map(serde_json::from_str).transpose()?;
    installation.application_control = options.application_control.clone();
    installation.graphical = options.graphical;
    fastctx_uninstall::preview(installation, options.everything)
}
