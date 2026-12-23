#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use unison_audio::{backend, cli, gui};

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        gui::platform::attach_parent_console();
    }
    if let Err(e) = run(&args) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run(args: &[String]) -> anyhow::Result<()> {
    let mode = cli::parse(args)?;
    match mode {
        cli::Mode::Help => {
            print!("{}", cli::HELP);
            return Ok(());
        }
        cli::Mode::Version => {
            println!("Unison Audio {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        cli::Mode::Update => return cli::update(),
        cli::Mode::AutoUpdate(on) => {
            cli::set_auto_update(on);
            return Ok(());
        }
        _ => {}
    }
    let be = backend::default_backend()?;
    if let cli::Mode::Gui = mode {
        return gui::run(be); // the UI thread must stay in its own COM apartment
    }
    be.thread_init();
    match mode {
        cli::Mode::List { ids } => cli::list(&*be, ids),
        cli::Mode::Test(idx) => cli::test(be, &idx),
        cli::Mode::Mirror {
            outputs,
            delays,
            volumes,
        } => cli::mirror(be, &outputs, &delays, &volumes),
        cli::Mode::Diag { seconds, tone } => {
            if !cli::diag(be, seconds, tone)? {
                std::process::exit(2);
            }
            Ok(())
        }
        cli::Mode::Gui | cli::Mode::Help | cli::Mode::Version | cli::Mode::Update | cli::Mode::AutoUpdate(_) => {
            unreachable!()
        }
    }
}
