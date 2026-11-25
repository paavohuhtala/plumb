//! Plumb Launcher: profiles and mods for players, on `plumb-mods`
//! ([design](../../../docs/mod-manager-design.md)). The window is `ui/app.slint`; this side owns
//! the state ([`state`]), pushes it into the window ([`view`]) and answers its actions.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod state;
mod view;

use std::{
    cell::RefCell,
    collections::BTreeSet,
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

use plumb_mods::{DigestCache, Install, ProfileState, inventory};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use state::{Dialog, Loaded, SortBy, State};
use view::Models;

slint::include_modules!();

/// The window's state and models, shared by the action handlers.
#[derive(Clone)]
struct Ctx {
    ui: slint::Weak<App>,
    state: Rc<RefCell<State>>,
    models: Rc<Models>,
}

impl Ctx {
    /// Runs `f` on the state, then shows the result.
    fn run(&self, f: impl FnOnce(&App, &mut State)) {
        let Some(ui) = self.ui.upgrade() else { return };
        f(&ui, &mut self.state.borrow_mut());
        view::refresh(&ui, &self.state.borrow(), &self.models);
    }
}

fn main() -> Result<(), slint::PlatformError> {
    // The software renderer draws the same pixels without a GL context, which costs about 55 MB.
    if std::env::var_os("SLINT_BACKEND").is_none() {
        slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("software".into())
            .select()?;
    }
    let ui = App::new()?;
    if let Some(theme) = std::env::var("PLUMB_LAUNCHER_THEME")
        .ok()
        .and_then(|t| match t.as_str() {
            "light" => Some(ThemePreference::Light),
            "dark" => Some(ThemePreference::Dark),
            _ => None,
        })
    {
        ui.global::<Theme>().set_preference(theme);
    }
    let ctx = Ctx {
        ui: ui.as_weak(),
        state: Rc::new(RefCell::new(State::new(find_install()))),
        models: Rc::new(Models::new(&ui)),
    };
    view::refresh(&ui, &ctx.state.borrow(), &ctx.models);
    wire(&ui, &ctx);
    load(&ctx);
    watch_game(&ui);
    ui.run()
}

fn wire(ui: &App, ctx: &Ctx) {
    let a = ui.global::<Actions>();
    macro_rules! on {
        ($name:ident, |$ui:pat_param, $s:pat_param $(, $arg:ident)*| $body:expr) => {{
            let c = ctx.clone();
            a.$name(move |$($arg),*| c.run(|$ui, $s| $body));
        }};
    }

    on!(on_open_profile, |_, s| s.screen = 1);
    on!(on_go_home, |_, s| s.screen = 0);
    on!(on_set_tab, |_, s, tab| s.tab = tab);
    {
        let c = ctx.clone();
        a.on_refresh(move || load(&c));
    }
    on!(on_play, |ui, s| {
        if let (Some(install), Some(profile)) = (&s.install, &s.profile) {
            match plumb_mods::launch(install, profile) {
                Ok(_) => {
                    ui.global::<Data>().set_game_running(true);
                    s.error = None;
                    s.notice = None;
                }
                Err(e) => s.error = Some(format!("{e:#}")),
            }
        }
    });

    // Mods.
    on!(on_row_pointer, |_, s, index, control, shift| s.select_mod(
        index as usize,
        control,
        shift
    ));
    on!(on_row_context, |_, s, index| s.context_mod(index as usize));
    on!(on_context_for_selection, |_, s| {
        s.menu = s
            .anchor
            .filter(|a| s.selected.contains(a))
            .or(s.selected.first().copied());
    });
    on!(on_sort_by, |_, s, column| {
        let by = if column == "parts" { SortBy::Parts } else { SortBy::Name };
        let (current, ascending) = s.sort;
        s.sort = if current == by { (by, !ascending) } else { (by, true) };
    });
    on!(on_search_changed, |ui, s| s.search =
        ui.global::<Data>().get_search().into());
    on!(on_filter_changed, |ui, s| s.only_new =
        ui.global::<Data>().get_filter() == 1);
    on!(on_clear_selection, |_, s| s.clear_selection());
    on!(on_group_selected, |ui, s| {
        let Some(list) = &s.list else { return };
        let mods: Vec<usize> = s.selected.iter().copied().collect();
        let Some(&first) = mods.first() else { return };
        open_dialog(ui, "Group as one mod", "Group", &list.mods[first].name);
        s.dialog = Some(Dialog::Group(mods));
    });
    on!(on_rename, |ui, s, index| {
        let Some(list) = &s.list else { return };
        open_dialog(ui, "Rename mod", "Rename", &list.mods[index as usize].name);
        s.dialog = Some(Dialog::Rename(index as usize));
    });
    on!(on_ungroup, |_, s, index| s.ungroup(index as usize));
    on!(on_mark_reviewed, |_, s, index| s.mark_reviewed(&[index as usize]));
    on!(on_mark_selected_reviewed, |_, s| {
        let new: Vec<usize> = s
            .selected
            .iter()
            .copied()
            .filter(|&i| s.list.as_ref().is_some_and(|l| l.mods[i].new))
            .collect();
        s.mark_reviewed(&new);
    });
    on!(on_mark_all_reviewed, |_, s| {
        let new = s.new_mods();
        s.mark_reviewed(&new);
    });
    on!(on_show_mod_in_folder, |_, s, index| {
        if let (Some(p), Some(loaded)) = (s.first_package(index as usize), &s.loaded) {
            show_in_folder(&loaded.inventory.packages[p].path);
        }
    });
    on!(on_show_in_load_order, |_, s, index| {
        if let Some(p) = s.first_package(index as usize) {
            s.show_package(p);
        }
    });
    on!(on_show_mod, |_, s, index| s.show_mod(index as usize));

    // Packages.
    on!(on_package_pointer, |_, s, index| s.package = Some(index as usize));
    on!(on_package_search_changed, |ui, s| s.package_search =
        ui.global::<Data>().get_package_search().into());
    on!(on_show_package_mod, |_, s, index| {
        if let Some(m) = s.mod_of().get(index as usize).copied().flatten() {
            s.show_mod(m);
        }
    });
    on!(on_show_package_in_folder, |_, s, index| {
        if let Some(p) = s.loaded.as_ref().and_then(|l| l.inventory.packages.get(index as usize)) {
            show_in_folder(&p.path);
        }
    });
    on!(on_show_package_in_load_order, |_, s, index| s
        .show_package(index as usize));

    // Suggestions.
    on!(on_suggestion_pointer, |_, s, index| s.suggestion = Some(index as usize));
    on!(on_toggle_suggestion, |_, s, index| {
        let index = index as usize;
        if !s.checked.remove(&index) {
            s.checked.insert(index);
        }
    });
    on!(on_group_checked, |_, s| s.group_checked());
    on!(on_clear_checked, |_, s| s.checked = BTreeSet::new());
    on!(on_dismiss, |_, s, index| s.dismiss(index as usize));

    on!(on_dialog_accept, |ui, s| {
        let data = ui.global::<Data>();
        let name = data.get_dialog_name().trim().to_owned();
        data.set_dialog_open(false);
        match s.dialog.take() {
            Some(_) if name.is_empty() => {}
            Some(Dialog::Rename(index)) => s.rename(index, &name),
            Some(Dialog::Group(mods)) => s.group(&name, &mods),
            None => {}
        }
    });
}

fn open_dialog(ui: &App, title: &str, verb: &str, name: &str) {
    let data = ui.global::<Data>();
    data.set_dialog_title(title.into());
    data.set_dialog_verb(verb.into());
    data.set_dialog_name(name.into());
    data.set_dialog_open(true);
}

/// Reads the profile on a thread. Unchanged packages come from the digest cache, so this is
/// cheap enough to run whenever the window gets focus.
fn load(ctx: &Ctx) {
    let profile = {
        let mut s = ctx.state.borrow_mut();
        if s.loading {
            return;
        }
        let Some(profile) = s.profile.clone() else { return };
        s.loading = true;
        profile
    };
    if let Some(ui) = ctx.ui.upgrade() {
        view::refresh(&ui, &ctx.state.borrow(), &ctx.models);
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| -> anyhow::Result<Loaded> {
            let mut cache = DigestCache::open_default()?;
            let inventory = inventory(&profile, &mut cache);
            cache.save()?;
            let mut state = ProfileState::load(&profile.id)?;
            if state.see(inventory.packages.iter().filter_map(|p| p.digest)) {
                state.save()?;
            }
            Ok(Loaded { inventory, state })
        })();
        let _ = tx.send(result);
    });
    // The state isn't Send, so the result is picked up on the UI thread.
    let timer = Rc::new(slint::Timer::default());
    let held = timer.clone();
    let ctx = ctx.clone();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(50), move || {
        let Ok(result) = rx.try_recv() else { return };
        held.stop();
        let first = ctx.state.borrow().loaded.is_none();
        ctx.run(|_, s| {
            s.loading = false;
            match result {
                Ok(loaded) => s.loaded(loaded),
                Err(e) => s.error = Some(format!("Couldn't read the profile: {e:#}")),
            }
            if first {
                capture_view(s);
            }
        });
        if first && let Some(ui) = ctx.ui.upgrade() {
            capture(&ui);
        }
    });
}

/// Checks every few seconds whether the game runs.
fn watch_game(ui: &App) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        loop {
            let running = plumb_mods::game_running();
            let weak = weak.clone();
            if slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.global::<Data>().set_game_running(running);
                }
            })
            .is_err()
            {
                return;
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });
}

/// With `PLUMB_LAUNCHER_CAPTURE`, opens the view `PLUMB_LAUNCHER_VIEW` names, with something
/// selected so the detail pane shows: home, mods, mods-many, order, add, problems, menu, filter.
fn capture_view(s: &mut State) {
    if std::env::var_os("PLUMB_LAUNCHER_CAPTURE").is_none() {
        return;
    }
    let view = std::env::var("PLUMB_LAUNCHER_VIEW").unwrap_or_default();
    let Some(list) = &s.list else { return };
    let first_group = list.mods.iter().position(|m| m.packages.len() > 1).unwrap_or(0);
    let suggestions = list.suggestions.len();
    let mods = list.mods.len();
    if view == "home" || view.is_empty() {
        return;
    }
    s.screen = 1;
    s.selected = BTreeSet::from([first_group]);
    s.anchor = Some(first_group);
    s.menu = Some(first_group);
    match view.as_str() {
        "mods-many" => s.selected = (0..mods.min(4)).collect(),
        "order" => {
            if let Some(p) = s.first_package(first_group) {
                s.show_package(p);
            }
        }
        "add" => {
            s.tab = state::tab::ADD_MODS;
            s.checked = (0..suggestions.min(3)).collect();
            s.suggestion = (suggestions > 0).then_some(0);
        }
        "problems" => s.tab = 3,
        _ => {}
    }
}

/// With `PLUMB_LAUNCHER_CAPTURE=<file.png>`, saves a screenshot once the profile is shown and
/// quits.
fn capture(ui: &App) {
    let Some(path) = std::env::var_os("PLUMB_LAUNCHER_CAPTURE").map(PathBuf::from) else {
        return;
    };
    match std::env::var("PLUMB_LAUNCHER_VIEW").as_deref() {
        Ok("menu") => {
            let menu = ui.global::<MenuState>();
            menu.set_kind("mod".into());
            menu.set_x(190.0);
            menu.set_y(222.0);
            menu.set_highlighted(1);
            menu.set_open(true);
        }
        Ok("filter") => {
            let list = ui.global::<DropdownState>();
            list.set_items(ModelRc::new(VecModel::from(vec![
                SharedString::from("All mods"),
                SharedString::from("New"),
            ])));
            list.set_current(0);
            list.set_highlighted(1);
            list.set_token(1);
            list.set_anchor_x(284.0);
            list.set_anchor_y(94.0);
            list.set_anchor_width(130.0);
            list.set_anchor_height(28.0);
            list.set_open(true);
        }
        _ => {}
    }
    let weak = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(600), move || {
        let Some(ui) = weak.upgrade() else { return };
        match ui.window().take_snapshot() {
            Ok(buffer) => {
                let (w, h) = (buffer.width(), buffer.height());
                if let Some(image) = image::RgbaImage::from_raw(w, h, buffer.as_bytes().to_vec())
                    && let Err(e) = image.save(&path)
                {
                    eprintln!("saving {}: {e}", path.display());
                }
            }
            Err(e) => eprintln!("snapshot: {e}"),
        }
        let _ = slint::quit_event_loop();
    });
}

/// The install `PLUMB_CONFIG` or `plumb.local.toml` names, for development; otherwise the one
/// the game's installer registered.
fn find_install() -> Option<Install> {
    let config = std::env::var_os("PLUMB_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("plumb.local.toml"));
    if let Ok(text) = std::fs::read_to_string(&config) {
        let value = |name: &str| {
            text.lines().find_map(|line| {
                let (key, rest) = line.split_once('=')?;
                (key.trim() == name).then(|| PathBuf::from(rest.trim().trim_matches(['\'', '"'])))
            })
        };
        if let (Some(game), Some(user)) = (value("game_dir"), value("user_dir")) {
            return Some(Install::new(&game, &user));
        }
    }
    Install::detect()
}

fn show_in_folder(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer parses its own command line: the path is quoted as part of the one argument,
        // which `arg` would quote as a whole and make Explorer open Documents instead.
        let _ = std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}
