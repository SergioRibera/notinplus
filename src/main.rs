// Desktop entry point. Mobile targets get a stub `main` so the same
// `Cargo.toml` produces `cdylib` + `staticlib` + a `bin` without extra cfgs.

// Release builds on Windows must not open a console window next to the app.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "watchos",
    target_os = "visionos",
)))]
fn main() -> Result<std::process::ExitCode, Box<dyn std::error::Error>> {
    use istmo_app_actions::Start;
    use notinplus::{WINDOW_ID, app, app_actions, pen_pump};
    use std::process::ExitCode;

    let start = Start::from_args(std::env::args_os());
    // What a command prints is for whoever ran it.
    let (level, on_errors) = match &start {
        Start::App => ("info", false),
        Start::Serve => ("info", true),
        Start::Command(_) => ("error", true),
    };

    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        tracing_subscriber::EnvFilter::new(format!(
            "{level},freya_winit=off,freya_core=off,torin=off,ragnarok=off"
        ))
    });
    let output = if on_errors {
        let layer = tracing_subscriber::fmt::layer().with_writer(std::io::stderr);
        tracing_subscriber::Layer::boxed(tracing_subscriber::Layer::with_filter(layer, filter))
    } else {
        let layer = tracing_subscriber::fmt::layer();
        tracing_subscriber::Layer::boxed(tracing_subscriber::Layer::with_filter(layer, filter))
    };
    notinplus::diagnostics::init_logging(Some(output));

    match start {
        Start::App => {}
        Start::Serve => return Ok(app_actions::serve_without_window()),
        Start::Command(command) => return Ok(app_actions::command(command)),
    }

    let Some(documents) = notinplus::desktop::install()? else {
        return Ok(ExitCode::SUCCESS);
    };
    // Before anything reads the library: another process may have it.
    let actions = app_actions::serve();
    notinplus::diagnostics::start_if_enabled();

    pen_pump::spawn(WINDOW_ID);
    app::run();
    drop(actions);
    drop(documents);
    Ok(ExitCode::SUCCESS)
}

#[cfg(any(
    target_os = "android",
    target_os = "ios",
    target_os = "tvos",
    target_os = "visionos",
    target_os = "watchos",
))]
fn main() {}
