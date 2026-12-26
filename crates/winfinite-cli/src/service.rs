use anyhow::Result;
use std::path::PathBuf;

#[derive(clap::Subcommand)]
pub enum Command {
    /// Register the service. Its program has to be inside Program Files
    Install {
        /// The service program. By default the one next to this program
        #[arg(long)]
        program: Option<PathBuf>,
    },
    /// Remove the service and its index
    Uninstall,
    /// Show the current settings
    Settings,
    /// Change settings. The service restarts if it is running
    Configure(Changes),
}

#[derive(clap::Args)]
#[group(required = true, multiple = true)]
pub struct Changes {
    /// Minutes without a search until the service exits
    #[arg(long)]
    idle_minutes: Option<u32>,
    /// Start with Windows and never exit
    #[arg(long)]
    always_on: Option<bool>,
    /// Search these drives too, such as E: (replaces the current list, "none" clears it)
    #[arg(long, value_delimiter = ',')]
    extra_drives: Option<Vec<String>>,
}

#[cfg(windows)]
pub fn run(command: Command) -> Result<()> {
    use anyhow::Context;
    use winfinite_service::setup;

    match command {
        Command::Install { program } => {
            let program = match program {
                Some(program) => program,
                None => std::env::current_exe()?.with_file_name("winfinite-service.exe"),
            };
            setup::install(&program).context("can't install the service")?;
            println!("The service is installed. It starts when you search.");
        }
        Command::Uninstall => {
            setup::uninstall().context("can't remove the service")?;
            println!("The service and its index are gone.");
        }
        Command::Settings => show(&setup::settings()?),
        Command::Configure(changes) => {
            let config = changes.apply(setup::settings()?).checked()?;
            setup::configure(&config).context("can't change the service")?;
            show(&config);
        }
    }
    Ok(())
}

#[cfg(windows)]
impl Changes {
    fn apply(self, current: winfinite_service::ServiceConfig) -> winfinite_service::ServiceConfig {
        winfinite_service::ServiceConfig {
            idle_minutes: self.idle_minutes.unwrap_or(current.idle_minutes),
            always_on: self.always_on.unwrap_or(current.always_on),
            extra_drives: match self.extra_drives {
                Some(drives) if drives == ["none"] => Vec::new(),
                Some(drives) => drives,
                None => current.extra_drives,
            },
        }
    }
}

#[cfg(windows)]
fn show(config: &winfinite_service::ServiceConfig) {
    println!(
        "Exits after: {} minutes without a search",
        config.idle_minutes
    );
    println!("Always on: {}", if config.always_on { "yes" } else { "no" });
    let drives = config.extra_drives.join(", ");
    let drives = if drives.is_empty() { "none" } else { &drives };
    println!("Extra drives: {drives}");
}

#[cfg(not(windows))]
pub fn run(_: Command) -> Result<()> {
    anyhow::bail!("the index service needs Windows")
}
