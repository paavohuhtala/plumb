mod browse;
mod config;
mod corpus;
mod index;
mod inventory;
mod sasm;
mod survey;
mod workshop;

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use clap::{Parser, Subcommand};
use plumb_core::{Package, TypeId};
use plumb_resources::StrTable;

use crate::config::Config;
use plumb_source as source;
use plumb_source::PackageSymbols;

#[derive(Parser)]
#[command(name = "plumb", about = "Plumb, a modding toolchain for The Sims 2")]
struct Cli {
    /// Config file with machine-specific paths (default: $PLUMB_CONFIG or ./plumb.local.toml).
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the resources in a package.
    Ls { package: PathBuf },
    /// Print a string table (STR#, TTAs or CTSS) from a package.
    Str {
        package: PathBuf,
        /// Group, in hex.
        #[arg(value_parser = parse_hex)]
        group: u32,
        /// Instance, in hex.
        #[arg(value_parser = parse_hex)]
        instance: u32,
        /// Language to print; 0 prints every entry.
        #[arg(long, default_value_t = 1)]
        language: u8,
    },
    /// Build or update the game index and the user-content index: every package, its entries and
    /// a hash of every resource's contents, with the fields that changed between packs and those
    /// that installed mods change.
    Index {
        /// Game index file (default: one per install in the user cache directory; the
        /// user-content index goes next to it).
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// The live copies of a resource key in the game and user content, the winning one first.
    Overrides {
        /// `TYPE/GROUP/INSTANCE[/RESOURCE]` in hex, e.g. `BHAV/7FD46CD0/2042`.
        key: String,
        /// Also the fields each copy changes in the one beneath it.
        #[arg(long)]
        fields: bool,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// What a resource refers to and the loaded resources referring to it.
    Refs {
        /// `TYPE/GROUP/INSTANCE[/RESOURCE]` in hex, e.g. `BHAV/7FD46CD0/105`.
        key: String,
        /// Most referrers to list.
        #[arg(long, default_value_t = 200)]
        limit: usize,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// The text form of a loaded resource, with names from context.
    Read {
        /// `TYPE/GROUP/INSTANCE[/RESOURCE]` in hex, e.g. `BHAV/7FD46CD0/105`.
        key: String,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Find loaded resources by key, GUID, name or string text.
    Search {
        text: String,
        /// Most names and most strings to list.
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// A resource key's versions across the packs' copies of the folders the game reads from
    /// the newest pack only.
    History {
        /// `TYPE/GROUP/INSTANCE[/RESOURCE]` in hex, e.g. `OBJD/7F03B3AF/41A7`.
        key: String,
        /// Also the fields that changed from version to version.
        #[arg(long)]
        fields: bool,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Run the daemon: the install's indexes, updated in the background, served to the web UI
    /// and agents on 127.0.0.1 until stopped. Writes the port and session token to a daemon file
    /// next to the game index.
    Serve {
        /// Port (default: any free one).
        #[arg(long, default_value_t = 0)]
        port: u16,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// An MCP server on stdio for agents: forwards to the daemon, starting it if none is running.
    Mcp {
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Open the web UI, starting the daemon if none is running.
    Ide {
        /// Open the Vite dev server (`npm run dev` in web/) instead of the daemon's built UI.
        #[arg(long)]
        dev: bool,
        /// Print the address without opening a browser.
        #[arg(long)]
        no_open: bool,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Stop the running daemon.
    Stop {
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Read every package in the install and Downloads and report statistics.
    Inventory {
        /// Output folder for inventory.json and inventory.md.
        #[arg(long, default_value = "docs/local/inventory")]
        out: PathBuf,
        /// Also recompress every compressed resource and verify the result.
        #[arg(long)]
        recompress: bool,
    },
    /// Disassemble the BHAVs in a package to `.sasm` text.
    Disasm {
        package: PathBuf,
        /// Only BHAVs in this group (hex).
        #[arg(long, value_parser = parse_hex)]
        group: Option<u32>,
        /// Only BHAVs with this instance (hex).
        #[arg(long, value_parser = parse_hex)]
        instance: Option<u32>,
        /// Write to this file instead of standard output.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Assemble a `.sasm` file into a package of BHAVs.
    Asm {
        source: PathBuf,
        /// Group of the BHAVs (hex).
        #[arg(long, value_parser = parse_hex)]
        group: u32,
        /// Package that names resolve against (attributes, constants, trees), e.g. the
        /// game's objects.package.
        #[arg(long)]
        context: Option<PathBuf>,
        /// Package to write.
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Unpack a package into a source tree: a folder per group, BHAVs as `.sasm`, other
    /// resources as raw files.
    Unpack {
        package: PathBuf,
        /// Folder to create (must not exist or be empty).
        #[arg(short, long)]
        out: PathBuf,
        /// Resolve names against the package only, not also the game's objects.package.
        #[arg(long)]
        no_game_names: bool,
    },
    /// Build a package from a source tree.
    Build {
        source: PathBuf,
        /// Package to write.
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Set or remove one value in a source tree's TOML file, keeping the rest of the file as it is.
    Set {
        file: PathBuf,
        /// The value's key, such as `price` or `interaction[2].flags`.
        key: String,
        /// The new value in TOML: `120`, `'"Lamp"'`, `'["adults"]'`.
        #[arg(required_unless_present = "remove")]
        value: Option<String>,
        /// Remove the key instead.
        #[arg(long, conflicts_with = "value")]
        remove: bool,
    },
    /// Extract a game object's group from objects.package into a source tree that overrides it.
    Extract {
        /// Text to find in object names (OBJD filename or catalog name).
        query: String,
        /// Folder to create (must not exist or be empty).
        #[arg(short, long)]
        out: PathBuf,
        /// The object's group (hex), when several objects match.
        #[arg(long, value_parser = parse_hex)]
        group: Option<u32>,
        /// Also extract the object's semi-global group. Building it overrides that semi-global
        /// for every object that uses it.
        #[arg(long)]
        semiglobal: bool,
    },
    /// Clone the object in a source tree into a standalone object: new GUIDs, the package's own
    /// group, the new name in its OBJDs and catalog strings.
    Clone {
        /// Source tree holding the object, e.g. from `plumb extract`.
        source: PathBuf,
        /// Folder to create (must not exist or be empty).
        #[arg(short, long)]
        out: PathBuf,
        /// The clone's name: OBJD filename and catalog name.
        #[arg(long)]
        name: String,
        /// Catalog description.
        #[arg(long)]
        description: Option<String>,
        /// GUID of the first tile (hex); by default derived from the name.
        #[arg(long, value_parser = parse_hex)]
        guid: Option<u32>,
        /// Don't copy the game's colour options (MMAT material overrides) to the clone.
        #[arg(long)]
        no_recolors: bool,
    },
    /// Write an HTML page per matching object: its interactions, entry points and every BHAV
    /// they reach, disassembled with calls linked.
    Browse {
        /// Text to find in object names (catalog name or OBJD filename).
        query: String,
        /// Package to read (default: the newest pack's objects.package).
        #[arg(long)]
        package: Option<PathBuf>,
        /// Only interactions whose menu text contains this, and the trees they reach.
        #[arg(long)]
        interaction: Option<String>,
        /// Output folder.
        #[arg(short, long, default_value = "docs/local/browse")]
        out: PathBuf,
    },
    /// Corpus-wide statistics for one resource kind.
    Survey {
        #[command(subcommand)]
        kind: SurveyKind,
        /// Output folder.
        #[arg(long, default_value = "docs/local/survey", global = true)]
        out: PathBuf,
    },
}

#[derive(Subcommand)]
enum SurveyKind {
    /// Parse and round-trip every BHAV; histogram header fields, opcodes and targets.
    Bhav,
    /// Parse and round-trip every other coding resource (TTAB, STR#, OBJD, BCON, ...).
    Resources,
    /// Disassemble and reassemble every BHAV as `.sasm`; count operand forms.
    Sasm,
    /// Control flow, data flow and call-graph measurements over unique trees.
    Flow,
    /// Repack every package with the DBPF writer and check that every resource survives.
    Packages,
    /// Unpack every package with BHAVs into a source tree in memory, build it again and
    /// compare.
    Unpack {
        /// Also packages without BHAVs (meshes, textures, neighbourhoods): much slower.
        #[arg(long)]
        all: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Ls { package } => ls(&package),
        Command::Str {
            package,
            group,
            instance,
            language,
        } => str_table(&package, group, instance, language),
        Command::Disasm {
            package,
            group,
            instance,
            out,
        } => sasm::disasm(&package, group, instance, out.as_deref()),
        Command::Asm {
            source,
            group,
            context,
            out,
        } => sasm::asm(&source, group, context.as_deref(), &out),
        Command::Unpack {
            package,
            out,
            no_game_names,
        } => unpack(cli.config.as_deref(), &package, &out, no_game_names),
        Command::Build { source, out } => build(cli.config.as_deref(), &source, &out),
        Command::Set { file, key, value, .. } => set(&file, &key, value.as_deref()),
        Command::Extract {
            query,
            out,
            group,
            semiglobal,
        } => workshop::extract(&Config::load(cli.config.as_deref())?, &query, group, semiglobal, &out),
        Command::Clone {
            source,
            out,
            name,
            description,
            guid,
            no_recolors,
        } => workshop::clone(
            &Config::load(cli.config.as_deref())?,
            &source,
            &out,
            &name,
            description.as_deref(),
            guid,
            !no_recolors,
        ),
        Command::Browse {
            query,
            package,
            interaction,
            out,
        } => {
            let config = match &package {
                Some(_) => None,
                None => Some(Config::load(cli.config.as_deref())?),
            };
            browse::run(
                config.as_ref(),
                &query,
                package.as_deref(),
                interaction.as_deref(),
                &out,
            )
        }
        Command::Index { db } => {
            let config = Config::load(cli.config.as_deref())?;
            index::build(&index::setup(&config, db.as_deref())?)
        }
        Command::Overrides { key, fields, db } => {
            let config = Config::load(cli.config.as_deref())?;
            index::overrides(&index::setup(&config, db.as_deref())?, &key, fields)
        }
        Command::History { key, fields, db } => {
            let config = Config::load(cli.config.as_deref())?;
            index::show_history(&index::setup(&config, db.as_deref())?, &key, fields)
        }
        Command::Refs { key, limit, db } => {
            let config = Config::load(cli.config.as_deref())?;
            index::references(&index::setup(&config, db.as_deref())?, &key, limit)
        }
        Command::Read { key, db } => {
            let config = Config::load(cli.config.as_deref())?;
            index::read(&index::setup(&config, db.as_deref())?, &key)
        }
        Command::Search { text, limit, db } => {
            let config = Config::load(cli.config.as_deref())?;
            index::search(&index::setup(&config, db.as_deref())?, &text, limit)
        }
        Command::Serve { port, db } => {
            let config = Config::load(cli.config.as_deref())?;
            plumb_server::serve(index::setup(&config, db.as_deref())?, port)
        }
        Command::Mcp { db } => {
            let config = Config::load(cli.config.as_deref())?;
            let setup = index::setup(&config, db.as_deref())?;
            let start = || index::start_daemon(&config, &setup, db.as_deref());
            plumb_server::proxy_mcp(&index::daemon_file(&setup), &start)
        }
        Command::Ide { dev, no_open, db } => {
            let config = Config::load(cli.config.as_deref())?;
            let setup = index::setup(&config, db.as_deref())?;
            let start = || index::start_daemon(&config, &setup, db.as_deref());
            index::open_ide(&index::daemon_file(&setup), &start, dev, !no_open)
        }
        Command::Stop { db } => {
            let config = Config::load(cli.config.as_deref())?;
            let setup = index::setup(&config, db.as_deref())?;
            if !plumb_server::stop(&index::daemon_file(&setup))? {
                println!("no daemon running");
            }
            Ok(())
        }
        Command::Inventory { out, recompress } => {
            let config = Config::load(cli.config.as_deref())?;
            inventory::run(&config, &out, recompress)
        }
        Command::Survey { kind, out } => {
            let config = Config::load(cli.config.as_deref())?;
            match kind {
                SurveyKind::Bhav => survey::bhav::run(&config, &out),
                SurveyKind::Resources => survey::resources::run(&config, &out),
                SurveyKind::Sasm => survey::sasm::run(&config, &out),
                SurveyKind::Flow => survey::flow::run(&config, &out),
                SurveyKind::Packages => survey::packages::run(&config, &out),
                SurveyKind::Unpack { all } => survey::unpack::run(&config, &out, all),
            }
        }
    }
}

fn ls(path: &std::path::Path) -> Result<()> {
    let package = Package::open(path)?;
    let h = &package.header;
    println!(
        "DBPF {}.{}, index {}.{} ({:?}), {} entries, {} holes",
        h.major_version,
        h.minor_version,
        h.index_major_version,
        h.index_minor_version,
        h.index_format(),
        package.entries.len(),
        package.holes.len()
    );
    for anomaly in &package.anomalies {
        println!("anomaly: {anomaly:?}");
    }
    for entry in &package.entries {
        let size = match entry.dir_size {
            Some(unc) if package.is_compressed(entry) => format!("{:>9} (packed {})", unc, entry.size),
            _ => format!("{:>9}", entry.size),
        };
        println!("{:<34} {size}", entry.key.to_string());
    }
    Ok(())
}

fn unpack(
    config: Option<&std::path::Path>,
    path: &std::path::Path,
    out: &std::path::Path,
    no_game_names: bool,
) -> Result<()> {
    let package = Package::open(path)?;
    let game = if no_game_names {
        None
    } else {
        Some(Package::open(Config::load(config)?.objects_package()?)?)
    };
    let base = game.as_ref().map(|g| PackageSymbols::new(g));
    let unpacked = source::unpack(&package, base.as_ref())?;
    unpacked.tree.write(out)?;
    println!(
        "wrote {} files to {}: {} BHAVs as .sasm, {} resources as TOML",
        unpacked.tree.files.len(),
        out.display(),
        unpacked.sasm,
        unpacked.toml
    );
    if unpacked.english_only > 0 {
        println!(
            "{} model, animation and other name tables keep only US English, the language the game reads them in",
            unpacked.english_only
        );
    }
    for (key, why) in &unpacked.kept_raw {
        println!("kept {key} raw: {why}");
    }
    Ok(())
}

fn build(config: Option<&std::path::Path>, dir: &std::path::Path, out: &std::path::Path) -> Result<()> {
    let tree = source::SourceTree::read(dir)?;
    let manifest = source::Manifest::of(&tree)?;
    let game = if manifest.names == source::Names::Game || manifest.omit_unchanged {
        Some(Package::open(Config::load(config)?.objects_package()?)?)
    } else {
        None
    };
    let base = game.as_ref().map(|g| PackageSymbols::new(g));
    let (writer, report) = source::build(&tree, base.as_ref())?;
    std::fs::write(out, writer.write()?)?;
    for (path, text) in &report.sidecars {
        let path = dir.join(path);
        match text {
            Some(text) => std::fs::write(&path, text)?,
            None => std::fs::remove_file(&path)?,
        }
    }
    for (sidecar, key, name) in &report.allocated {
        println!(
            "allocated {} 0x{:04X} for {name:?}, recorded in {sidecar}",
            key.type_id, key.instance
        );
    }
    match report.omitted {
        0 => println!("wrote {}", out.display()),
        n => println!(
            "wrote {}, leaving out {n} resources identical to the game's",
            out.display()
        ),
    }
    Ok(())
}

fn set(file: &std::path::Path, key: &str, value: Option<&str>) -> Result<()> {
    let text = std::fs::read_to_string(file)?;
    let name = file.display().to_string();
    let edited = source::set_field(&name, &text, key, value)?.apply(&text);
    // The file's place in its tree says which form it is.
    let path = name.replace('\\', "/");
    source::check_file(&path, edited.as_bytes()).with_context(|| format!("{name} is left as it was"))?;
    std::fs::write(file, edited)?;
    Ok(())
}

fn parse_hex(s: &str) -> Result<u32, std::num::ParseIntError> {
    u32::from_str_radix(s.trim_start_matches("0x"), 16)
}

fn str_table(path: &std::path::Path, group: u32, instance: u32, language: u8) -> Result<()> {
    let package = Package::open(path)?;
    let entry = package
        .entries
        .iter()
        .find(|e| {
            [TypeId::STR, TypeId::TTAS, TypeId::CTSS].contains(&e.key.type_id)
                && e.key.group == group
                && e.key.instance == instance
        })
        .ok_or_else(|| anyhow::anyhow!("no string table {group:08X} {instance:08X}"))?;
    let table = StrTable::parse(&package.read(entry)?)?;
    println!("{} {:?}", entry.key, table.format);
    let mut index = std::collections::HashMap::<u8, usize>::new();
    for e in &table.entries {
        let i = index.entry(e.language).or_default();
        if language == 0 || e.language == language {
            let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
            print!("[{}] {:#04X} {}", e.language, *i, text(&e.value));
            if !e.description.is_empty() {
                print!("  -- {}", text(&e.description));
            }
            println!();
        }
        *i += 1;
    }
    Ok(())
}
