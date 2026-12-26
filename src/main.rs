use clap::{Parser, Subcommand};
use std::path::PathBuf;
use video_sync::rate::FrameRate;
use video_sync::{
    backend::Decoder,
    clock::monotonic,
    cluster,
    coordinator::{self, CoordinatorArgs},
    media,
    player::{self, PlayerArgs},
};

#[derive(Parser)]
#[command(
    version,
    about = "Shared-timeline video playback coordinator and player"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(hide = true)]
    Updater {
        #[arg(long)]
        restore: bool,
    },
    /// Serve PREPARE/READY/POLL sessions over TCP JSON lines.
    Coordinator(CoordinatorArgs),
    /// Follow a shared timeline with simulation or optional GStreamer decoding.
    Player(PlayerArgs),
    /// Print the number of players in a cluster configuration.
    #[command(hide = true)]
    ClusterSize { config: PathBuf },
    /// Validate every video frame before installing media on a player.
    ValidateMedia {
        #[arg(long)]
        media: PathBuf,
        #[arg(long, value_enum)]
        decoder: Decoder,
        #[arg(long, default_value = "30")]
        fps: FrameRate,
        #[arg(long)]
        frames: u32,
        /// Maximum scan time in seconds.
        #[arg(long, default_value_t = 2400.0)]
        timeout: f64,
    },
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Command::Updater { restore } => video_sync::ota::serve(restore),
        Command::Coordinator(args) => coordinator::run(args),
        Command::Player(args) => player::run(args),
        Command::ClusterSize { config } => {
            println!("{}", cluster::member_count(&config)?);
            Ok(())
        }
        Command::ValidateMedia {
            media,
            decoder,
            fps,
            frames,
            timeout,
        } => {
            anyhow::ensure!(
                timeout.is_finite() && timeout > 0.0,
                "timeout must be positive and finite"
            );
            anyhow::ensure!(frames > 0, "expected a positive frame count");
            println!("Validating every frame in {}", media.display());
            let inspected = media::inspect(&media, monotonic() + timeout)?;
            inspected.check_decoder(decoder)?;
            inspected.check_timing(fps, frames)?;
            println!(
                "Validated {} frames at {} fps",
                inspected.frames, inspected.fps
            );
            Ok(())
        }
    }
}
