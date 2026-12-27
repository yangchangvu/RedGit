use super::*;
use redgit::identity;
use std::thread;

#[derive(Clone)]
enum Accounts {
    Loading,
    Found(Vec<String>),
    Failed,
}

fn profile_label(p: &Profile) -> String {
    let mut label = format!("{}  <{}>", p.name, p.email);
    if !p.login.is_empty() {
        label.push_str(&format!("  ·  {} @ {}", p.login, p.host));
    }
    label
}

fn github_lookup(ctx: &Context, id: Id, root: PathBuf) {
    ctx.data_mut(|d| d.insert_temp(id, Accounts::Loading));
    let ctx = ctx.clone();
    thread::spawn(move || {
        let users = match identity::github_users(&root) {
            Ok(users) => Accounts::Found(users),
            Err(_) => Accounts::Failed,
        };
        ctx.data_mut(|d| d.insert_temp(id, users));
        ctx.request_repaint();
    });
}

impl App {
    pub(super) fn account_window(&mut self, ctx: &Context) {
        let tab = &mut self.tabs[self.active];
        let p = self.palette;
        let mut close = false;
        let mut change_link = None;
        let mut notice = None;
        let id = Id::new(("repository-account", tab.id));
        let lookup = id.with("github");
        let accounts = ctx.data(|d| d.get_temp::<Accounts>(lookup));
        let saved = &mut self.cfg.accounts;
        let profile = &mut self.account;
        let mut looked_up = ctx.data(|d| d.get_temp::<bool>(id.with("recovered")).unwrap_or(false));
        let mut read_git = ctx.data(|d| d.get_temp::<bool>(id.with("read")).unwrap_or(false));
        if read_git && !tab.pending[2] {
            *profile = Profile {
                name: tab.refs.name.clone(),
                email: tab.refs.email.clone(),
                ..Profile::default()
            };
            read_git = false;
        }
        let dismissed = Dialog::overlay(ctx, "Repository account", 534., true, |ui| {
            ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 175.).max(180.))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width() - 3.);
                    if !tab.ready {
                        ui.label("Open a repository to choose its account.");
                        return;
                    }
                    let path = tab.root.display().to_string();
                    ui.add(Label::new(RichText::new(&path).color(p.muted)).truncate())
                        .on_hover_text(&path);
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!saved.is_empty(), |ui| {
                            ComboBox::from_id_salt("saved")
                                .width(254.)
                                .selected_text(if saved.contains(profile) {
                                    &profile.name
                                } else {
                                    "Saved profiles"
                                })
                                .show_ui(ui, |ui| {
                                    for item in saved.iter() {
                                        if ui
                                            .selectable_label(item == profile, profile_label(item))
                                            .clicked()
                                        {
                                            *profile = item.clone();
                                        }
                                    }
                                });
                        });
                        if ui
                            .add_enabled(saved.contains(profile), Button::new("Forget"))
                            .on_hover_text(
                                "Remove the saved profile. Repository links stay in place.",
                            )
                            .clicked()
                        {
                            saved.retain(|p| p != profile);
                        }
                        if ui
                            .add_enabled(!tab.pending[2], Button::new("Read Git"))
                            .clicked()
                        {
                            tab.read(&self.pool, Read::Refs);
                            read_git = true;
                        }
                        if ui
                            .add_enabled(!tab.pending[7], Button::new("Recover"))
                            .on_hover_text("Look for names and emails in the local HEAD reflog.")
                            .clicked()
                        {
                            self.recovered.clear();
                            tab.read(&self.pool, Read::Recover);
                            looked_up = true;
                        }
                    });
                    if looked_up {
                        if tab.pending[7] {
                            ui.spinner();
                        } else if self.recovered.is_empty() {
                            ui.colored_label(
                                p.muted,
                                "No previous identities found in this checkout.",
                            );
                        } else {
                            ComboBox::from_id_salt("recent")
                                .width(496.)
                                .selected_text("Choose a previous identity from this checkout")
                                .show_ui(ui, |ui| {
                                    for item in &self.recovered {
                                        if ui
                                            .selectable_label(item == profile, profile_label(item))
                                            .clicked()
                                        {
                                            *profile = item.clone();
                                            looked_up = false;
                                        }
                                    }
                                });
                        }
                    }
                    ui.separator();
                    Grid::new("account-fields")
                        .num_columns(2)
                        .spacing([16., 7.])
                        .show(ui, |ui| {
                            ui.label("Commit name");
                            ui.add(
                                TextEdit::singleline(&mut profile.name)
                                    .desired_width(408.)
                                    .margin(Margin::symmetric(7, 5)),
                            );
                            ui.end_row();
                            ui.label("Commit email");
                            ui.add(
                                TextEdit::singleline(&mut profile.email)
                                    .desired_width(408.)
                                    .margin(Margin::symmetric(7, 5)),
                            );
                            ui.end_row();
                            ui.label("HTTPS host");
                            ui.add(
                                TextEdit::singleline(&mut profile.host)
                                    .desired_width(408.)
                                    .margin(Margin::symmetric(7, 5))
                                    .hint_text("github.com"),
                            );
                            ui.end_row();
                            ui.label("HTTPS login");
                            ui.horizontal(|ui| {
                                ui.add(
                                    TextEdit::singleline(&mut profile.login)
                                        .desired_width(262.)
                                        .margin(Margin::symmetric(7, 5))
                                        .hint_text("Optional username only"),
                                );
                                if ui
                                    .add_enabled(
                                        !matches!(accounts, Some(Accounts::Loading)),
                                        Button::new("GitHub accounts"),
                                    )
                                    .clicked()
                                {
                                    github_lookup(ctx, lookup, tab.root.clone());
                                }
                            });
                            ui.end_row();
                        });
                    match &accounts {
                        Some(Accounts::Found(users)) if !users.is_empty() => {
                            ComboBox::from_id_salt("github-users")
                                .width(496.)
                                .selected_text("Choose a GitHub username")
                                .show_ui(ui, |ui| {
                                    for user in users {
                                        if ui
                                            .selectable_label(user == &profile.login, user)
                                            .clicked()
                                        {
                                            profile.host = "github.com".into();
                                            profile.login = user.clone();
                                        }
                                    }
                                });
                        }
                        Some(Accounts::Found(_)) => {
                            ui.colored_label(
                                p.muted,
                                "No GitHub accounts found in Git Credential Manager.",
                            );
                        }
                        Some(Accounts::Failed) => {
                            ui.colored_label(
                                p.muted,
                                "Git Credential Manager is unavailable. Enter a username above.",
                            );
                        }
                        Some(Accounts::Loading) => {
                            ui.spinner();
                        }
                        None => {}
                    }
                    let validation = identity::validate(
                        &profile.name,
                        &profile.email,
                        &profile.host,
                        &profile.login,
                    );
                    let valid = validation.is_ok() && !read_git;
                    if let Err(error) = validation {
                        ui.colored_label(p.red, error);
                    } else {
                        ui.colored_label(
                            p.muted,
                            "Git handles authentication. Never enter a password or token.",
                        );
                    }
                    ui.horizontal(|ui| {
                        let known = saved.contains(profile);
                        if ui
                            .add_enabled(
                                valid && !known,
                                Button::new(if known {
                                    "Profile saved"
                                } else {
                                    "Save profile"
                                }),
                            )
                            .clicked()
                        {
                            saved.push(profile.clone());
                        }
                        ui.colored_label(
                            p.muted,
                            "Saved profiles are available in other repositories.",
                        );
                    });
                });
            ui.separator();
            let valid = tab.ready && profile.valid() && !read_git;
            ui.weak("Use in tab applies to this tab only.");
            ui.weak("Link to repo applies to all worktrees and terminal commands.");
            ui.add_space(2.);
            ui.horizontal(|ui| {
                let idle = !tab.busy();
                if ui
                    .add_enabled(
                        idle && tab.profile.is_some(),
                        Button::new("End tab override"),
                    )
                    .clicked()
                {
                    tab.profile = None;
                    notice = Some("Using repository settings");
                    close = true;
                }
                if ui.add_enabled(idle, Button::new("Unlink")).clicked() {
                    change_link = Some(false);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            idle && valid,
                            Button::new(RichText::new("Link to repo").color(Color32::WHITE))
                                .fill(rgb(0x1566c0))
                                .min_size(vec2(100., 32.)),
                        )
                        .clicked()
                    {
                        change_link = Some(true);
                    }
                    if ui
                        .add_enabled(idle && valid, Button::new("Use in tab"))
                        .clicked()
                    {
                        tab.profile = Some(profile.clone());
                        notice = Some("Temporary identity applied to this tab");
                        close = true;
                    }
                });
            });
            if tab.busy() {
                ui.colored_label(p.muted, "Wait for the active Git operation to finish.");
            }
            close || change_link.is_some()
        });
        if let Some(link) = change_link {
            let job = if link {
                "Link account"
            } else {
                "Unlink account"
            }
            .to_owned();
            let repo = tab.root.clone();
            let account = profile.clone();
            let tx = self.pool.sender();
            let ctx = ctx.clone();
            let tid = tab.id;
            let cancel = Arc::new(AtomicBool::new(false));
            tab.cancel = Some(cancel.clone());
            tab.activity.start(&job, &tab.name);
            tab.progress = job.clone();
            thread::spawn(move || {
                let result = if cancel.load(Ordering::Relaxed) {
                    Err("Canceled.".to_owned())
                } else if link {
                    identity::link(
                        &repo,
                        &account.name,
                        &account.email,
                        &account.host,
                        &account.login,
                    )
                } else {
                    identity::unlink(&repo)
                };
                let _ = tx.send(Msg::Done(tid, job, None, result.map(|()| String::new())));
                ctx.request_repaint();
            });
            close = true;
        }
        if close || dismissed {
            self.popup = None;
            looked_up = false;
            read_git = false;
            tab.invalidate(7);
            self.recovered.clear();
        }
        ctx.data_mut(|d| {
            d.insert_temp(id.with("recovered"), looked_up);
            d.insert_temp(id.with("read"), read_git);
        });
        if let Some(msg) = notice {
            self.toast(msg);
        }
    }
}
