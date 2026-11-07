//! `plumb game screenshot`: the running game's next frame as a PNG.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde_json::json;

use super::Client;
use crate::context::Context;

pub(super) fn run(cx: &Context, out: &Path) -> Result<()> {
    let out = std::path::absolute(out)?;
    cx.check_output(&out)?;
    // The plugin writes only into its capture folder; the file is moved from there.
    let name = out.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let reply = Client::connect_running()?.request(json!({ "cmd": "screenshot", "name": name }))?;
    let captured = PathBuf::from(
        reply["path"]
            .as_str()
            .context("the plugin didn't say where it wrote the file")?,
    );
    std::fs::copy(&captured, &out).with_context(|| format!("copying {} to {}", captured.display(), out.display()))?;
    let _ = std::fs::remove_file(&captured);
    println!("{}x{} {}", reply["width"], reply["height"], out.display());
    Ok(())
}
