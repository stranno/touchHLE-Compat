// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::quick::{self, Profiles, Setting, GLOBAL, GROUPS};
const ROWS: usize = 7;
const NAV: usize = 3;
const SCOPE: usize = 3;
const FIRST: usize = 4;
const FOOT: usize = FIRST + ROWS;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Demo,
    Scripts(bool),
    Home,
    Games,
    Group(usize),
    Values(usize, usize),
    Edit(usize, usize),
    Reset(Option<usize>),
}

struct Game {
    label: String,
    key: String,
    app: String,
    version: String,
}
struct Cell {
    button: id,
    title: id,
    value: id,
}

pub(super) struct Menu {
    root: id,
    field: id,
    cells: Vec<Cell>,
    colors: [id; 7],
    page: Page,
    offset: usize,
    games: Vec<Game>,
    scripts: Vec<String>,
    selected: usize,
    data: Profiles,
    base: Options,
    error: Option<String>,
    locked: bool,
}
fn rect(x: f32, y: f32, width: f32, height: f32) -> CGRect {
    CGRect {
        origin: CGPoint { x, y },
        size: CGSize { width, height },
    }
}
fn text(env: &mut Environment, label: id, value: &str) {
    let s = ns_string::from_rust_string(env, value.into());
    () = msg![env; label setText:s];
    release(env, s);
}
fn short(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    } else {
        s.into()
    }
}
impl Menu {
    pub(super) fn new(
        env: &mut Environment,
        delegate: id,
        parent: id,
        size: CGSize,
        apps: &[AppInfo],
    ) -> Self {
        let root: id = msg_class![env; UIView alloc];
        let w = size.width;
        let h = size.height;
        let root: id = msg![env; root initWithFrame:(rect(0.,0.,w,h))];
        let colors = [
            0x132b44u32,
            0x195776,
            0xf0f4f8,
            0xffffff,
            0x087665,
            0x49637a,
            0x9d3542,
        ]
        .map(|rgb| {
            let r = ((rgb >> 16) & 255) as f32 / 255.;
            let g = ((rgb >> 8) & 255) as f32 / 255.;
            let b = (rgb & 255) as f32 / 255.;
            let c: id =
                msg_class![env; UIColor colorWithRed:r green:g blue:b alpha:(1.0 as CGFloat)];
            msg![env; c retain]
        });
        () = msg![env; root setBackgroundColor:(colors[2])];
        () = msg![env; root setHidden:true];
        () = msg![env; parent addSubview:root];
        let selector = env.objc.lookup_selector("quickTap:").unwrap();
        let mut cells = Vec::new();
        let step = (h - 142.) / ROWS as f32;
        for i in 0..FOOT + 3 {
            let frame = match i {
                0 => rect(0., 0., 60., 44.),
                1 => rect(60., 0., w - 120., 44.),
                2 => rect(w - 60., 0., 60., 44.),
                SCOPE => rect(0., 44., w, 44.),
                _ if i < FOOT => rect(7., 93. + (i - FIRST) as f32 * step, w - 14., step - 2.),
                _ => rect(
                    7. + (i - FOOT) as f32 * (w - 11.) / 3.,
                    h - 46.,
                    (w - 11.) / 3. - 3.,
                    42.,
                ),
            };
            let button: id = msg_class![env; UIButton buttonWithType:UIButtonTypeCustom];
            () = msg![env; button setFrame:frame];
            () = msg![env; button addTarget:delegate action:selector forControlEvents:UIControlEventTouchUpInside];
            () = msg![env; root addSubview:button];
            let centered = i < NAV || i >= FOOT;
            let [title,value]=[false,true].map(|right|{
                let label:id=msg_class![env; UILabel alloc];
                let inset=if centered{0.}else{10.};
                let label:id=msg![env; label initWithFrame:(rect(inset,0.,frame.size.width-inset*2.,frame.size.height))];
                let clear:id=msg_class![env; UIColor clearColor];
                ()=msg![env; label setBackgroundColor:clear];
                ()=msg![env; label setUserInteractionEnabled:false];
                let align=if centered{UITextAlignmentCenter}else if right{UITextAlignmentRight}else{UITextAlignmentLeft};
                ()=msg![env; label setTextAlignment:align];
                let font:id=if right{msg_class![env; UIFont boldSystemFontOfSize:(13.0 as CGFloat)]}else if i==1{msg_class![env; UIFont boldSystemFontOfSize:(16.0 as CGFloat)]}else{msg_class![env; UIFont systemFontOfSize:(15.0 as CGFloat)]};
                ()=msg![env; label setFont:font];
                ()=msg![env; button addSubview:label];
                label
            });
            cells.push(Cell {
                button,
                title,
                value,
            });
        }
        let field: id = msg_class![env; UITextField alloc];
        let field: id = msg![env; field initWithFrame:(rect(9.,94.,w-18.,step-2.))];
        () = msg![env; field setBackgroundColor:(colors[3])];
        () = msg![env; field setDelegate:delegate];
        () = msg![env; field layoutSubviews];
        () = msg![env; root addSubview:field];
        let mut games = vec![Game {
            label: "All games".into(),
            key: GLOBAL.into(),
            app: String::new(),
            version: String::new(),
        }];
        for a in apps {
            let key = quick::scope(&a.bundle_id, &a.version);
            if !games.iter().any(|g| g.key == key) {
                games.push(Game {
                    label: format!("{}  {}", short(&a.display_name, 18), short(&a.version, 8)),
                    key,
                    app: a.bundle_id.clone(),
                    version: a.version.clone(),
                });
            }
        }
        let result = quick::load();
        let locked = result.is_err();
        if let Err(e) = &result {
            echo!("Quick options read error: {e}");
        }
        Self {
            root,
            field,
            cells,
            colors,
            page: Page::Home,
            offset: 0,
            games,
            scripts: vec![],
            selected: 0,
            data: result.unwrap_or_default(),
            base: Options::default(),
            error: None,
            locked,
        }
    }
    fn key(&self) -> &str {
        &self.games[self.selected].key
    }
    fn select(&mut self, idx: usize) {
        self.selected = idx;
        self.base = Options::default();
        if idx == 0 {
            return;
        }
        let game = &self.games[idx];
        let mut apply = |s: Result<Option<String>, String>| {
            if let Ok(Some(line)) = s {
                for arg in line.split_ascii_whitespace() {
                    let _ = self.base.parse_argument(arg);
                }
            }
        };
        if let Ok(mut f) = paths::ResourceFile::open(paths::DEFAULT_OPTIONS_FILE) {
            apply(crate::options::get_options_from_file(
                f.get(),
                &game.app,
                &game.version,
            ));
        }
        if let Ok(f) =
            std::fs::File::open(paths::user_data_base_path().join(paths::USER_OPTIONS_FILE))
        {
            apply(crate::options::get_options_from_file(
                f,
                &game.app,
                &game.version,
            ));
        }
        quick::apply(&self.data, GLOBAL, &mut self.base);
    }
    fn cell(&self, env: &mut Environment, i: usize, title: &str, val: &str, accent: bool) {
        let Cell {
            button,
            title: label,
            value,
        } = self.cells[i];
        let [bg, fg, tint] = if i < NAV {
            [0, 3, 3]
        } else if i == SCOPE {
            [
                if self.error.is_some() || self.locked {
                    6
                } else {
                    1
                },
                3,
                3,
            ]
        } else if i >= FOOT {
            [if accent { 4 } else { 1 }, 3, 3]
        } else {
            [3, 0, if accent { 4 } else { 5 }]
        };
        () = msg![env; button setHidden:false];
        () = msg![env; button setBackgroundColor:(self.colors[bg])];
        () = msg![env; label setTextColor:(self.colors[fg])];
        () = msg![env; value setTextColor:(self.colors[tint])];
        text(env, label, title);
        text(env, value, val);
    }
    fn count(&self) -> usize {
        match self.page {
            Page::Demo if self.selected == 0 => self.games.len().saturating_sub(1),
            Page::Scripts(_) => self.scripts.len(),
            Page::Home => GROUPS.len(),
            Page::Games => self.games.len(),
            Page::Group(g) => GROUPS[g].1.len(),
            Page::Values(g, k) => {
                let s = &GROUPS[g].1[k];
                1 + s.choices.len() + usize::from(s.edit.is_some())
            }
            _ => 0,
        }
    }
    fn render(&self, env: &mut Environment) {
        for c in &self.cells {
            () = msg![env; (c.button) setHidden:true];
        }
        () = msg![env; (self.field) setHidden:(!matches!(self.page,Page::Edit(..)))];
        let mut current = self.base.clone();
        quick::apply(&self.data, self.key(), &mut current);
        let heading = match self.page {
            Page::Demo => "Input demos",
            Page::Scripts(true) => "Loop script",
            Page::Scripts(false) => "Play script",
            Page::Home => "Quick options",
            Page::Games => "Choose profile",
            Page::Group(g) => GROUPS[g].0,
            Page::Values(g, k) | Page::Edit(g, k) => GROUPS[g].1[k].label,
            Page::Reset(_) => "Reset options",
        };
        self.cell(
            env,
            0,
            if self.page == Page::Home { "" } else { "Back" },
            "",
            false,
        );
        self.cell(env, 1, &short(heading, 20), "", false);
        self.cell(
            env,
            2,
            if matches!(self.page, Page::Edit(..)) {
                "Save"
            } else {
                "Done"
            },
            "",
            false,
        );
        if self.locked {
            self.cell(env, SCOPE, "Cannot read settings file", "", false);
            return;
        }
        if let Some(e) = &self.error {
            self.cell(env, SCOPE, e, "", false);
        } else if let Page::Edit(g, k) = self.page {
            self.cell(env, SCOPE, GROUPS[g].1[k].edit.unwrap(), "", false);
        } else if matches!(self.page, Page::Reset(..)) {
            self.cell(env, SCOPE, &self.games[self.selected].label, "", false);
        } else if self.page == Page::Demo && self.selected == 0 {
            self.cell(env, SCOPE, "Choose a game for demos", "", false);
        } else if self.page == Page::Games {
            self.cell(env, SCOPE, "Select a game or all games", "", false);
        } else {
            self.cell(
                env,
                SCOPE,
                &short(&self.games[self.selected].label, 25),
                "Change",
                false,
            );
        }
        let profile = self.data.get(self.key());
        let count = self.count();
        let row = |env: &mut Environment, i, title: &str, val: &str, accent| {
            self.cell(env, FIRST + i, title, val, accent)
        };
        for n in self.offset..count.min(self.offset + ROWS) {
            let i = n - self.offset;
            match self.page {
                Page::Home => {
                    let group = &GROUPS[n];
                    let saved = group
                        .1
                        .iter()
                        .filter(|s| profile.is_some_and(|p| p.contains_key(s.key)))
                        .count();
                    row(
                        env,
                        i,
                        group.0,
                        &if saved == 0 {
                            "›".into()
                        } else {
                            format!("{saved} saved  ›")
                        },
                        saved > 0,
                    );
                }
                Page::Demo => row(env, i, &short(&self.games[n + 1].label, 29), "›", true),
                Page::Scripts(_) => row(env, i, &short(&self.scripts[n], 33), "›", true),
                Page::Games => row(
                    env,
                    i,
                    &short(&self.games[n].label, 29),
                    if self.selected == n { "Active" } else { "›" },
                    true,
                ),
                Page::Group(g) => {
                    let s = &GROUPS[g].1[n];
                    let saved = profile.is_some_and(|p| p.contains_key(s.key));
                    let value = (s.read)(&current);
                    row(
                        env,
                        i,
                        s.label,
                        &short(&value, if s.label.len() > 16 { 9 } else { 16 }),
                        saved,
                    );
                }
                Page::Values(g, k) => {
                    let s = &GROUPS[g].1[k];
                    let v = profile.and_then(|p| p.get(s.key));
                    if n == 0 {
                        row(
                            env,
                            i,
                            "Use inherited value",
                            &short(&(s.read)(&self.base), 13),
                            v.is_none(),
                        );
                    } else if let Some(choice) = s.choices.get(n - 1) {
                        let on = v.is_some_and(|v| v == choice);
                        let label =
                            if s.key == "network_access" && *choice == "On" && self.selected == 0 {
                                "Allow for all games"
                            } else {
                                choice
                            };
                        row(env, i, label, if on { "Selected" } else { "" }, on);
                    } else {
                        row(
                            env,
                            i,
                            "Enter value…",
                            &short(&v.cloned().unwrap_or_default(), 14),
                            true,
                        );
                    }
                }
                _ => {}
            }
        }
        match self.page {
            Page::Edit(..) => {
                row(env, 1, "Save value", "Apply", true);
                row(env, 2, "Clear text", "", false);
            }
            Page::Demo if self.selected > 0 => {
                let mode = profile.and_then(|p| p.get("demo")).map(String::as_str);
                for (i, key) in [
                    "Use inherited value",
                    "Off",
                    "Record time",
                    "Record frames",
                    "Play script",
                    "Loop script",
                ]
                .iter()
                .enumerate()
                {
                    let selected = match i {
                        0 => mode.is_none(),
                        4 => mode.is_some_and(|s| s.starts_with("Play:")),
                        5 => mode.is_some_and(|s| s.starts_with("Loop:")),
                        _ => mode == Some(*key),
                    };
                    row(
                        env,
                        i,
                        key,
                        if selected { "Selected" } else { "" },
                        selected,
                    );
                }
                if let Some((_, name)) = mode.and_then(|s| s.split_once(':')) {
                    row(env, 6, &short(name, 34), "", true);
                }
            }
            Page::Scripts(_) if self.scripts.is_empty() => {
                row(env, 0, "No matching .jsonl files", "", false);
                row(env, 1, "Copy scripts next to the options file.", "", false);
            }
            Page::Reset(group) => {
                row(
                    env,
                    0,
                    if group.is_some() {
                        "Reset this category?"
                    } else {
                        "Reset this profile?"
                    },
                    "",
                    false,
                );
                row(env, 1, "Clear saved overrides", "Confirm", true);
                row(env, 2, "Cancel", "", false);
            }
            _ => {
                if self.page == Page::Home {
                    self.cell(env, FOOT, "Demos", "", true);
                }
                if self.offset > 0 {
                    self.cell(env, FOOT, "Previous", "", false);
                }
                if matches!(self.page, Page::Home | Page::Group(_)) {
                    self.cell(env, FOOT + 1, "Reset", "", false);
                } else if count > ROWS {
                    self.cell(
                        env,
                        FOOT + 1,
                        &format!("{} / {}", 1 + self.offset / ROWS, count.div_ceil(ROWS)),
                        "",
                        false,
                    );
                }
                if self.offset + ROWS < count {
                    self.cell(env, FOOT + 2, "Next", "", true);
                }
            }
        }
    }
    pub(super) fn show(&mut self, env: &mut Environment) {
        self.page = Page::Home;
        self.offset = 0;
        self.error = None;
        self.render(env);
        () = msg![env; (self.root) setHidden:false];
    }
    fn persist(&mut self, mut data: Profiles) -> bool {
        data.retain(|_, p| !p.is_empty());
        if let Err(e) = quick::save(&data) {
            echo!("Quick options write error: {e}");
            self.error = Some("Save failed. Check storage.".into());
            return false;
        }
        self.data = data;
        true
    }
    fn set(&mut self, s: &Setting, v: Option<&str>) -> bool {
        let mut data = self.data.clone();
        let p = data.entry(self.key().into()).or_default();
        if let Some(value) = v {
            if !s.apply(&mut Options::default(), value) {
                self.error = Some("Invalid value. Please retry.".into());
                return false;
            }
            p.insert(s.key.into(), value.into());
        } else {
            p.remove(s.key);
        }
        self.persist(data)
    }
    pub(super) fn tap(&mut self, env: &mut Environment, sender: id) {
        let i = if (sender == self.field || sender == self.cells[2].button)
            && matches!(self.page, Page::Edit(..))
        {
            FIRST + 1
        } else if let Some(i) = self.cells.iter().position(|c| c.button == sender) {
            i
        } else {
            return;
        };
        if i == 2 {
            () = msg![env; (self.root) setHidden:true];
            return;
        }
        if self.locked {
            return;
        }
        let old = self.page;
        self.error = None;
        if i == 0 {
            self.page = match old {
                Page::Scripts(_) => Page::Demo,
                Page::Values(g, _) => Page::Group(g),
                Page::Edit(g, k) => Page::Values(g, k),
                Page::Reset(Some(g)) => Page::Group(g),
                _ => Page::Home,
            };
        } else if i == SCOPE && !matches!(old, Page::Edit(..) | Page::Games | Page::Reset(_)) {
            self.page = Page::Games;
        } else if i == FOOT {
            if old == Page::Home {
                self.page = Page::Demo;
            } else {
                self.offset = self.offset.saturating_sub(ROWS);
            }
        } else if i == FOOT + 2 && self.offset + ROWS < self.count() {
            self.offset += ROWS;
        } else if i == FOOT + 1 {
            match old {
                Page::Home => self.page = Page::Reset(None),
                Page::Group(g) => self.page = Page::Reset(Some(g)),
                _ => {}
            }
        } else if (FIRST..FOOT).contains(&i) {
            let n = i - FIRST + self.offset;
            match old {
                Page::Demo if self.selected == 0 => {
                    self.select(n + 1);
                    self.offset = 0;
                }
                Page::Demo if n < 4 => {
                    let mode = [
                        None,
                        Some("Off"),
                        Some("Record time"),
                        Some("Record frames"),
                    ][n];
                    let mut data = self.data.clone();
                    let p = data.entry(self.key().into()).or_default();
                    if let Some(mode) = mode {
                        p.insert("demo".into(), mode.into());
                    } else {
                        p.remove("demo");
                    }
                    self.persist(data);
                }
                Page::Demo if n == 4 || n == 5 => {
                    let g = &self.games[self.selected];
                    self.scripts = crate::demo::scripts(&g.app, &g.version);
                    self.page = Page::Scripts(n == 5);
                }
                Page::Scripts(looping) if n < self.scripts.len() => {
                    let mode = if looping { "Loop" } else { "Play" };
                    let mut data = self.data.clone();
                    data.entry(self.key().into())
                        .or_default()
                        .insert("demo".into(), format!("{mode}:{}", self.scripts[n]));
                    if self.persist(data) {
                        self.page = Page::Demo;
                    }
                }
                Page::Home => self.page = Page::Group(n),
                Page::Games => {
                    self.select(n);
                    self.page = Page::Home;
                }
                Page::Group(g) => self.page = Page::Values(g, n),
                Page::Values(g, k) => {
                    let setting = &GROUPS[g].1[k];
                    if n > setting.choices.len() {
                        self.page = Page::Edit(g, k);
                        text(env, self.field, "");
                    } else if self.set(
                        setting,
                        if n == 0 {
                            None
                        } else {
                            Some(setting.choices[n - 1])
                        },
                    ) {
                        self.page = Page::Group(g);
                    }
                }
                Page::Edit(g, k) => {
                    if n == 1 {
                        let value: id = msg![env; (self.field) text];
                        let value = ns_string::to_rust_string(env, value);
                        if self.set(&GROUPS[g].1[k], Some(value.trim())) {
                            self.page = Page::Group(g);
                        }
                    } else if n == 2 {
                        text(env, self.field, "");
                    }
                }
                Page::Reset(group) if n == 1 || n == 2 => {
                    let mut data = self.data.clone();
                    if let Some(g) = group {
                        if let Some(p) = data.get_mut(self.key()) {
                            for s in GROUPS[g].1 {
                                p.remove(s.key);
                            }
                        }
                    } else {
                        data.remove(self.key());
                    }
                    if n == 2 || self.persist(data) {
                        self.page = group.map_or(Page::Home, Page::Group);
                    }
                }
                _ => {}
            }
        }
        if old != self.page {
            if matches!(old, Page::Edit(..)) {
                let _: bool = msg![env; (self.field) resignFirstResponder];
            }
            self.offset = if self.page == Page::Games {
                self.selected / ROWS * ROWS
            } else {
                0
            };
        }
        self.render(env);
        if matches!(self.page, Page::Edit(..)) {
            let _: bool = msg![env; (self.field) becomeFirstResponder];
        }
    }
}
