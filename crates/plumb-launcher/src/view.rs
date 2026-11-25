//! Pushes the state into the window's `Data`. The list models live as long as the window, and a
//! refresh updates only the rows that changed, so a click doesn't rebuild every row.

use std::rc::Rc;

use plumb_mods::Reason;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    App, Data, Fact, ListRow, Mark, ModRow, NewRow, Note, PackageRow, ProblemRow, Status, SuggestionRow,
    state::{SortBy, State, tab},
};

/// Where found files come from, as the Source column says it.
pub const FOUND_SOURCE: &str = "Downloads folder";

pub struct Models {
    mods: Rc<VecModel<ModRow>>,
    packages: Rc<VecModel<PackageRow>>,
    new_mods: Rc<VecModel<NewRow>>,
    suggestions: Rc<VecModel<SuggestionRow>>,
    unreadable: Rc<VecModel<ProblemRow>>,
    duplicates: Rc<VecModel<ProblemRow>>,
    facts: Rc<VecModel<Fact>>,
    notes: Rc<VecModel<Note>>,
    detail_rows: Rc<VecModel<ListRow>>,
}

impl Models {
    pub fn new(ui: &App) -> Self {
        let models = Self {
            mods: Rc::default(),
            packages: Rc::default(),
            new_mods: Rc::default(),
            suggestions: Rc::default(),
            unreadable: Rc::default(),
            duplicates: Rc::default(),
            facts: Rc::default(),
            notes: Rc::default(),
            detail_rows: Rc::default(),
        };
        let data = ui.global::<Data>();
        data.set_mods(ModelRc::from(models.mods.clone()));
        data.set_packages(ModelRc::from(models.packages.clone()));
        data.set_new_mods(ModelRc::from(models.new_mods.clone()));
        data.set_suggestions(ModelRc::from(models.suggestions.clone()));
        data.set_unreadable(ModelRc::from(models.unreadable.clone()));
        data.set_duplicates(ModelRc::from(models.duplicates.clone()));
        data.set_detail_facts(ModelRc::from(models.facts.clone()));
        data.set_detail_notes(ModelRc::from(models.notes.clone()));
        data.set_detail_rows(ModelRc::from(models.detail_rows.clone()));
        models
    }
}

/// Replaces a model's rows, touching only the ones that changed when the count is the same.
fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    if model.row_count() == rows.len() {
        for (i, row) in rows.into_iter().enumerate() {
            if model.row_data(i).as_ref() != Some(&row) {
                model.set_row_data(i, row);
            }
        }
    } else {
        model.set_vec(rows);
    }
}

fn s(text: impl AsRef<str>) -> SharedString {
    text.as_ref().into()
}

fn fact(label: &str, value: impl AsRef<str>) -> Fact {
    Fact {
        label: s(label),
        value: s(value),
    }
}

pub fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1u64 << 20) as f64),
        b => format!("{} KB", b.div_ceil(1024)),
    }
}

/// A date from seconds since 1970, as YYYY-MM-DD.
fn date(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn refresh(ui: &App, state: &State, models: &Models) {
    let data = ui.global::<Data>();
    data.set_has_install(state.install.is_some());
    data.set_screen(state.screen);
    data.set_tab(state.tab);
    if let Some(install) = &state.install {
        data.set_install_name(s(&install.name));
    }
    if let Some(profile) = &state.profile {
        data.set_profile_name(s(&profile.name));
    }
    data.set_loading(state.loaded.is_none());
    data.set_refreshing(state.loading && state.loaded.is_some());
    data.set_error(s(state.error.as_deref().unwrap_or_default()));
    data.set_notice(s(state.notice.as_deref().unwrap_or_default()));
    // Text the player edits is pushed only when it differs, so the caret stays put.
    if data.get_search() != state.search.as_str() {
        data.set_search(s(&state.search));
    }
    if data.get_package_search() != state.package_search.as_str() {
        data.set_package_search(s(&state.package_search));
    }
    data.set_filter(i32::from(state.only_new));

    let (Some(list), Some(loaded)) = (&state.list, &state.loaded) else {
        return;
    };
    let packages = &loaded.inventory.packages;
    data.set_mod_count(list.mods.len() as i32);
    data.set_package_count(packages.len() as i32);
    data.set_new_count(list.new_count() as i32);
    data.set_problem_count(state.problem_count() as i32);

    // Mods.
    let mod_row = |i: usize| {
        let m = &list.mods[i];
        let error = m.packages.iter().any(|&p| packages[p].error.is_some());
        ModRow {
            index: i as i32,
            name: s(&m.name),
            parts: m.packages.len() as i32,
            status: if error {
                Status::Error
            } else if m.new {
                Status::New
            } else {
                Status::None
            },
            selected: state.selected.contains(&i),
            grouped: m.record.is_some() && m.packages.len() > 1,
            new: m.new,
        }
    };
    let order = state.mod_order();
    data.set_shown_count(order.len() as i32);
    sync(&models.mods, order.iter().map(|&i| mod_row(i)).collect());
    let (by, ascending) = state.sort;
    data.set_sort_column(s(if by == SortBy::Name { "name" } else { "parts" }));
    data.set_sort_ascending(ascending);
    data.set_selected_count(state.selected.len() as i32);
    data.set_selection_has_new(state.selected.iter().any(|&i| list.mods[i].new));
    if let Some(menu) = state.menu.filter(|&m| m < list.mods.len()) {
        data.set_menu_mod(mod_row(menu));
    }

    // Load order.
    let mod_of = state.mod_of();
    let search = state.package_search.to_lowercase();
    let rows: Vec<PackageRow> = (0..packages.len())
        .filter(|&i| {
            search.is_empty()
                || packages[i].file_name.to_lowercase().contains(&search)
                || mod_of[i].is_some_and(|m| list.mods[m].name.to_lowercase().contains(&search))
        })
        .map(|i| {
            let p = &packages[i];
            PackageRow {
                index: i as i32,
                position: s((p.position + 1).to_string()),
                name: s(&p.file_name),
                mod_name: s(mod_of[i].map(|m| list.mods[m].name.as_str()).unwrap_or_default()),
                mark: if p.error.is_some() {
                    Mark::Error
                } else if p.duplicate_of.is_some() {
                    Mark::Warn
                } else {
                    Mark::None
                },
                selected: state.package == Some(i),
            }
        })
        .collect();
    data.set_shown_packages(rows.len() as i32);
    if state.reveal_package
        && let Some(row) = state
            .package
            .and_then(|p| rows.iter().position(|r| r.index == p as i32))
    {
        data.set_scroll_row(row as i32);
        data.set_scroll_token(data.get_scroll_token() + 1);
    }
    sync(&models.packages, rows);

    // Add mods.
    sync(
        &models.new_mods,
        state
            .new_mods()
            .into_iter()
            .map(|i| {
                let m = &list.mods[i];
                let added = m.packages.iter().filter_map(|&p| packages[p].created).max();
                NewRow {
                    index: i as i32,
                    name: s(&m.name),
                    source: s(FOUND_SOURCE),
                    added: s(added.map(date).unwrap_or_default()),
                    parts: m.packages.len() as i32,
                }
            })
            .collect(),
    );
    sync(
        &models.suggestions,
        list.suggestions
            .iter()
            .enumerate()
            .map(|(i, suggestion)| {
                let (reason, detail) = match &suggestion.reason {
                    Reason::SameFolder(_) => ("Same folder", String::new()),
                    Reason::SharedPrefix(prefix) => ("Shared prefix", prefix.clone()),
                };
                SuggestionRow {
                    index: i as i32,
                    name: s(suggestion.name()),
                    reason: s(reason),
                    detail: s(detail),
                    parts: suggestion.packages.len() as i32,
                    checked: state.checked.contains(&i),
                    selected: state.suggestion == Some(i),
                }
            })
            .collect(),
    );
    data.set_checked_count(state.checked.len() as i32);
    data.set_checked_packages(
        state
            .checked
            .iter()
            .map(|&i| list.suggestions[i].packages.len())
            .sum::<usize>() as i32,
    );

    // Problems.
    sync(
        &models.unreadable,
        (0..packages.len())
            .filter_map(|i| {
                let e = packages[i].error.as_ref()?;
                Some(ProblemRow {
                    index: i as i32,
                    path: s(&packages[i].rel),
                    line: s(e),
                })
            })
            .collect(),
    );
    sync(
        &models.duplicates,
        (0..packages.len())
            .filter_map(|i| {
                let first = packages[i].duplicate_of?;
                Some(ProblemRow {
                    index: i as i32,
                    path: s(&packages[i].rel),
                    line: s(format!("Same contents as {}", packages[first].rel)),
                })
            })
            .collect(),
    );

    detail(ui, state, models, &mod_of);
}

/// The detail pane for the current tab's selection.
fn detail(ui: &App, state: &State, models: &Models, mod_of: &[Option<usize>]) {
    let data = ui.global::<Data>();
    let (Some(list), Some(loaded)) = (&state.list, &state.loaded) else {
        return;
    };
    let packages = &loaded.inventory.packages;
    let part = |i: usize| {
        let p = &packages[i];
        let (mark, hint) = match (&p.error, p.duplicate_of) {
            (Some(e), _) => (Mark::Error, e.clone()),
            (None, Some(first)) => (Mark::Warn, format!("Same contents as {}", packages[first].rel)),
            (None, None) => (Mark::None, String::new()),
        };
        ListRow {
            index: i as i32,
            name: s(&p.file_name),
            size: s(size(p.size)),
            mark,
            hint: s(hint),
        }
    };

    let mut title = String::new();
    let mut mono = false;
    let mut facts = Vec::new();
    let mut notes = Vec::new();
    let mut label = "";
    let mut rows = Vec::new();
    let shown = match state.tab {
        tab::MODS if state.selected.len() == 1 => {
            let m = &list.mods[*state.selected.first().unwrap()];
            title = m.name.clone();
            facts.push(fact("Source", crate::view::FOUND_SOURCE));
            facts.push(fact("Folder", &m.folder));
            if m.new {
                facts.push(fact("Status", "New"));
            }
            label = "PARTS";
            rows = m.packages.iter().map(|&i| part(i)).collect();
            true
        }
        tab::MODS if !state.selected.is_empty() => {
            let total: u64 = state.selected.iter().map(|&i| list.mods[i].size).sum();
            let parts: usize = state.selected.iter().map(|&i| list.mods[i].packages.len()).sum();
            title = format!("{} mods", state.selected.len());
            facts.push(fact("Parts", parts.to_string()));
            facts.push(fact("Size", size(total)));
            label = "MODS";
            rows = state
                .selected
                .iter()
                .map(|&i| ListRow {
                    index: -1,
                    name: s(&list.mods[i].name),
                    size: s(size(list.mods[i].size)),
                    mark: Mark::None,
                    hint: SharedString::new(),
                })
                .collect();
            true
        }
        tab::LOAD_ORDER if state.package.is_some() => {
            let i = state.package.unwrap();
            let p = &packages[i];
            title = p.file_name.clone();
            mono = true;
            if let Some(m) = mod_of[i] {
                facts.push(fact("Mod", &list.mods[m].name));
            }
            facts.push(fact("Position", format!("{} of {}", p.position + 1, packages.len())));
            facts.push(fact("Size", size(p.size)));
            facts.push(fact("Folder", &p.folder));
            if let Some(first) = p.duplicate_of {
                notes.push(Note {
                    mark: Mark::Warn,
                    text: s(format!("Same contents as {}", packages[first].file_name)),
                });
            }
            if let Some(e) = &p.error {
                notes.push(Note {
                    mark: Mark::Error,
                    text: s(e),
                });
            }
            true
        }
        tab::ADD_MODS if state.suggestion.is_some_and(|i| i < list.suggestions.len()) => {
            let suggestion = &list.suggestions[state.suggestion.unwrap()];
            title = suggestion.name();
            match &suggestion.reason {
                Reason::SameFolder(folder) => {
                    facts.push(fact("Reason", "Same folder"));
                    facts.push(fact("Folder", folder));
                }
                Reason::SharedPrefix(prefix) => {
                    facts.push(fact("Reason", "Shared prefix"));
                    facts.push(fact("Prefix", prefix));
                }
            }
            let total: u64 = suggestion.packages.iter().map(|&i| packages[i].size).sum();
            facts.push(fact("Size", size(total)));
            label = "PACKAGES";
            rows = suggestion.packages.iter().map(|&i| part(i)).collect();
            true
        }
        _ => false,
    };
    data.set_has_detail(shown);
    data.set_detail_title(s(title));
    data.set_detail_mono(mono);
    data.set_detail_list_label(s(label));
    sync(&models.facts, facts);
    sync(&models.notes, notes);
    sync(&models.detail_rows, rows);
}
