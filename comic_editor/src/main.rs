use clap::{Args, Parser, Subcommand, ValueEnum};
use comic_archive::{
    ComicEditor, ImageArchive, convert_to_cbz, create_cbz, default_cbz_output_path,
    model::{Manifest, SpreadAlignment, SpreadMode as ComicSpreadMode},
};
use std::{
    error::Error,
    fmt::Display,
    io::{self, IsTerminal},
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(
    name = "comic_editor",
    version,
    about = "Create, inspect, and edit comic archives.",
    long_about = "A script-friendly command-line editor for CBZ, CBR, 7z, and folder comics.",
    after_help = "EXAMPLES:\n  comic_editor create issue.cbz\n  comic_editor set issue.cbz --title \"Issue One\" --direction rtl\n  comic_editor page add-local issue.cbz cover.jpg page-001.jpg\n  comic_editor convert issue.cbr"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create an empty CBZ comic.
    Create {
        #[arg(value_name = "COMIC.cbz")]
        comic: PathBuf,
    },
    /// Show a comic's manifest and page order.
    Show {
        #[arg(value_name = "COMIC")]
        comic: PathBuf,
    },
    /// Update comic details and reading preferences.
    Set(ComicOptions),
    /// Add, reorder, or edit pages.
    Page {
        #[command(subcommand)]
        command: PageCommand,
    },
    /// Convert a comic to CBZ without combining pages.
    Convert {
        #[arg(value_name = "SOURCE")]
        source: PathBuf,
        #[arg(value_name = "OUTPUT.cbz")]
        output: Option<PathBuf>,
    },
}

#[derive(Args)]
struct ComicOptions {
    #[arg(value_name = "COMIC")]
    comic: PathBuf,
    /// Set the comic title.
    #[arg(long)]
    title: Option<String>,
    /// Set the author.
    #[arg(long)]
    author: Option<String>,
    /// Set the series.
    #[arg(long)]
    series: Option<String>,
    /// Set the publisher.
    #[arg(long)]
    publisher: Option<String>,
    /// Set the issue identifier.
    #[arg(long)]
    issue: Option<String>,
    /// Set the language.
    #[arg(long)]
    language: Option<String>,
    /// Set the description.
    #[arg(long)]
    description: Option<String>,
    /// Set the publication year.
    #[arg(long)]
    year: Option<u16>,
    /// Set the volume number.
    #[arg(long)]
    volume: Option<u32>,
    /// Set comma-separated genres.
    #[arg(long, value_name = "LIST")]
    genres: Option<String>,
    /// Set comma-separated tags.
    #[arg(long, value_name = "LIST")]
    tags: Option<String>,
    /// Enable or disable dual-page mode.
    #[arg(long = "dual-page", value_parser = ["true", "false"], value_name = "BOOL")]
    dual_page: Option<String>,
    /// Override the reading direction.
    #[arg(long, value_enum)]
    direction: Option<ReadingDirection>,
    /// Choose automatic spreads or custom page stitching.
    #[arg(long = "spread-mode", value_enum)]
    spread_mode: Option<SpreadMode>,
    /// Choose the first aligned spread.
    #[arg(long, value_enum)]
    alignment: Option<Alignment>,
}

#[derive(Subcommand)]
#[command(rename_all = "kebab-case")]
enum PageCommand {
    /// Add one or more local image files.
    AddLocal {
        #[arg(value_name = "COMIC")]
        comic: PathBuf,
        #[arg(required = true, num_args = 1.., value_name = "IMAGE")]
        images: Vec<PathBuf>,
    },
    /// Add a direct image URL without downloading it.
    AddUrl {
        #[arg(value_name = "COMIC")]
        comic: PathBuf,
        #[arg(value_name = "URL")]
        url: String,
    },
    /// Download a URL-backed image into the comic.
    DownloadUrl {
        #[arg(value_name = "COMIC")]
        comic: PathBuf,
        #[arg(value_name = "URL")]
        url: String,
    },
    /// Refresh the local snapshot of a URL-backed page.
    RefreshLocal {
        #[arg(value_name = "COMIC")]
        comic: PathBuf,
        #[arg(value_name = "URL")]
        url: String,
    },
    /// Move a page between 1-based positions.
    Move {
        #[arg(value_name = "COMIC")]
        comic: PathBuf,
        #[arg(value_name = "FROM")]
        from: usize,
        #[arg(value_name = "TO")]
        to: usize,
    },
    /// Edit page details using the page's source path or URL.
    Edit {
        #[arg(value_name = "COMIC")]
        comic: PathBuf,
        #[arg(value_name = "SOURCE")]
        source: String,
        /// Set the page title.
        #[arg(long)]
        title: Option<String>,
        /// Set page notes.
        #[arg(long)]
        note: Option<String>,
        /// Set comma-separated page tags.
        #[arg(long, value_name = "LIST")]
        tags: Option<String>,
        /// Mark whether the page is stitched to the next page.
        #[arg(
            long = "stitch-with-next",
            value_parser = ["true", "false"],
            value_name = "BOOL"
        )]
        stitch_with_next: Option<String>,
        /// Keep a local snapshot of a URL-backed page.
        #[arg(
            long = "store-locally",
            value_parser = ["true", "false"],
            value_name = "BOOL"
        )]
        store_locally: Option<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum ReadingDirection {
    Auto,
    Ltr,
    Rtl,
}

#[derive(Clone, Copy, ValueEnum)]
enum SpreadMode {
    Aligned,
    Custom,
}

#[derive(Clone, Copy, ValueEnum)]
enum Alignment {
    #[value(name = "1-2")]
    Pages1And2,
    #[value(name = "2-3")]
    Pages2And3,
}

impl PageCommand {
    fn comic_path(&self) -> &Path {
        match self {
            Self::AddLocal { comic, .. }
            | Self::AddUrl { comic, .. }
            | Self::DownloadUrl { comic, .. }
            | Self::RefreshLocal { comic, .. }
            | Self::Move { comic, .. }
            | Self::Edit { comic, .. } => comic,
        }
    }
}

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!(
            "{} {error}",
            paint("[error]", "1;31", io::stderr().is_terminal())
        );
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    match Cli::parse().command {
        Command::Create { comic } => {
            create_cbz(&comic)?;
            success(format!("Created {}", comic.display()));
        }
        Command::Show { comic } => {
            let archive = open(&comic).await?;
            println!("{}", toml::to_string_pretty(&archive.manifest)?);
            for (index, source) in archive.list_images().iter().enumerate() {
                println!("{:04} {source}", index + 1);
            }
        }
        Command::Set(options) => {
            let mut archive = open(&options.comic).await?;
            if !archive.supports_archive_assets()
                && matches!(options.spread_mode, Some(SpreadMode::Custom))
            {
                return Err(invalid_args(
                    "custom page stitching requires CBZ or folder editing",
                ));
            }
            let mut manifest = archive.manifest.clone();
            apply_comic_options(&mut manifest, &options)?;
            archive.write_manifest(&manifest).await?;
            success(format!("Updated {}", options.comic.display()));
        }
        Command::Page { command } => run_page_command(command).await?,
        Command::Convert { source, output } => {
            let output = output.unwrap_or_else(|| default_cbz_output_path(&source));
            let mut archive = open(&source).await?;
            convert_to_cbz(&mut archive, &output).await?;
            success(format!(
                "Converted {} to {}",
                source.display(),
                output.display()
            ));
        }
    }
    Ok(())
}

async fn open(path: &Path) -> Result<ImageArchive, Box<dyn Error>> {
    Ok(ImageArchive::process_with_web_cache(path, false).await?)
}

async fn run_page_command(command: PageCommand) -> Result<(), Box<dyn Error>> {
    let comic_path = command.comic_path().to_path_buf();
    let mut archive = open(&comic_path).await?;
    if !archive.supports_archive_assets() {
        return Err(invalid_args(
            "page-level editing requires CBZ or folder editing; convert the archive first",
        ));
    }
    let mut manifest = archive.manifest.clone();
    let mut editor = ComicEditor::new(&mut archive, &mut manifest);

    match command {
        PageCommand::AddLocal { images, .. } => {
            for path in images {
                let bytes = tokio::fs::read(&path).await?;
                let source = editor.add_local_page(&bytes).await?;
                success(format!("Added {source}"));
            }
        }
        PageCommand::AddUrl { url, .. } => {
            editor.add_remote_page(&url)?;
            success(format!("Added URL page {url}"));
        }
        PageCommand::DownloadUrl { url, .. } => {
            let source = editor.download_remote_page(&url).await?;
            success(format!("Downloaded page to {source}"));
        }
        PageCommand::RefreshLocal { url, .. } => editor.refresh_local_copy(&url).await?,
        PageCommand::Move { from, to, .. } => {
            editor.move_page(parse_page_number(from)?, parse_page_number(to)?)?;
        }
        PageCommand::Edit {
            source,
            title,
            note,
            tags,
            stitch_with_next,
            store_locally,
            ..
        } => {
            let stitch_with_next = stitch_with_next
                .map(|value| parse_bool(&value))
                .transpose()?;
            let page_index = editor
                .manifest_mut()
                .pages
                .iter()
                .position(|page| page.filename == source)
                .ok_or_else(|| invalid_args("page source was not found"))?;
            {
                let page = editor
                    .manifest_mut()
                    .pages
                    .get_mut(page_index)
                    .ok_or_else(|| invalid_args("page source was not found"))?;
                if let Some(title) = title {
                    page.title = title;
                }
                if let Some(note) = note {
                    page.note = note;
                }
                if let Some(tags) = tags {
                    page.tags = parse_list(&tags);
                }
            }
            if let Some(value) = stitch_with_next {
                let manifest = editor.manifest_mut();
                manifest
                    .set_stitch(page_index, value)
                    .map_err(invalid_args)?;
                if value {
                    let mut reading = manifest.reading.unwrap_or_default();
                    reading.dual_page_mode = true;
                    reading.spread_mode = ComicSpreadMode::Custom;
                    manifest.reading = Some(reading);
                }
            }
            if let Some(value) = store_locally {
                editor
                    .set_store_locally(&source, parse_bool(&value)?)
                    .await?;
            }
        }
    }

    editor.save().await?;
    success(format!("Saved {}", comic_path.display()));
    Ok(())
}

fn apply_comic_options(
    manifest: &mut Manifest,
    options: &ComicOptions,
) -> Result<(), Box<dyn Error>> {
    if let Some(value) = &options.title {
        manifest.meta.title = value.clone();
    }
    if let Some(value) = &options.author {
        manifest.meta.author = value.clone();
    }
    if let Some(value) = &options.series {
        manifest.meta.series = value.clone();
    }
    if let Some(value) = &options.publisher {
        manifest.meta.publisher = value.clone();
    }
    if let Some(value) = &options.issue {
        manifest.meta.issue = value.clone();
    }
    if let Some(value) = &options.language {
        manifest.meta.language = value.clone();
    }
    if let Some(value) = &options.description {
        manifest.meta.description = value.clone();
    }
    if let Some(value) = options.year {
        manifest.meta.year = Some(value);
    }
    if let Some(value) = options.volume {
        manifest.meta.volume = Some(value);
    }
    if let Some(value) = &options.genres {
        manifest.meta.genres = parse_list(value);
    }
    if let Some(value) = &options.tags {
        manifest.meta.tags = parse_list(value);
    }

    let mut reading = manifest.reading.clone().unwrap_or_default();
    let mut reading_changed = false;
    if let Some(value) = &options.dual_page {
        reading.dual_page_mode = parse_bool(value)?;
        reading_changed = true;
    }
    if let Some(value) = options.direction {
        reading.right_to_left = match value {
            ReadingDirection::Auto => None,
            ReadingDirection::Ltr => Some(false),
            ReadingDirection::Rtl => Some(true),
        };
        reading_changed = true;
    }
    if let Some(value) = options.spread_mode {
        reading.spread_mode = match value {
            SpreadMode::Aligned => ComicSpreadMode::Aligned,
            SpreadMode::Custom => ComicSpreadMode::Custom,
        };
        reading_changed = true;
    }
    if let Some(value) = options.alignment {
        reading.spread_alignment = match value {
            Alignment::Pages1And2 => SpreadAlignment::Pages1And2,
            Alignment::Pages2And3 => SpreadAlignment::Pages2And3,
        };
        reading_changed = true;
    }
    if reading_changed {
        manifest.reading = Some(reading);
    }
    Ok(())
}

fn parse_page_number(value: usize) -> Result<usize, Box<dyn Error>> {
    value
        .checked_sub(1)
        .ok_or_else(|| invalid_args("page positions are 1-based"))
}

fn parse_bool(value: &str) -> Result<bool, Box<dyn Error>> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(invalid_args("boolean values must be true or false")),
    }
}

fn parse_list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

fn invalid_args(message: &str) -> Box<dyn Error> {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned()).into()
}

fn success(message: impl Display) {
    println!(
        "{} {message}",
        paint("[done]", "1;32", io::stdout().is_terminal())
    );
}

fn paint(text: &str, style: &str, terminal: bool) -> String {
    if terminal && std::env::var_os("NO_COLOR").is_none() {
        format!("\x1b[{style}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn page_commands_parse_with_explicit_arguments() {
        let cli =
            Cli::try_parse_from(["comic_editor", "page", "move", "issue.cbz", "2", "1"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Page {
                command: PageCommand::Move { from: 2, to: 1, .. }
            }
        ));
    }

    #[test]
    fn help_includes_examples_and_conversion_command() {
        let help = Cli::command().render_long_help().to_string();
        assert!(help.contains("EXAMPLES:"));
        assert!(help.contains("convert"));
        assert!(help.contains("page"));
    }

    #[test]
    fn colors_are_disabled_for_non_terminal_output() {
        assert_eq!(paint("[done]", "1;32", false), "[done]");
    }
}
