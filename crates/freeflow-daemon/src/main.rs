use clap::Parser;
use freeflow_daemon::{Cli, run_cli};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    let cli = Cli::parse();
    if let Err(err) = run_cli(cli).await {
        eprintln!("freeflowd error: {err}");
        std::process::exit(1);
    }
}
