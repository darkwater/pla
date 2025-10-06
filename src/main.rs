use std::{fs::File, path::PathBuf};

use clap::Parser as _;
use dialoguer::Confirm;
use pla::{log::*, pacman, rollback::PackageSet};

#[derive(clap::Parser)]
struct Args {
    #[clap(short, long, default_value = "/var/log/pacman.log")]
    file: PathBuf,

    #[clap(short, long, default_value = "/var/cache/pacman/pkg")]
    cache_dir: PathBuf,

    #[clap(subcommand)]
    command: Subcommand,
}

#[derive(clap::Parser)]
enum Subcommand {
    Rollback {
        #[clap(short = 'n', long)]
        dry_run: bool,

        timestamp: String,
    },
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();

    let file = File::open(&args.file).expect("Failed to open pacman.log");
    let map = unsafe { memmap2::Mmap::map(&file) }.expect("Failed to mmap pacman.log");

    match args.command {
        Subcommand::Rollback { dry_run, timestamp } => {
            let timestamp = dateparser::parse(&timestamp)
                .map_err(|e| format!("Failed to parse timestamp: {:?}", e))?;

            let invocations = Invocation::read_from(&map)?;

            let roll_back = match invocations.iter().rposition(|i| i.start <= timestamp) {
                Some(pos) => &invocations[(pos + 1)..],
                None => &invocations[..],
            };

            let package_set = PackageSet::reverse_invocations(roll_back);

            println!("The following actions will be performed:");
            println!("{}", package_set);

            let files = package_set.package_files_to_install(args.cache_dir)?;
            let (files_ok, err) = files.into_iter().partition::<Vec<_>, _>(|(_, r)| r.is_ok());
            let mut files_ok = files_ok
                .into_iter()
                .map(|(n, r)| (n, r.unwrap()))
                .collect::<Vec<_>>();
            let mut err = err
                .into_iter()
                .map(|(n, r)| (n, r.unwrap_err()))
                .collect::<Vec<_>>();

            files_ok.sort_by_key(|(n, _)| n.to_string());
            err.sort_by_key(|(n, _)| n.to_string());

            println!("The following packages will be installed:");
            for (_name, path) in &files_ok {
                println!("  {}", path.display());
            }
            println!();
            println!("The following packages could not be found:");
            for (name, err) in &err {
                println!("  {}: {}", name, err);
            }
            println!();
            println!("The following packages will be removed:");
            for name in package_set.packages_to_remove() {
                println!("  {}", name);
            }
            println!();

            if dry_run {
                return Ok(());
            }

            let cont = Confirm::new()
                .with_prompt("Do you want to proceed?")
                .default(false)
                .interact()?;

            if !cont {
                println!("Aborted.");
                return Ok(());
            }

            pacman::remove_packages(package_set.packages_to_remove())?;
            pacman::install_files(&files_ok)?;

            Ok(())
        }
    }
}
