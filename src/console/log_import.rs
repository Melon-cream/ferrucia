use std::path::{Path, PathBuf};

use laravel::Application;
use laravel::console::{Console, command};

use crate::actions;
use crate::actions::log_import::ImportSummary;
use crate::log::import::{self, FileChannel, LogFormat, SkipReason};
use crate::log::storage::LogSettings;
use crate::models::{Channel, Network};

/// Import The Lounge text logs into channels' log files, history and search index.
#[command("log:import")]
pub async fn import_log(
    /// A log file, or a directory searched recursively for `<#channel>/<YYYY>/<YYYY-MM>.log` and
    /// `<channel>.log` files.
    path: PathBuf,
    /// Name of the Ferrucia network to import into. It must already exist.
    #[arg(long)]
    network: String,
    /// Channel for a single file, such as `#rust`. Not used with a directory, where the path names
    /// the channel. A missing channel is created marked joined; nothing is sent to IRC.
    #[arg(long)]
    channel: Option<String>,
    /// Log format: `thelounge`.
    #[arg(long, default_value = "thelounge")]
    format: String,
    app: &Application,
    console: &mut Console,
) -> laravel::Result<u8> {
    let format = match format.parse::<LogFormat>() {
        Ok(format) => format,
        Err(error) => {
            console.error(error.to_string());
            return Ok(1);
        }
    };
    let Some(network) = Network::query().filter(Network::name.eq(network.as_str())).first().await? else {
        console.error(format!("network `{network}` does not exist"));
        return Ok(1);
    };
    let settings = LogSettings::from_config(app.config());

    if path.is_dir() {
        if channel.is_some() {
            console.error("--channel is only for a single file; a directory takes channels from file names");
            return Ok(1);
        }
        return import_directory(&settings, &network, &path, format, console).await;
    }

    let Some(channel) = channel else {
        console.error("--channel is required when importing a single file");
        return Ok(1);
    };
    let (channel, created) = actions::channels::ensure_exists(network.id, &channel).await?;
    let mut totals = Totals::default();
    if created {
        console.info(format!("created channel `{}`", channel.name));
        totals.created += 1;
    }
    match import_file(&settings, &network, &channel, &path, format, None, console).await {
        Ok(file) => totals.add(&file),
        Err(error) => {
            console.error(error);
            return Ok(1);
        }
    }
    console.success(totals.line());

    Ok(0)
}

async fn import_directory(
    settings: &LogSettings,
    network: &Network,
    dir: &Path,
    format: LogFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut files = Vec::new();
    if let Err(error) = collect_log_files(dir, &mut files) {
        console.error(format!("could not read {}: {error}", dir.display()));
        return Ok(1);
    }
    files.sort();
    let mut channels = Channel::query().filter(Channel::network_id.eq(network.id)).get().await?;

    let mut totals = Totals::default();
    for path in &files {
        let label = path.strip_prefix(dir).unwrap_or(path).display().to_string();
        let name = match import::channel_for_log_file(path.strip_prefix(dir).unwrap_or(path)) {
            FileChannel::Channel(name) => name,
            FileChannel::LayoutMismatch => {
                console.warn(format!(
                    "{label}: skipped (expected <#channel>/<YYYY>/<YYYY-MM>.log or <channel>.log)"
                ));
                totals.mismatched += 1;
                continue;
            }
            FileChannel::Unnamed => {
                console.warn(format!("{label}: skipped (no channel name in the path)"));
                totals.unnamed += 1;
                continue;
            }
        };
        let index = match find_channel(&channels, &name) {
            Some(index) => index,
            None => {
                let (channel, _) = actions::channels::ensure_exists(network.id, &name).await?;
                console.info(format!("{label}: created channel `{}`", channel.name));
                totals.created += 1;
                channels.push(channel);
                channels.len() - 1
            }
        };
        match import_file(settings, network, &channels[index], path, format, Some(&label), console).await {
            Ok(file) => totals.add(&file),
            Err(error) => {
                console.error(format!("{label}: {error}"));
                totals.errors += 1;
            }
        }
    }

    console.success(format!(
        "{} files: {}, errors {}, files without a channel name {}, files not in a known layout {}",
        files.len(),
        totals.line(),
        totals.errors,
        totals.unnamed,
        totals.mismatched,
    ));

    Ok(u8::from(totals.errors > 0))
}

/// IRC channel names are case-insensitive and The Lounge lowercases its file names, so an exact
/// match wins and a case-insensitive one is the fallback.
fn find_channel(channels: &[Channel], name: &str) -> Option<usize> {
    channels
        .iter()
        .position(|channel| channel.name == name)
        .or_else(|| channels.iter().position(|channel| channel.name.eq_ignore_ascii_case(name)))
}

fn collect_log_files(dir: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            collect_log_files(&path, files)?;
        } else if kind.is_file() && path.extension().is_some_and(|extension| extension == "log") {
            files.push(path);
        }
    }
    Ok(())
}

struct FileResult {
    summary: ImportSummary,
    events: usize,
    other_skipped: usize,
}

async fn import_file(
    settings: &LogSettings,
    network: &Network,
    channel: &Channel,
    path: &Path,
    format: LogFormat,
    label: Option<&str>,
    console: &mut Console,
) -> Result<FileResult, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("could not read {}: {error}", path.display()))?;
    let parsed = import::parse_file(format, &text).map_err(|error| error.to_string())?;
    let summary = actions::log_import::import_lines(settings, network, channel, &parsed.messages)
        .await
        .map_err(|error| error.to_string())?;

    let prefix = label.map(|label| format!("{label}: ")).unwrap_or_default();
    let mut events = 0;
    for line in &parsed.skipped {
        let reason = match line.reason {
            SkipReason::Event => {
                events += 1;
                continue;
            }
            SkipReason::OrphanContinuation => "continuation without a message",
            SkipReason::Unreadable => "unreadable",
        };
        console.warn(format!("{prefix}line {}: skipped ({reason})", line.line_number));
    }

    Ok(FileResult { summary, events, other_skipped: parsed.skipped.len() - events })
}

#[derive(Default)]
struct Totals {
    imported: usize,
    duplicates: usize,
    excluded: usize,
    events: usize,
    other_skipped: usize,
    errors: usize,
    unnamed: usize,
    mismatched: usize,
    created: usize,
}

impl Totals {
    fn add(&mut self, file: &FileResult) {
        self.imported += file.summary.imported;
        self.duplicates += file.summary.duplicates;
        self.excluded += file.summary.excluded;
        self.events += file.events;
        self.other_skipped += file.other_skipped;
    }

    fn line(&self) -> String {
        format!(
            "imported {}, already present {}, excluded nicks {}, events skipped {}, other lines skipped {}, \
             channels created {}",
            self.imported, self.duplicates, self.excluded, self.events, self.other_skipped, self.created,
        )
    }
}
