use crate::*;
use webview2_com::{
    GetNonDefaultPermissionSettingsCompletedHandler, SetPermissionStateCompletedHandler,
};

unsafe fn clear_store(
    profile: &ICoreWebView2Profile,
    kind: COREWEBVIEW2_BROWSING_DATA_KINDS,
    controller: Option<ICoreWebView2Controller>,
    done: Rc<dyn Fn(Result<()>)>,
) -> Result<()> {
    profile.cast::<ICoreWebView2Profile2>()?.ClearBrowsingData(
        kind,
        &webview2_com::ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
            if let Some(controller) = controller {
                let _ = controller.Close();
            }
            done(result);
            Ok(())
        })),
    )
}

const KINDS: &[(&str, COREWEBVIEW2_PERMISSION_KIND)] = &[
    ("Camera", COREWEBVIEW2_PERMISSION_KIND_CAMERA),
    ("Microphone", COREWEBVIEW2_PERMISSION_KIND_MICROPHONE),
    ("Location", COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION),
    ("Notifications", COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS),
    (
        "Read clipboard",
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
    ),
    (
        "Automatic downloads",
        COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS,
    ),
];
const STATES: &[(&str, COREWEBVIEW2_PERMISSION_STATE)] = &[
    ("Ask", COREWEBVIEW2_PERMISSION_STATE_DEFAULT),
    ("Allow", COREWEBVIEW2_PERMISSION_STATE_ALLOW),
    ("Block", COREWEBVIEW2_PERMISSION_STATE_DENY),
];

fn origin(source: &str) -> Option<String> {
    let (scheme, rest) = source.split_once("://")?;
    if !matches!(scheme, "http" | "https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    (!authority.is_empty()).then(|| format!("{scheme}://{authority}"))
}

pub struct Choices {
    tab: u64,
    site: String,
    options: Vec<COREWEBVIEW2_PERMISSION_STATE>,
    from_settings: Option<Page>,
    x: f32,
    y: f32,
}
struct SavedPermission {
    site: String,
    kind: COREWEBVIEW2_PERMISSION_KIND,
    state: COREWEBVIEW2_PERMISSION_STATE,
}
pub struct SavedPermissions {
    store: i64,
    x: f32,
    y: f32,
    entries: Vec<SavedPermission>,
}
fn permission_name(kind: COREWEBVIEW2_PERMISSION_KIND) -> &'static str {
    if let Some((name, _)) = KINDS.iter().find(|entry| entry.1 == kind) {
        return name;
    }
    match kind {
        COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY => "Autoplay",
        COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE => "File access",
        COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS => "Local fonts",
        COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES => "MIDI devices",
        COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS => "Sensors",
        COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT => "Window management",
        _ => "Other permission",
    }
}
impl App {
    pub(crate) unsafe fn saved_permissions(&self, x: f32, y: f32) -> Result<()> {
        let hwnd = self.hwnd;
        let store = self.spaces.store;
        self.profile()?
            .cast::<ICoreWebView2Profile4>()?
            .GetNonDefaultPermissionSettings(
                &GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(
                    move |status, list| {
                        let snapshot = (|| -> Result<SavedPermissions> {
                            status?;
                            let list = list.ok_or_else(|| Error::from(E_POINTER))?;
                            let mut count = 0;
                            list.Count(&mut count)?;
                            let mut entries = Vec::new();
                            for i in 0..count {
                                let entry = list.GetValueAtIndex(i)?;
                                let site = browser::take_string(|p| entry.PermissionOrigin(p))?;
                                let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                                let mut state = COREWEBVIEW2_PERMISSION_STATE_DEFAULT;
                                entry.PermissionKind(&mut kind)?;
                                entry.PermissionState(&mut state)?;
                                entries.push(SavedPermission { site, kind, state });
                            }
                            entries.sort_by(|a, b| {
                                a.site.cmp(&b.site).then_with(|| {
                                    permission_name(a.kind).cmp(permission_name(b.kind))
                                })
                            });
                            Ok(SavedPermissions {
                                entries,
                                x,
                                y,
                                store,
                            })
                        })();
                        emit(hwnd, Event::SavedPermissions(snapshot));
                        Ok(())
                    },
                )),
            )
    }

    pub(crate) unsafe fn edit_saved_permissions(&self, list: SavedPermissions) -> Result<()> {
        if self.spaces.store != list.store
            || !self.settings_open
            || self.settings_page != Page::Privacy
        {
            return Ok(());
        }
        if list.entries.is_empty() {
            let mut item = components::MenuItem::new("No saved site permissions");
            item.enabled = false;
            self.choose_items(list.x, list.y, std::iter::once(item))?;
            return Ok(());
        }
        let labels: Vec<_> = list
            .entries
            .iter()
            .map(|entry| {
                let state = STATES
                    .iter()
                    .find(|s| s.1 == entry.state)
                    .unwrap_or(&STATES[0])
                    .0;
                format!(
                    "{} · {} · {}",
                    entry.site,
                    permission_name(entry.kind),
                    state
                )
            })
            .collect();
        let Some(index) = self.choose(list.x, list.y, labels.iter().map(String::as_str), "")?
        else {
            return Ok(());
        };
        let entry = &list.entries[index];
        let current = STATES
            .iter()
            .find(|s| s.1 == entry.state)
            .unwrap_or(&STATES[0])
            .0;
        let Some(choice) =
            self.choose_permission_state(list.x, list.y, entry.kind, current, None)?
        else {
            return Ok(());
        };
        let hwnd = self.hwnd;
        self.write_site_permission(&entry.site, entry.kind, STATES[choice].1, move |result| {
            if let Err(error) = result {
                emit(
                    hwnd,
                    Event::Notice(format!("Could not change the site permission: {error}")),
                );
            }
        })
    }
}
impl App {
    fn profile_stores(&self, profile: i64) -> Result<Vec<(i64, String)>> {
        let mut stores = vec![(profile, "Shared sign-ins".into())];
        let mut stmt=self.library.prepare("SELECT -s.id,s.name FROM spaces s JOIN isolated_spaces i ON i.space=s.id WHERE s.profile=? ORDER BY s.id").map_err(spaces::database_error)?;
        let rows = stmt
            .query_map([profile], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(spaces::database_error)?;
        for row in rows {
            stores.push(row.map_err(spaces::database_error)?);
        }
        Ok(stores)
    }
    pub(crate) unsafe fn clear_data_menu(&self, x: f32, y: f32) -> Result<()> {
        let choices = ["Browsing history", "Cookies and site data", "Cached files"];
        let Some(index) = self.choose(x, y, choices.into_iter(), "")? else {
            return Ok(());
        };
        self.confirm_clear_profile_data(index)
    }
    pub(crate) unsafe fn confirm_clear_profile_data(&self, index: usize) -> Result<()> {
        let mut selected_store = None;
        let mut name = self.spaces.profile_name.clone();
        if index == 0 {
            let stores = self.profile_stores(self.spaces.profile)?;
            if stores.len() > 1 {
                let Some(which) = self.choose(
                    self.left() + 32.,
                    self.height * 0.35,
                    std::iter::once("All Spaces in this profile")
                        .chain(stores.iter().map(|(_, s)| s.as_str())),
                    "",
                )?
                else {
                    return Ok(());
                };
                if which > 0 {
                    let (id, label) = &stores[which - 1];
                    selected_store = Some(*id);
                    name.clone_from(label);
                }
            }
        }
        let detail = match index {
            0 => format!("Clear the browsing history in {name}? Bookmarks will be kept."),
            1 => format!("Clear cookies and site storage in every Space of {name}? Sites using these sign-ins will sign out."),
            _ => format!("Clear cached files in every Space of {name}? Cookies and sign-ins will be kept."),
        };
        if MessageBoxW(
            Some(self.hwnd),
            PCWSTR(wide(&detail).as_ptr()),
            w!("Clear browsing data"),
            MB_YESNO | MB_DEFBUTTON2,
        ) != IDYES
        {
            return Ok(());
        }
        self.clear_stores(index, selected_store)
    }
    pub(crate) unsafe fn clear_profile_data(&self, index: usize) -> Result<()> {
        self.clear_stores(index, None)
    }

    unsafe fn clear_stores(&self, index: usize, selected_store: Option<i64>) -> Result<()> {
        let stores = if let Some(store) = selected_store {
            vec![store]
        } else {
            self.profile_stores(self.spaces.profile)?
                .into_iter()
                .map(|(id, _)| id)
                .collect()
        };
        let kind = match index {
            0 => COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY,
            1 => COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE,
            _ => {
                COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE
                    | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE
            }
        };
        let hwnd = self.hwnd;
        let pending = Cell::new(stores.len());
        let cleared = stores.clone();
        let first_error = RefCell::new(None);
        let done: Rc<dyn Fn(Result<()>)> = Rc::new(move |outcome| {
            if let Err(e) = outcome {
                first_error.borrow_mut().get_or_insert(e);
            }
            pending.set(pending.get() - 1);
            if pending.get() == 0 {
                emit(
                    hwnd,
                    Event::ClearedData(
                        cleared.clone(),
                        index,
                        first_error.borrow_mut().take().map_or(Ok(()), Err),
                    ),
                );
            }
        });
        for store in stores {
            let result = if store == self.spaces.store {
                self.profile()
                    .and_then(|profile| clear_store(&profile, kind, None, done.clone()))
            } else {
                let name = browser::storage_name(store, self.private_folder.is_some());
                let callback = done.clone();
                let done = done.clone();
                let env = self.env.as_ref().ok_or_else(|| Error::from(E_POINTER))?;
                browser::create_profile_controller(
                    hwnd,
                    env,
                    name.as_deref(),
                    self.private_folder.is_some(),
                    &webview2_com::CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                        move |status, ctrl| {
                            let dispatched = (|| -> Result<()> {
                                status?;
                                let ctrl = ctrl.ok_or_else(|| Error::from(E_POINTER))?;
                                ctrl.SetIsVisible(false)?;
                                let profile =
                                    ctrl.CoreWebView2()?.cast::<ICoreWebView2_13>()?.Profile()?;
                                clear_store(&profile, kind, Some(ctrl), done)
                            })();
                            if let Err(e) = dispatched {
                                callback(Err(e));
                            }
                            Ok(())
                        },
                    )),
                )
            };
            if let Err(e) = result {
                done(Err(e));
            }
        }
        Ok(())
    }
    pub(crate) unsafe fn cleared_data(&mut self, stores: &[i64], index: usize) -> Result<()> {
        if index == 0 {
            library::clear_histories(&self.library, stores).map_err(spaces::database_error)?;
            let panels: Vec<_> = self
                .pages()
                .filter(|t| stores.contains(&t.history_store.get()) && t.url == library::HIST)
                .map(|t| t.id)
                .collect();
            for id in panels {
                self.navigate_tab(id)?;
            }
            self.completed_address = None;
        }
        if self.smoke.is_some() && self.smoke_step == 202 {
            self.smoke_results["clear_history_pass"] =
                (library::complete(&self.library, self.spaces.store, "history-clear")
                    .map_err(spaces::database_error)?
                    .is_none()
                    && library::render(&self.library, self.spaces.profile, library::BOOK, "")
                        .map_err(spaces::database_error)?
                        .contains("history-clear.aeris.test"))
                .into();
            self.smoke_step = 203;
        }
        Ok(())
    }
    pub(crate) unsafe fn site_permissions(&self, x: f32, y: f32) -> Result<()> {
        if self.private_folder.is_some() {
            self.choose_items(
                x,
                y,
                std::iter::once(components::MenuItem {
                    label: "Permissions are not saved in a private window",
                    enabled: false,
                    checked: false,
                }),
            )?;
            return Ok(());
        }
        let Some(tab) = self.current() else {
            return Ok(());
        };
        let Some(web) = &tab.web else { return Ok(()) };
        let Some(site) = origin(&browser::take_string(|p| web.Source(p))?) else {
            return Ok(());
        };
        let from_settings = self.settings_open.then_some(self.settings_page);
        let id = tab.id;
        let hwnd = self.hwnd;
        let target = site.clone();
        self.read_site_permissions(site, move |result| {
            emit(
                hwnd,
                Event::PermissionChoices(result.map(|options| Choices {
                    tab: id,
                    site: target,
                    options,
                    from_settings,
                    x,
                    y,
                })),
            );
        })
    }
    unsafe fn read_site_permissions(
        &self,
        site: String,
        done: impl FnOnce(Result<Vec<COREWEBVIEW2_PERMISSION_STATE>>) + 'static,
    ) -> Result<()> {
        read_profile_permissions(&self.profile()?, site, done)
    }
}

unsafe fn read_profile_permissions(
    profile: &ICoreWebView2Profile,
    site: String,
    done: impl FnOnce(Result<Vec<COREWEBVIEW2_PERMISSION_STATE>>) + 'static,
) -> Result<()> {
    profile
        .cast::<ICoreWebView2Profile4>()?
        .GetNonDefaultPermissionSettings(&GetNonDefaultPermissionSettingsCompletedHandler::create(
            Box::new(move |status, list| {
                let snapshot = (|| {
                    status?;
                    let list = list.ok_or_else(|| Error::from(E_POINTER))?;
                    let mut states = vec![COREWEBVIEW2_PERMISSION_STATE_DEFAULT; KINDS.len()];
                    let mut count = 0;
                    list.Count(&mut count)?;
                    for i in 0..count {
                        let entry = list.GetValueAtIndex(i)?;
                        if origin(&browser::take_string(|p| entry.PermissionOrigin(p))?).as_deref()
                            != Some(&site)
                        {
                            continue;
                        }
                        let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                        entry.PermissionKind(&mut kind)?;
                        if let Some(index) = KINDS.iter().position(|k| k.1 == kind) {
                            entry.PermissionState(&mut states[index])?;
                        }
                    }
                    Ok(states)
                })();
                done(snapshot);
                Ok(())
            }),
        ))
}

pub(crate) unsafe fn check_pin_notifications(
    web: &ICoreWebView2,
    done: impl FnOnce(Option<bool>) + 'static,
) -> Result<()> {
    let Some(site) = origin(&browser::take_string(|out| web.Source(out))?) else {
        return Ok(());
    };
    let profile = web.cast::<ICoreWebView2_13>()?.Profile()?;
    read_profile_permissions(&profile, site, move |states| {
        let granted = states.ok().and_then(|states| {
            KINDS.iter().zip(states).find_map(|((_, kind), state)| {
                (*kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS)
                    .then_some(state == COREWEBVIEW2_PERMISSION_STATE_ALLOW)
            })
        });
        done(granted);
    })
}

impl App {
    pub(crate) unsafe fn select_site_permission(&self, list: Choices) -> Result<()> {
        if self.settings_open.then_some(self.settings_page) != list.from_settings
            || self.current().map(|t| t.id) != Some(list.tab)
        {
            return Ok(());
        }
        let Some(web) = self.current().and_then(|t| t.web.as_ref()) else {
            return Ok(());
        };
        if origin(&browser::take_string(|p| web.Source(p))?).as_ref() != Some(&list.site) {
            return Ok(());
        }
        let labels: Vec<_> = KINDS
            .iter()
            .zip(&list.options)
            .map(|((name, _), state)| {
                format!(
                    "{name} · {}",
                    STATES
                        .iter()
                        .find(|s| s.1 == *state)
                        .unwrap_or(&STATES[0])
                        .0
                )
            })
            .collect();
        let Some(choice) = self.choose(list.x, list.y, labels.iter().map(String::as_str), "")?
        else {
            return Ok(());
        };
        let current = STATES
            .iter()
            .find(|s| s.1 == list.options[choice])
            .unwrap_or(&STATES[0])
            .0;
        let Some(state) = self.choose_permission_state(
            list.x,
            list.y,
            KINDS[choice].1,
            current,
            Some(&list.site),
        )?
        else {
            return Ok(());
        };
        let hwnd = self.hwnd;
        self.write_site_permission(
            &list.site,
            KINDS[choice].1,
            STATES[state].1,
            move |status| {
                if let Err(e) = status {
                    emit(
                        hwnd,
                        Event::Notice(format!("Error changing site permission: {e}")),
                    );
                }
            },
        )
    }
    unsafe fn choose_permission_state(
        &self,
        x: f32,
        y: f32,
        kind: COREWEBVIEW2_PERMISSION_KIND,
        current: &str,
        site: Option<&str>,
    ) -> Result<Option<usize>> {
        let labels: Vec<_> = STATES
            .iter()
            .copied()
            .map(|(label, _)| site.map_or_else(|| label.to_owned(), |s| format!("{label} · {s}")))
            .collect();
        let notifications_blocked = kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS
            && !self.browser_options.get().notifications;
        let mut items: Vec<_> = STATES
            .iter()
            .zip(labels.iter())
            .map(|((name, state), label)| components::MenuItem {
                label,
                checked: *name == current,
                enabled: !notifications_blocked || *state != COREWEBVIEW2_PERMISSION_STATE_ALLOW,
            })
            .collect();
        if notifications_blocked {
            items.push(components::MenuItem {
                label: "Notifications are off in Privacy settings",
                checked: false,
                enabled: false,
            });
        }
        self.choose_items(x, y, items.into_iter())
    }
    pub(crate) unsafe fn write_site_permission(
        &self,
        site: &str,
        kind: COREWEBVIEW2_PERMISSION_KIND,
        state: COREWEBVIEW2_PERMISSION_STATE,
        done: impl FnOnce(Result<()>) + 'static,
    ) -> Result<()> {
        self.profile()?
            .cast::<ICoreWebView2Profile4>()?
            .SetPermissionState(
                kind,
                PCWSTR(wide(site).as_ptr()),
                state,
                &SetPermissionStateCompletedHandler::create(Box::new(move |result| {
                    done(result);
                    Ok(())
                })),
            )
    }
    pub(crate) unsafe fn verify_site_permission(&mut self) -> Result<()> {
        const SITE: &str = "https://permission-fixture.aeris.test";
        let step = self.smoke_step;
        let hwnd = self.hwnd;
        // Reserve the odd steps for dispatch and the even steps for the native completion.
        self.smoke_step += 1;
        let completed = move |ok| emit(hwnd, Event::ClickProbe(step + 1, ok));
        match step {
            203 | 209 => self.write_site_permission(
                SITE,
                KINDS[0].1,
                if step == 203 {
                    COREWEBVIEW2_PERMISSION_STATE_DENY
                } else {
                    COREWEBVIEW2_PERMISSION_STATE_DEFAULT
                },
                move |r| completed(r.is_ok()),
            ),
            _ => {
                let target = if step == 207 {
                    "https://other-fixture.aeris.test"
                } else {
                    SITE
                };
                let expected = if step == 205 {
                    COREWEBVIEW2_PERMISSION_STATE_DENY
                } else {
                    COREWEBVIEW2_PERMISSION_STATE_DEFAULT
                };
                self.read_site_permissions(target.into(), move |states| {
                    completed(states.is_ok_and(|s| {
                        s[0] == expected && s[1] == COREWEBVIEW2_PERMISSION_STATE_DEFAULT
                    }))
                })
            }
        }
    }
}
