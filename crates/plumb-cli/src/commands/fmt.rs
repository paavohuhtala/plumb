//! `plumb fmt`: a source tree's `.sima` files in canonical form, comments kept.

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::Args;
use plumb_core::Package;
use plumb_source::{self as source, PackageSymbols};

use crate::context::Context;

/// Format a source tree's `.sima` files, keeping their comments.
#[derive(Args)]
pub struct Fmt {
    source: PathBuf,
    /// Files or folders of the tree to format, relative to it (default: all).
    paths: Vec<String>,
    /// List the files that aren't formatted instead, and fail if there are any.
    #[arg(long)]
    check: bool,
}

impl Fmt {
    pub fn run(self, cx: &Context) -> Result<()> {
        let dir = &self.source;
        if !self.check {
            cx.check_output(dir)?;
        }
        let tree = source::SourceTree::read(dir)?;
        let manifest = source::Manifest::of(&tree)?;
        let game = if manifest.names == source::Names::Game || manifest.omit_unchanged {
            Some(Package::open(cx.config()?.objects_package()?)?)
        } else {
            None
        };
        let base = game.as_ref().map(|g| PackageSymbols::new(g));
        let paths: Vec<String> = self.paths.iter().map(|p| p.replace('\\', "/")).collect();
        let paths = (!paths.is_empty()).then_some(paths.as_slice());
        let formatted = sima_source::format(&tree, base.as_ref(), paths)?;
        let (mut changed, mut failed) = (Vec::new(), 0);
        for (path, result) in &formatted {
            match result {
                Ok(text) if tree.files.get(path).map(Vec::as_slice) != Some(text.as_bytes()) => {
                    if !self.check {
                        std::fs::write(dir.join(path), text)?;
                    }
                    changed.push(path.as_str());
                }
                Ok(_) => {}
                Err(d) => {
                    eprintln!("error: {d}");
                    failed += 1;
                }
            }
        }
        if self.check {
            for path in &changed {
                println!("{path}");
            }
        } else {
            println!("formatted {} of {} files", changed.len(), formatted.len());
        }
        if failed > 0 {
            bail!("{failed} files don't parse");
        }
        if self.check && !changed.is_empty() {
            bail!("{} files aren't formatted", changed.len());
        }
        Ok(())
    }
}
