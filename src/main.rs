use clap::{Parser, Subcommand};
use video_sync::{
    coordinator::{self, CoordinatorArgs},
    player::{self, PlayerArgs},
};

#[derive(Parser)]
#[command(
    version,
    about = "Shared-timeline video playback (initial simulation backend)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Serve PREPARE/READY/POLL sessions over TCP JSON lines.
    Coordinator(CoordinatorArgs),
    /// Follow a shared timeline and record simulated frame dispatches.
    Player(PlayerArgs),
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Command::Coordinator(args) => coordinator::run(args),
        Command::Player(args) => player::run(args),
    }
}
