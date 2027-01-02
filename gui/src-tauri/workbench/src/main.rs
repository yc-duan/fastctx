//! A local editor window. No HTTP server, application webview or second node.
mod access;
mod connection;
mod documents;
mod pipe;
mod port;
mod restore;
mod serve;
mod updates;
mod window;

include!("../../src/interface.rs");

include!("../../src/commands.rs");

fn registered(name: &str) -> Option<port::Handler> {
    use fastctx_gui_command::editor_registry;
    frontend_commands!(editor_registry; documents::attachment_document,)(name)
}

fn main() -> std::process::ExitCode {
    use std::io::IsTerminal as _;
    use std::process::ExitCode;
    if std::env::args_os().skip(1).eq(["--version"]) {
        const VERSION: &str = if fastctx_platform::RELEASED {
            concat!("fastctx-workbench ", env!("CARGO_PKG_VERSION"), " (release)")
        } else {
            concat!("fastctx-workbench ", env!("CARGO_PKG_VERSION"), " (development)")
        };
        println!("{VERSION}");
        return ExitCode::SUCCESS;
    }
    if std::env::args_os().skip(1).eq(["--restore"]) {
        return match restore::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Fastctx Workbench: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if !std::env::args_os().skip(1).eq(["--stdio"]) || std::io::stdin().is_terminal() || std::io::stdout().is_terminal()
    {
        eprintln!("Fastctx Workbench requires a private editor pipe.");
        return ExitCode::FAILURE;
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(8 << 20)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Could not start the editor runtime: {error}");
            return ExitCode::FAILURE;
        }
    };
    let result = runtime.block_on(serve::run());
    runtime.shutdown_timeout(std::time::Duration::from_millis(400));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Fastctx Workbench: {error}");
            ExitCode::FAILURE
        }
    }
}
