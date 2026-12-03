//! Small Space controls share their geometry between painting and hit testing.
use crate::*;
use rusqlite::{params, Row as DbRow};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

const ICONS: &[(&str, &str, &str)] = &[
    ("briefcase", "Work", "💼"),
    ("building.2", "Office", "🏢"),
    ("desktopcomputer", "Desktop", "🖥"),
    ("laptopcomputer", "Laptop", "💻"),
    ("chevron.left.forwardslash.chevron.right", "Code", "‹/›"),
    ("terminal", "Terminal", "❯"),
    ("sparkles", "AI", "✧"),
    ("brain.head.profile", "Thinking", "☁"),
    ("lightbulb", "Ideas", "💡"),
    ("gamecontroller", "Games", "🎮"),
    ("beach.umbrella", "Leisure", "⛱"),
    ("cup.and.saucer", "Café", "☕"),
    ("music.note", "Music", "♫"),
    ("film", "Film", "🎞"),
    ("paintpalette", "Art", "🎨"),
    ("camera", "Photos", "📷"),
    ("house", "Home", "⌂"),
    ("book", "Reading", "📖"),
    ("graduationcap", "Studies", "🎓"),
    ("cart", "Shopping", "🛒"),
    ("airplane", "Travel", "✈"),
    ("dumbbell", "Sport", "🏋"),
    ("leaf", "Nature", "🍃"),
    ("heart", "Personal", "♡"),
];

pub(crate) struct Button {
    pub id: i64,
    profile: i64,
    name: String,
    icon: usize,
}

impl Button {
    pub fn read(row: &DbRow<'_>) -> rusqlite::Result<Self> {
        let symbol: Option<String> = row.get(3)?;
        let default = if row.get::<_, bool>(4)? {
            "house"
        } else {
            "briefcase"
        };
        let icon = symbol
            .as_deref()
            .and_then(|s| ICONS.iter().position(|i| i.0 == s))
            .unwrap_or_else(|| ICONS.iter().position(|i| i.0 == default).unwrap());
        Ok(Self {
            id: row.get(0)?,
            profile: row.get(1)?,
            name: row.get(2)?,
            icon,
        })
    }
}
impl App {
    fn space_indexes(&self) -> impl Iterator<Item = usize> + '_ {
        self.workspace
            .shelves
            .spaces
            .iter()
            .enumerate()
            .filter(|(_, s)| s.profile == self.spaces.profile)
            .map(|(i, _)| i)
    }

    pub(crate) fn strip_space_width(&self) -> f32 {
        if !self.preferences.horizontal
            || !self.workspace.on(workspace_settings::Item::SpaceButtons)
        {
            return 0.;
        }
        28. * self
            .space_indexes()
            .count()
            .min((self.width / 112.).max(1.) as usize) as f32
    }
    fn stack_capacity(&self) -> usize {
        ((self.height - 250.) / 28.).floor().max(1.) as usize
    }

    pub(crate) fn space_stack_height(&self) -> f32 {
        if self.icon_column() && self.workspace.on(workspace_settings::Item::SpaceButtons) {
            self.space_indexes().count().min(self.stack_capacity()) as f32 * 28.
        } else {
            0.
        }
    }

    pub(crate) fn space_cells(&self) -> Vec<(usize, D2D_RECT_F)> {
        if self.settings_open
            || self.fullscreen_tab().is_some()
            || !self.workspace.on(workspace_settings::Item::SpaceButtons)
            || (!self.preferences.horizontal && !self.icon_column() && !self.expanded_column())
        {
            return vec![];
        }
        let indexes: Vec<_> = self.space_indexes().collect();
        if indexes.is_empty() {
            return vec![];
        }
        let vertical = self.icon_column();
        let strip = self.preferences.horizontal;
        let room = if strip {
            self.strip_space_width() - 2.
        } else {
            self.side_width() - 16.
        };
        let visible = indexes.len().min(if strip {
            (self.strip_space_width() / 28.) as usize
        } else if vertical {
            self.stack_capacity()
        } else {
            ((room + 2.) / 22.).floor().max(1.) as usize
        });
        let active = indexes
            .iter()
            .position(|&i| self.workspace.shelves.spaces[i].id == self.spaces.id)
            .unwrap_or(0);
        let first = self
            .workspace
            .shelves
            .space_button_scroll
            .filter(|(id, _)| *id == self.spaces.id)
            .map_or_else(|| active.saturating_sub(visible / 2), |(_, start)| start)
            .min(indexes.len() - visible);
        let side = if vertical {
            26.
        } else {
            ((room + 2.) / visible as f32 - 2.).clamp(20., 26.)
        };
        let row_width = if vertical {
            side
        } else {
            (side + 2.) * visible as f32 - 2.
        };
        let x = if strip {
            self.width - 40. - row_width
        } else {
            self.column_origin() + (self.side_width() - row_width) * 0.5
        };
        let y = if strip {
            if self.visual.on(visual_settings::Item::Compact) {
                5.
            } else {
                13.
            }
        } else if vertical {
            self.height - 46. - visible as f32 * 28. + 2.
        } else {
            self.height - 71.
        };
        indexes[first..first + visible]
            .iter()
            .enumerate()
            .map(|(pos, &index)| {
                let l = x + if vertical {
                    0.
                } else {
                    (side + 2.) * pos as f32
                };
                let t = y + if vertical { 28. * pos as f32 } else { 0. };
                (index, rect(l, t, l + side, t + 26.))
            })
            .collect()
    }

    pub(crate) fn scroll_space_buttons(&mut self, x: f32, y: f32, delta: i32) -> bool {
        let cells = self.space_cells();
        if delta == 0
            || !cells
                .iter()
                .any(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
        {
            return false;
        }
        let total = self.space_indexes().count();
        if cells.len() >= total {
            return false;
        }
        let first = self
            .space_indexes()
            .position(|i| i == cells[0].0)
            .unwrap_or(0);
        let next = if delta < 0 {
            first + 1
        } else {
            first.saturating_sub(1)
        };
        self.workspace.shelves.space_button_scroll =
            Some((self.spaces.id, next.min(total - cells.len())));
        true
    }

    pub(crate) unsafe fn paint_space_buttons(&self, ink: u32, muted: u32, wash: u32) {
        for (index, r) in self.space_cells() {
            let s = &self.workspace.shelves.spaces[index];
            let active = s.id == self.spaces.id;
            let hover = self.hover == 12000 + index as i32;
            let shade = self.spaces.colour;
            let tint = if shade == 0 {
                None
            } else {
                spaces::COLOURS.get(shade).map(|c| c.1).or_else(|| {
                    shade
                        .checked_sub(spaces::COLOURS.len())
                        .and_then(|i| spaces::GRADIENTS.get(i))
                        .map(|g| g.1[12])
                })
            };
            if active || hover {
                self.graphics.panel(
                    r,
                    8.,
                    if active { tint.unwrap_or(wash) } else { wash },
                    if active && tint.is_some() { 0.18 } else { 0.7 },
                );
            }
            components::Palette::new(self.preferences.dark).surface(
                &self.graphics,
                r,
                8.,
                self.control_state(12000 + index as i32),
            );
            self.graphics.monogram(
                ICONS[s.icon].2,
                r,
                12.,
                if active {
                    tint.unwrap_or(ink)
                } else if hover {
                    ink
                } else {
                    muted
                },
            );
        }
        if let Some(name) = self.space_hover_name() {
            if let Some((_, r)) = self
                .space_cells()
                .into_iter()
                .find(|(i, _)| self.hover == 12000 + *i as i32)
            {
                let w = (self.graphics.label_width(name, 11.) + 16.)
                    .clamp(48., self.side_width().max(48.));
                let left =
                    (r.left + (r.right - r.left - w) / 2.).clamp(0., (self.width - w).max(0.));
                let top = (r.top - 25.).max(0.);
                let area = rect(left, top, left + w, top + 22.);
                self.graphics.panel(
                    area,
                    6.,
                    if self.preferences.dark {
                        0x303030
                    } else {
                        0xfafafa
                    },
                    1.,
                );
                self.graphics.centered(name, area, 11., ink);
            }
        }
    }

    unsafe fn store_space_icon(&mut self, index: usize) -> Result<()> {
        self.library.execute("INSERT INTO space_exchange(space,extras) VALUES(?1,json_object('icon',?2)) ON CONFLICT(space) DO UPDATE SET extras=json_set(extras,'$.icon',?2)",params![self.spaces.id,ICONS[index].0]).map_err(spaces::database_error)?;
        self.workspace
            .shelves
            .load(&self.library)
            .map_err(spaces::database_error)?;
        self.invalidate();
        Ok(())
    }

    pub(crate) unsafe fn pick_space_icon(&mut self, x: f32, y: f32) -> Result<()> {
        let current = self
            .workspace
            .shelves
            .spaces
            .iter()
            .find(|s| s.id == self.spaces.id)
            .map_or("", |s| ICONS[s.icon].1);
        if let Some(index) = self.choose(x, y, ICONS.iter().map(|i| i.1), current)? {
            self.store_space_icon(index)?;
        }
        Ok(())
    }

    pub(crate) fn space_hover_name(&self) -> Option<&str> {
        let index = usize::try_from(self.hover.checked_sub(12000)?).ok()?;
        self.workspace
            .shelves
            .spaces
            .get(index)
            .map(|s| s.name.as_str())
    }
}

impl App {
    pub(super) unsafe fn verify_space_appearance(&mut self) -> Result<bool> {
        use crate::setting_controls::Setting;
        use crate::visual_settings::Item as Visual;
        let current = (
            self.settings_open,
            self.settings_page,
            self.preferences.horizontal,
            self.preferences.collapsed,
        );
        let fold = self.visual.number(Visual::FoldIcons);
        self.store_visual(&[(Visual::FoldIcons, 1)])?;
        self.library.execute_batch("SAVEPOINT verify_space_ui; INSERT OR REPLACE INTO workspace_settings VALUES('spaces.buttons',1); INSERT INTO profiles(name) VALUES('Hidden fixture profile');INSERT INTO spaces(profile,name) VALUES(last_insert_rowid(),'Other profile');").map_err(spaces::database_error)?;
        self.library
            .execute(
                "INSERT INTO spaces(profile,name) VALUES(?,'Local fixture space')",
                [self.spaces.profile],
            )
            .map_err(spaces::database_error)?;
        let local = self.library.last_insert_rowid();
        self.workspace
            .reload(&self.library)
            .map_err(spaces::database_error)?;
        self.settings_open = false;
        self.preferences.horizontal = false;
        self.preferences.collapsed = false;
        let check = |app: &App| {
            let cells = app.space_cells();
            cells.iter().all(|(i, r)| {
                app.hit((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5) == 12000 + *i as i32
                    && app.workspace.shelves.spaces[*i].profile == app.spaces.profile
            }) && cells
                .iter()
                .any(|(i, _)| app.workspace.shelves.spaces[*i].id == local)
        };
        let expanded = check(self);
        self.preferences.collapsed = true;
        let compact = self.icon_column() && check(self) && self.space_stack_height() >= 54.;
        self.preferences.collapsed = false;
        self.preferences.horizontal = true;
        let strip = check(self) && self.strip_space_width() >= 56.;
        self.preferences.horizontal = false;
        for n in 0..24 {
            self.library
                .execute(
                    "INSERT INTO spaces(profile,name) VALUES(?,?)",
                    params![self.spaces.profile, format!("Overflow fixture {n}")],
                )
                .map_err(spaces::database_error)?;
        }
        let last_id = self.library.last_insert_rowid();
        self.workspace
            .shelves
            .load(&self.library)
            .map_err(spaces::database_error)?;
        let (_, area) = self.space_cells().into_iter().next().ok_or(E_FAIL)?;
        for _ in 0..26 {
            self.scroll_space_buttons(area.left + 1., area.top + 1., -120);
        }
        let overflow = self
            .space_cells()
            .iter()
            .any(|(i, _)| self.workspace.shelves.spaces[*i].id == last_id);
        self.workspace.shelves.space_button_scroll = None;
        self.smoke_results["space_button_overflow_reaches_last_space_pass"] = overflow.into();
        self.store_space_icon(13)?;
        self.workspace
            .reload(&self.library)
            .map_err(spaces::database_error)?;
        let symbol = self
            .workspace
            .shelves
            .spaces
            .iter()
            .find(|s| s.id == self.spaces.id)
            .is_some_and(|s| ICONS[s.icon].0 == "film");
        self.paint()?;
        self.smoke_results["space_button_layout_profile_and_icon_pass"] =
            (expanded && compact && strip && symbol).into();
        let mut notes = true;
        for (query, page, target) in [
            ("note.spaceGradient", Page::Spaces, Setting::SpaceColour),
            (
                "note.flick",
                Page::Browsing,
                Setting::Visual(Visual::FloatFlick),
            ),
        ] {
            self.settings_search.hits = settings_search::Search::matching(query);
            let found = self.settings_search.hits.len() == 1;
            self.choose_setting_hit(0)?;
            notes &= found
                && self.settings_page == page
                && self
                    .visible_settings()
                    .get((self.settings_focus - 4000).max(0) as usize)
                    == Some(&target);
        }
        self.smoke_results["appearance_search_notes_reveal_control_pass"] = notes.into();
        self.library
            .execute_batch("ROLLBACK TO verify_space_ui; RELEASE verify_space_ui;")
            .map_err(spaces::database_error)?;
        self.workspace
            .reload(&self.library)
            .map_err(spaces::database_error)?;
        self.store_visual(&[(Visual::FoldIcons, fold)])?;
        (
            self.settings_open,
            self.settings_page,
            self.preferences.horizontal,
            self.preferences.collapsed,
        ) = current;
        Ok(expanded && compact && strip && overflow && symbol && notes)
    }
}
