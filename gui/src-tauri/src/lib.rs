//! The shell between the web front end and the World. It holds nothing of
//! its own: every command is one call of the core's client
//! (`fastctx-client`), the same layer the TUI and the commands use, and a
//! watched conversation streams the session's events to the page as they
//! come. The page speaks as the person at this machine, never as a session.

#[cfg(target_os = "android")]
mod android;
#[cfg(desktop)]
mod board;
mod connection;
#[cfg(desktop)]
mod local_repair;
#[cfg(desktop)]
mod programs;
#[cfg(desktop)]
mod removal;
#[cfg(desktop)]
mod repair_probe;
mod startup;
#[cfg(desktop)]
mod terminal;
mod updates;

use tauri::{Manager as _, generate_handler};
#[cfg(windows)]
mod desktop_presence;
#[cfg(windows)]
mod installer_lines;
#[cfg(target_os = "macos")]
mod mac_window;
#[cfg(windows)]
mod package_removal;
#[cfg(windows)]
mod titlebar;
#[cfg(all(unix, desktop))]
mod unix_instance;

mod port;
include!("interface.rs");
include!("commands.rs");

/// Native network and foreground-service callbacks use this after shell
/// setup. It interrupts an old dial/socket and the retry backoff immediately.
pub fn reconnect_device(app: &tauri::AppHandle) -> Result<(), String> {
    let shell = app.try_state::<Shell>().ok_or("the World shell has not started yet")?;
    shell.world().retry_now();
    Ok(())
}

/// Where a Mac's user lets Fastctx into what macOS keeps private: System
/// Settings at Full Disk Access, and the World program shown in the Finder
/// beside it, to be put on that list (`world-gui.md`, 设置).
#[fastctx_gui_command::command]
async fn allow_privacy(app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use tauri_plugin_opener::OpenerExt as _;
        let program = fastctx_platform::fastctx_root().map_err(|error| error.to_string())?.join("bin").join("fastctx");
        std::process::Command::new("/usr/bin/open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
            .status()
            .map_err(|error| error.to_string())?;
        app.opener().reveal_item_in_dir(program).map_err(|error| error.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Err("only macOS keeps folders private from a program this way".to_string())
    }
}

/// What opening a file on this device came to: it opened, or it is a
/// program, which runs when opened, and the page asks first (`programs`).
#[derive(serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Opened {
    Opened,
    /// A phone opens a file in the app the system picks, which runs nothing.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    Program,
}

/// Opens a file on this device with the system's own handler; a program
/// only when `run` says the user chose to run it.
#[fastctx_gui_command::command]
async fn open_local(app: tauri::AppHandle, path: String, run: Option<bool>) -> Result<Opened, String> {
    #[cfg(target_os = "android")]
    {
        let _ = run;
        android::open_file(&app, path).await.map(|()| Opened::Opened)
    }
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_opener::OpenerExt as _;
        if run != Some(true) && programs::runs(std::path::Path::new(&path)) {
            return Ok(Opened::Program);
        }
        app.opener().open_path(path, None::<&str>).map(|()| Opened::Opened).map_err(|error| error.to_string())
    }
}

#[fastctx_gui_command::command]
async fn reveal(app: tauri::AppHandle, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt as _;
    app.opener().reveal_item_in_dir(path).map_err(|error| error.to_string())
}

/// Opens a resident on this computer in its own official interface, in a
/// terminal window of its own; resolves when that window's attach ends.
#[cfg(desktop)]
#[fastctx_gui_command::command]
async fn attach_here(shell: tauri::State<'_, Shell>, resident_id: String) -> Result<(), String> {
    let program = shell.connection.local_program()?;
    let resident = resident(resident_id)?;
    tauri::async_runtime::spawn_blocking(move || terminal::attach(&program, &resident))
        .await
        .map_err(|error| error.to_string())?
}

/// What of the window is kept from one run to the next: where it was and
/// how large; never whether it shows or how it is framed, which the shell
/// decides.
#[cfg(desktop)]
pub(crate) const WINDOW_KEPT: tauri_plugin_window_state::StateFlags = tauri_plugin_window_state::StateFlags::SIZE
    .union(tauri_plugin_window_state::StateFlags::POSITION)
    .union(tauri_plugin_window_state::StateFlags::MAXIMIZED);

/// The application's context, made in this one place: each `generate_context!`
/// embeds the interface's files again, and three of them carried 9 MB of the
/// same twice over (codex-8c21a7a9, 2026-11-15).
pub(crate) fn context() -> tauri::Context<tauri::Wry> {
    tauri::generate_context!()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // WebKitGTK's DMA-BUF renderer leaves the window blank with many GPU
    // drivers, NVIDIA's own among them; it is off unless the user says
    // otherwise. Set before any thread starts.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: nothing else runs yet that reads or writes the environment.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    #[cfg(desktop)]
    {
        let args: Vec<_> = std::env::args_os().collect();
        if args.get(1).is_some_and(|arg| arg == "--repair") {
            if let Err(error) = local_repair::launch(None, true) {
                startup::persist("launch_repair", &error);
                std::process::exit(1);
            }
            return;
        }
        if args.get(1).is_some_and(|arg| arg == "--repair-probe") {
            let result = match (args.get(2), args.get(3)) {
                (Some(receipt), Some(profile)) => repair_probe::run(receipt.into(), profile.into()),
                _ => Err("repair probe needs a receipt and an isolated profile".into()),
            };
            if let Err(error) = result {
                eprintln!("{error}");
                std::process::exit(1);
            }
            return;
        }
    }
    #[cfg(windows)]
    let (desktop, desktop_error) = match desktop_presence::enter() {
        Ok(Some(instance)) => (Some(instance), None),
        Ok(None) => return,
        Err(error) => (None, Some(error)),
    };
    let context = context();
    #[cfg(all(unix, desktop))]
    let instance = match unix_instance::enter(&context.config().identifier) {
        Ok(Some(instance)) => Ok(instance),
        Ok(None) => return,
        Err(error) => Err(error),
    };
    #[cfg(windows)]
    let context = titlebar::configure(context);
    #[cfg(desktop)]
    updates::take_left(&context.config().identifier);
    let builder = tauri::Builder::default()
        .manage(startup::Startup::default())
        .manage(export_text::Exports::default())
        .manage(page_upload::Uploads::default())
        // Its script also sends every link that opens a new window to the
        // system's browser, where the webview alone would drop it.
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(desktop)]
            app.manage(removal::State::default());
            #[cfg(desktop)]
            app.manage(legacy_jobs::Listing::default());
            #[cfg(desktop)]
            app.manage(remote_world::Sessions::default());
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(windows)]
                if window.hwnd().is_ok_and(|handle| unsafe {
                    !windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(windows::Win32::Foundation::HWND(
                        handle.0,
                    ))
                    .as_bool()
                }) {
                    // A hidden launcher can override the first ShowWindow call;
                    // reset tao's visibility cache before asking it to show again.
                    if let Err(error) = window.hide() {
                        startup::warning(app.handle(), "show_window", error.to_string());
                    }
                }
                if let Err(error) = window.show() {
                    startup::warning(app.handle(), "show_window", error.to_string());
                }
            }
            startup::open(app.handle().clone());
            Ok(())
        })
        .on_page_load(|webview, payload| {
            if webview.label() == "main" && payload.event() == tauri::webview::PageLoadEvent::Started {
                export_text::Exports::reap(webview.app_handle());
                if let Some(files) = webview.app_handle().try_state::<page_upload::Uploads>() {
                    files.close_page();
                }
            }
            if webview.label() == "main"
                && payload.event() == tauri::webview::PageLoadEvent::Started
                && let Some(shell) = webview.app_handle().try_state::<Shell>()
            {
                shell.close_page();
                // The cards taken out of it go with the page that served them.
                #[cfg(desktop)]
                board::shut_all(webview.app_handle());
            }
        })
        .invoke_handler(frontend_commands!(generate_handler;
            #[cfg(desktop)]
            board::board_open,
            #[cfg(desktop)]
            board::board_front,
            #[cfg(desktop)]
            board::board_close,
            startup::startup_state,
            startup::startup_frontend_failed,
            startup::startup_retry,
            #[cfg(desktop)]
            local_repair::repair_here,
            #[cfg(desktop)]
            local_repair::repair_state,
            updates::update_progress,
            updates::update_fetch,
            updates::update_install,
            #[cfg(desktop)]
            removal::removal_plan,
            #[cfg(desktop)]
            removal::removal_run,
            #[cfg(desktop)]
            removal::removal_finish,
            open_local,
            reveal,
            allow_privacy,
            #[cfg(desktop)]
            attach_here,
        ));
    #[cfg(desktop)]
    let builder = builder
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(WINDOW_KEPT)
                // A card's window opens where its card was let go, each time.
                .with_filter(|label| !label.starts_with("board-"))
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(windows)]
    let builder = builder.plugin(desktop_presence::plugin(desktop, desktop_error));
    #[cfg(windows)]
    let builder = builder.plugin(titlebar::plugin());
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(mac_window::plugin());
    #[cfg(all(unix, desktop))]
    let builder = builder.plugin(unix_instance::plugin(instance));
    #[cfg(target_os = "android")]
    let builder = builder.plugin(android::plugin());
    if let Err(error) = builder.run(context) {
        startup::persist("open_window", &error.to_string());
    }
}
