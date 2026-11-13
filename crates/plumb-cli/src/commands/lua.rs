//! The game's Lua: LuaLS stubs for the engine API (`plumb_server::lua`) and scripts as source.

use std::fmt::Write as _;
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use clap::Subcommand;
use lua50::Chunk;
use plumb_api as api;
use plumb_core::{Package, TypeId, install};
use plumb_resources::Olua;
use plumb_server::{lua, workspace};

use crate::context::Context;

#[derive(Subcommand)]
pub enum Command {
    /// A LuaLS definition file (`---@meta`) for the engine API one Lua state sees.
    Stubs {
        /// `vm`, the state primitive 0x7E scripts run in, or `ui`.
        #[arg(long, default_value = "vm")]
        state: String,
        /// Write here instead of standard output.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// A Lua script as source that `luac -s` compiles back to the same bytes. Takes a `.luac`,
    /// `.objLua` or `.globalObjLua` file, a key URI (`plumb:OLUA/...`, `plumb:lua/<name>`), or
    /// a script name in the newest pack's `ObjectScripts.package`, exact or in any case.
    Decompile {
        target: String,
        /// The listing of the chunk's instructions instead, which always works.
        #[arg(long)]
        disasm: bool,
        /// Write here instead of standard output.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
}

impl Command {
    pub fn run(self, cx: &Context) -> Result<()> {
        match self {
            Self::Stubs { state, out } => {
                let text = stubs(lua::api(), &state)?;
                match out {
                    Some(path) => {
                        cx.check_output(&path)?;
                        std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
                    }
                    None => {
                        print!("{text}");
                        Ok(())
                    }
                }
            }
            Self::Decompile { target, disasm, out } => {
                let text = script_text(cx, &target, disasm)?;
                match out {
                    Some(path) => {
                        cx.check_output(&path)?;
                        std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
                    }
                    None => {
                        print!("{text}");
                        Ok(())
                    }
                }
            }
        }
    }
}

/// The source or listing of the script `target` names.
fn script_text(cx: &Context, target: &str, disasm: bool) -> Result<String> {
    let path = std::path::Path::new(target);
    if path.is_file() {
        let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let kind = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("globalObjLua")) {
            "GLUA"
        } else {
            "OLUA"
        };
        let chunk = match Chunk::read(&data) {
            Ok(chunk) => chunk,
            // A script resource as `plumb unpack` writes it: the container, then the chunk.
            Err(_) => Olua::parse(&data)
                .map_err(anyhow::Error::from)
                .and_then(|o| o.chunk().map_err(anyhow::Error::from))
                .with_context(|| format!("{target} is not a Lua 5.0 chunk"))?,
        };
        return render(&chunk, &format!("{kind} {name}"), disasm);
    }
    if target.starts_with("plumb:") {
        let index = cx.setup()?.paths.open()?;
        let view = if disasm {
            lua::LuaView::Listing
        } else {
            lua::LuaView::Source
        };
        let read = workspace::read_copy_view(&index, &index.groups()?, target, None, view)?;
        let note = read.note.unwrap_or_default();
        if let Some((_, why)) = note.split_once("can't decompile ") {
            bail!("can't decompile {why}; --disasm lists the instructions");
        }
        return read
            .text
            .with_context(|| format!("{target} is not a Lua script: {note}"));
    }
    let (kind, data) = find_script(cx, target)?;
    let olua = Olua::parse(&data)?;
    render(&olua.chunk()?, &format!("{kind} {}", olua.name_lossy()), disasm)
}

fn render(chunk: &Chunk, header: &str, disasm: bool) -> Result<String> {
    if disasm {
        return Ok(format!("{header}\n\n{}", lua50::listing(chunk)));
    }
    lua50::decompile::decompile_with(chunk, Some(header))
        .map_err(|e| anyhow::anyhow!("can't decompile ({e}); --disasm lists the instructions"))
}

/// The script called `name` in the newest pack's `ObjectScripts.package`: an exact match, else one
/// that differs in case; the later entry wins among equals, as in the game.
fn find_script(cx: &Context, name: &str) -> Result<(&'static str, Vec<u8>)> {
    let config = cx.config()?;
    let packs = install::find_uc_packs(&config.game_dir);
    let newest = packs.last().context("no game packs are installed")?;
    let path = newest.data_dir.join("Res/ObjectScripts/ObjectScripts.package");
    let package = Package::open(&path).with_context(|| format!("opening {}", path.display()))?;
    let mut exact = None;
    let mut folded = None;
    for entry in &package.entries {
        let type_id = entry.key.type_id;
        if type_id != TypeId::OLUA && type_id != TypeId::GLUA {
            continue;
        }
        let data = package.read(entry)?;
        let Ok(olua) = Olua::parse(&data) else { continue };
        let kind = if type_id == TypeId::OLUA { "OLUA" } else { "GLUA" };
        if olua.name == name.as_bytes() {
            exact = Some((kind, data.to_vec()));
        } else if olua.name.eq_ignore_ascii_case(name.as_bytes()) {
            folded = Some((kind, data.to_vec()));
        }
    }
    exact
        .or(folded)
        .with_context(|| format!("no script named {name} in {}", path.display()))
}

fn stubs(api: &api::LuaApi, state: &str) -> Result<String> {
    if !api.states.iter().any(|s| s.name == state) {
        bail!("unknown Lua state {state}: vm or ui");
    }
    let mut o = String::new();
    writeln!(o, "---@meta").unwrap();
    writeln!(
        o,
        "-- The Sims 2 engine API for Lua {} scripts in the {state} state, generated by `plumb lua stubs`\n\
         -- from what the Ultimate Collection's executable registers (docs/research/r3-lua-api.md).\n\
         -- No function yields. Parameter lists the analysis couldn't recover take `...`.\n",
        api.lua
    )
    .unwrap();
    let in_state = |f: &&api::LuaFunction| f.states.iter().any(|s| s == state);
    for owner in &api.owners {
        let functions: Vec<&api::LuaFunction> = owner.functions.iter().filter(in_state).collect();
        if owner.kind == api::LuaOwnerKind::Global {
            for c in &owner.constants {
                writeln!(o, "{} = {}", c.name, c.value).unwrap();
            }
            if !owner.constants.is_empty() {
                o.push('\n');
            }
        } else if !functions.is_empty() {
            writeln!(o, "---@class {}", owner.name).unwrap();
            writeln!(o, "{} = {{}}\n", owner.name).unwrap();
            if owner.kind == api::LuaOwnerKind::Class {
                writeln!(o, "---Makes an instance; methods are called on it with `:`.").unwrap();
                writeln!(o, "---@return {}", owner.name).unwrap();
                writeln!(o, "function {}.new() end\n", owner.name).unwrap();
            }
            for c in &owner.constants {
                writeln!(o, "{}.{} = {}", owner.name, c.name, c.value).unwrap();
            }
            if !owner.constants.is_empty() {
                o.push('\n');
            }
        }
        for f in functions {
            function(&mut o, owner, f, api);
        }
    }
    Ok(o)
}

fn function(o: &mut String, owner: &api::LuaOwner, f: &api::LuaFunction, api: &api::LuaApi) {
    let effect = api
        .effects
        .iter()
        .find(|e| e.name == f.effect)
        .map_or(f.effect.as_str(), |e| e.description.as_str());
    writeln!(o, "---Effect: {} ({effect}).", f.effect).unwrap();
    for e in &f.errors {
        writeln!(o, "---Raises \"{}\".", e.replace('"', "'")).unwrap();
    }
    let mut names = Vec::new();
    for p in &f.params {
        let name = format!("p{}", p.index);
        let types = if p.types.is_empty() {
            "any".to_owned()
        } else {
            p.types.join("|")
        };
        writeln!(o, "---@param {name} {types}").unwrap();
        names.push(name);
    }
    if f.variadic || f.params.is_empty() {
        writeln!(o, "---@param ... any").unwrap();
        names.push("...".to_owned());
    }
    for i in 0..f.results as usize {
        writeln!(o, "---@return {}", f.result_types.get(i).map_or("any", String::as_str)).unwrap();
    }
    let head = match (owner.kind, f.call.as_str()) {
        (api::LuaOwnerKind::Global, _) => f.name.clone(),
        (_, "method") => format!("{}:{}", owner.name, f.name),
        _ => format!("{}.{}", owner.name, f.name),
    };
    writeln!(o, "function {head}({}) end\n", names.join(", ")).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_stubs_for_both_states() {
        let vm = stubs(lua::api(), "vm").unwrap();
        assert!(vm.starts_with("---@meta"));
        assert!(vm.contains("function GetString(p1, p2, p3) end"));
        assert!(vm.contains("function nBusiness.LotHasBusiness(p1) end"));
        assert!(vm.contains("function Inventory.new() end"));
        let ui = stubs(lua::api(), "ui").unwrap();
        assert!(ui.contains("---@class Window"));
        assert!(stubs(lua::api(), "x").is_err());
    }

    #[test]
    fn renders_a_chunk_as_source_or_listing_and_says_why_it_cannot() {
        let mut chunk = Chunk::read(include_bytes!("../../../lua50/tests/fixtures/globals.luac")).unwrap();
        let source = render(&chunk, "OLUA Globals", false).unwrap();
        assert!(
            source.starts_with(
                "-- OLUA Globals
count = 0
"
            ),
            "{source}"
        );
        let listing = render(&chunk, "OLUA Globals", true).unwrap();
        assert!(
            listing.starts_with(
                "OLUA Globals

function main (params 0"
            ),
            "{listing}"
        );

        chunk
            .main
            .code
            .insert(0, lua50::Instruction::asbx(lua50::OpCode::Jmp, 0, 3));
        let err = render(&chunk, "OLUA Globals", false).unwrap_err().to_string();
        assert!(
            err.starts_with("can't decompile (main at ") && err.ends_with("--disasm lists the instructions"),
            "{err}"
        );
        assert!(render(&chunk, "OLUA Globals", true).is_ok());
    }
}
