use super::Popup;
use super::*;
use std::process::Command;

impl Tab {
    pub(super) fn jump_head(&mut self, pool: &Pool) {
        let row = self.commits.iter().position(|c| {
            c.refs
                .split(", ")
                .any(|r| r == "HEAD" || r.starts_with("HEAD -> "))
        });
        if let Some(row) = row {
            self.scroll_to = Some(row);
            self.select(pool, self.commits[row].sha.clone());
        } else if !self.commits.is_empty() {
            self.errors = "HEAD is outside the current history limit.".into();
        }
    }

    fn focus_head(&mut self, pool: &Pool) {
        self.switch(pool, Page::History);
        if self.path_filter.is_empty()
            && self.branch_filter.is_empty()
            && self.history_filter.is_empty()
        {
            self.jump_head(pool);
        } else {
            self.go_head = true;
            self.clear_filters(pool);
        }
    }

    fn select_adjacent(&mut self, pool: &Pool, delta: isize) {
        if self.commits.is_empty() {
            return;
        }
        let row = self
            .commits
            .iter()
            .position(|c| c.sha == self.sha)
            .unwrap_or(0);
        let next = row.saturating_add_signed(delta).min(self.commits.len() - 1);
        if next != row {
            self.scroll_to = Some(next);
            self.select(pool, self.commits[next].sha.clone());
        }
    }
}

impl App {
    pub(super) fn shortcuts(&mut self, ctx: &Context) {
        if !self.tabs[self.active].errors.is_empty() {
            return;
        }
        if egui::Popup::is_any_open(ctx) {
            return;
        }
        let m = ctx.input(|i| i.modifiers);
        let ctrl = m.command;
        let key = |k| ctx.input_mut(|i| i.consume_key(m, k));
        let n = self.tabs.len();
        let t = &mut self.tabs[self.active];
        if !m.alt && ctrl && key(Key::Tab) {
            let step = if m.shift { n - 1 } else { 1 };
            self.cmds.push(Cmd::Activate((self.active + step) % n));
        } else if ctrl && !m.alt && key(Key::T) {
            self.cmds
                .push(if m.shift { Cmd::Restore } else { Cmd::New });
        } else if ctrl && !m.alt && !m.shift && key(Key::W) {
            self.cmds.push(Cmd::Close(self.active));
        } else if ctrl && !m.alt && !m.shift && key(Key::Q) {
            if self.tabs.iter().any(Tab::busy) {
                self.toast("Wait for Git to finish or stop the running operation.");
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        } else if ctrl && !m.alt && (key(Key::O) || key(Key::L)) {
            self.cmds.push(Cmd::Open);
        } else if ctrl && !m.alt && key(Key::P) {
            self.cmds.push(Cmd::Quick);
        } else if m.is_none() && key(Key::F1) {
            self.cmds.push(Cmd::Help);
        } else if m.is_none() && key(Key::F5) {
            self.cmds.push(Cmd::Refresh);
        } else if t.ready {
            if ctrl && m.shift && key(Key::F) {
                t.switch(&self.pool, Page::History);
                if t.search {
                    t.clear_filters(&self.pool);
                } else {
                    t.search = true;
                    t.focus_search = true;
                }
            } else if ctrl && m.shift && key(Key::G) {
                self.cmds.push(Cmd::Action(Action::Tag, "HEAD".into()));
            } else if ctrl && m.shift && key(Key::A) {
                t.switch(&self.pool, Page::History);
                t.all_refs = false;
                t.branch_filter = if t.branch_filter.is_empty() {
                    "HEAD".into()
                } else {
                    String::new()
                };
                t.path_filter.clear();
                t.history(&self.pool);
            } else if ctrl && !m.alt && key(Key::Num1) {
                if t.page == Page::Local {
                    t.focus_message = true;
                } else {
                    self.cmds.push(Cmd::Page(Page::Local));
                }
            } else if ctrl && !m.alt && key(Key::Num2) {
                if t.page == Page::History {
                    t.focus_head(&self.pool);
                } else {
                    self.cmds.push(Cmd::Page(Page::History));
                }
            } else if ctrl && !m.alt && key(Key::Num3) {
                self.cmds.push(Cmd::Stashes);
            } else if ctrl && !m.alt && key(Key::Num0) {
                t.focus_head(&self.pool);
            } else if ctrl && !m.alt && ctx.input(|i| i.key_pressed(Key::F)) {
                let preview = t.page == Page::Local || t.panel != Panel::Commit;
                if preview && matches!(t.view, Some(Preview::Text(_))) {
                    return;
                }
                key(Key::F);
                if preview && let Some(Preview::Diff(view, _)) = &mut t.view {
                    view.open_search();
                } else if t.page == Page::Local {
                    t.focus_search = true;
                } else {
                    t.switch(&self.pool, Page::History);
                    t.search = true;
                    t.focus_search = true;
                }
            } else if t.page == Page::Local && !t.busy() {
                if ctrl && key(Key::Enter) {
                    self.cmds.push(Cmd::Commit(m.shift));
                } else if m.is_none()
                    && !t.staged
                    && !ctx.wants_keyboard_input()
                    && !t.selected.is_empty()
                    && key(Key::Delete)
                {
                    let files = t.cleanup_files(&t.paths(false, true, None));
                    if !files.is_empty() {
                        self.cmds.push(Cmd::Cleanup(files));
                    }
                } else if ctrl && m.shift && key(Key::S) {
                    if m.alt {
                        t.stage(false, false, None, &mut self.cmds);
                    } else {
                        t.stage(t.staged, true, None, &mut self.cmds);
                    }
                } else if ctrl && m.shift && key(Key::U) {
                    t.stage(true, false, None, &mut self.cmds);
                } else if m.is_none()
                    && !ctx.wants_keyboard_input()
                    && !t.selected.is_empty()
                    && (key(Key::Space) || key(Key::Enter))
                {
                    t.stage(t.staged, true, None, &mut self.cmds);
                }
            } else if t.page == Page::History && !ctx.wants_keyboard_input() && m.is_none() {
                if key(Key::Delete)
                    && !t.busy()
                    && let Some(stash) = t.selected_stash()
                {
                    self.cmds
                        .push(Cmd::Action(Action::StashDrop, stash.refs.clone()));
                }
                if key(Key::ArrowDown) {
                    t.select_adjacent(&self.pool, 1);
                }
                if key(Key::ArrowUp) {
                    t.select_adjacent(&self.pool, -1);
                }
            }
        }
    }

    fn close_repo_tab(&mut self, index: usize) {
        let Some(t) = self.tabs.get(index) else {
            return;
        };
        if t.busy() {
            self.active = index;
            self.toast("Wait for Git to finish or stop the running operation.");
            return;
        }
        let was_active = index == self.active;
        let removed = self.tabs.remove(index);
        self.pool.forget(removed.id);
        if removed.ready {
            if self.closed.len() >= 32 {
                self.closed.remove(0);
            }
            self.closed.push(removed.root);
        }
        if self.tabs.is_empty() {
            self.blank();
        } else {
            if self.active > index {
                self.active -= 1;
            }
            self.active = self.active.min(self.tabs.len() - 1);
            if was_active && self.cfg.keep_repo_view && removed.ready {
                self.tabs[self.active].follow_view(&self.pool, removed.page, removed.panel);
            }
        }
    }

    fn change_workspace(&mut self, index: usize) {
        if index >= self.cfg.workspaces.len() || index == self.workspace {
            return;
        }
        if self.tabs.iter().any(Tab::busy) {
            self.toast("Finish running Git operations before switching workspaces.");
            return;
        }
        self.save_workspace();
        self.workspace = index;
        for (i, workspace) in self.cfg.workspaces.iter_mut().enumerate() {
            workspace.is_active = i == index;
        }
        for t in self.tabs.drain(..) {
            self.pool.forget(t.id);
        }
        self.closed.clear();
        self.active = 0;
        self.restore_workspace();
        if self.tabs.is_empty() {
            self.blank();
        }
    }

    fn commit_index(&mut self, push: bool, stage_visible: bool) {
        let t = &mut self.tabs[self.active];
        if !t.ready || t.busy() || t.page != Page::Local {
            return;
        }
        if t.message.trim().is_empty() && (!t.amend || !t.description.trim().is_empty()) {
            t.focus_message = true;
            self.toast("Enter a commit message.");
            return;
        }
        if t.changes.iter().any(|c| c.conflict) {
            t.errors = "Resolve and stage conflicted files before committing.".into();
            return;
        }
        let paths = if stage_visible {
            t.paths(false, false, None)
        } else {
            Vec::new()
        };
        let job = Job::commit_visible(t.commit_text(), t.amend, paths);
        t.after_push = push;
        if t.hidden_staged {
            self.confirm=Some(("The Git index contains hidden files. Commit all staged changes, including those files?".into(),job));
        } else {
            t.run(&self.pool, job);
        }
    }

    fn review_conflict(&mut self, path: &str) {
        let tab = &mut self.tabs[self.active];
        if !tab.ready || tab.busy() {
            return;
        }
        tab.switch(&self.pool, Page::Local);
        match super::resolve::Resolver::open(&tab.root, path) {
            Ok(resolver) => self.resolver = Some(resolver),
            Err(e) => tab.errors = format!("Resolve conflicts · {path}\n{e}"),
        }
    }

    fn git_dialog(&mut self, action: Action, target: &str) {
        let t = &self.tabs[self.active];
        if t.busy() {
            self.toast("Wait for the current Git operation to finish.");
            return;
        }
        if !t.ready && !matches!(action, Action::Clone | Action::Init) {
            return;
        }
        if action == Action::Pull
            && let Some(path) = t.conflict_path()
        {
            self.review_conflict(&path);
            return;
        }
        let detached = t.refs.branch == "HEAD" && action == Action::Pull;
        let action = if detached { Action::Checkout } else { action };
        let target = if detached { t.return_branch() } else { target };
        let tag;
        let target = if action == Action::Checkout
            && t.refs.tags.iter().any(|s| s == target)
            && !t.refs.branches.iter().any(|s| s == target)
        {
            tag = format!("refs/tags/{target}");
            &tag
        } else {
            target
        };
        let mut dialog =
            if action == Action::Clone && target.is_empty() && t.failed && t.root.is_absolute() {
                Dialog::clone_in_folder(&t.root, "")
            } else {
                Dialog::new(action, target, &t.refs.branch, &t.refs.remotes)
            };
        if matches!(
            action,
            Action::Checkout | Action::Branch | Action::GetBranch
        ) {
            dialog = dialog.with_dirty_changes(t.changes.len());
        }
        dialog.attach_refs(&t.refs, target.is_empty());
        if action == Action::GetBranch {
            dialog.bind_remote_list(
                &t.root,
                t.profile.as_ref().map(Profile::env).unwrap_or_default(),
            );
        }
        dialog.bind_owner(t.id);
        self.dialog_anchor = match action {
            Action::Fetch => self.toolbar_buttons[0],
            Action::Pull => self.toolbar_buttons[1],
            Action::Push => self.toolbar_buttons[2],
            Action::Stash => self.toolbar_buttons[3],
            Action::Branch => self.toolbar_buttons[4],
            Action::Clone | Action::Init => self.dialog_anchor,
            _ => Rect::NOTHING,
        };
        self.dialog = Some(dialog);
    }

    pub(super) fn dispatch(&mut self, ctx: &Context) {
        if self.cmds.is_empty() {
            return;
        }
        let owner = self.tabs[self.active].id;
        for cmd in std::mem::take(&mut self.cmds) {
            // Do not apply commands emitted by the previous tab to a new tab.
            if (self.tabs[self.active].id != owner && !matches!(&cmd, Cmd::Path(_)))
                || self.popup.is_some()
                || self.dialog.is_some()
                || self.confirm.is_some()
                || !self.tabs[self.active].errors.is_empty()
            {
                break;
            }
            let t = &mut self.tabs[self.active];
            match cmd {
                Cmd::New => self.new_manager(),
                Cmd::Open => {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("Open Git repository")
                        .pick_folder()
                    {
                        self.open(path);
                    }
                }
                Cmd::Path(path) => self.open(path),
                Cmd::ImportFork => match self.cfg.import_fork() {
                    Ok(count) => {
                        self.manager.refresh = true;
                        self.toast(format!("Added {count} repositories from Fork to Recent."))
                    }
                    Err(e) => t.errors = e,
                },
                Cmd::Activate(i) => self.activate_tab(i),
                Cmd::Close(i) => self.close_repo_tab(i),
                Cmd::Restore => {
                    if let Some(p) = self.closed.pop() {
                        self.open(p);
                    } else {
                        self.toast("No recently closed tabs.");
                    }
                }
                Cmd::Page(page) => {
                    if t.ready {
                        t.switch(&self.pool, page);
                    }
                }
                Cmd::Stashes => {
                    if t.ready {
                        if let Some(stash) = t.refs.stashes.first() {
                            t.sidebar_filter.clear();
                            t.reveal_stash = true;
                            t.jump_stash(&self.pool, stash.sha.clone());
                        } else {
                            self.git_dialog(Action::Stash, "");
                        }
                    }
                }
                Cmd::Action(action, target) => self.git_dialog(action, &target),
                Cmd::Run(job) => {
                    if t.ready || job.open.is_some() {
                        t.run(&self.pool, job);
                    }
                }
                Cmd::Cleanup(files) => {
                    if t.ready && !t.busy() && !files.is_empty() {
                        let mut dialog = Dialog::cleanup(files);
                        dialog.bind_owner(owner);
                        self.dialog_anchor = Rect::NOTHING;
                        self.dialog = Some(dialog);
                    }
                }
                Cmd::Confirm(msg, job) => {
                    if t.ready && !t.busy() {
                        self.confirm = Some((msg, job));
                    }
                }
                Cmd::Preferences => self.popup = Some(Popup::Preferences),
                Cmd::Accounts => {
                    if !t.ready {
                        continue;
                    }
                    self.recovered.clear();
                    self.account = t.profile.clone().unwrap_or_else(|| Profile {
                        name: t.refs.name.clone(),
                        email: t.refs.email.clone(),
                        ..Default::default()
                    });
                    self.popup = Some(Popup::Accounts);
                }
                Cmd::Quick => {
                    self.query.clear();
                    self.focus_query = true;
                    self.popup = Some(Popup::Quick);
                }
                Cmd::Update => {
                    self.updater.check(ctx);
                    self.popup = Some(Popup::Update);
                }
                Cmd::Help => self.popup = Some(Popup::Help),
                Cmd::Log => self.popup = Some(Popup::Log),
                Cmd::Stats => self.popup = Some(Popup::Stats),
                Cmd::InteractiveRebase => {
                    if !t.ready || t.busy() || !t.op.is_empty() {
                        self.toast("Finish the current operation before rebasing.");
                        continue;
                    }
                    let editor = redgit::actions::RebaseEditor::new(ctx, &t.root, &t.refs.branch);
                    ctx.data_mut(|data| data.insert_temp(Id::new("redgit_rebase"), editor));
                    self.popup = Some(Popup::Rebase);
                }
                Cmd::Resolve(path) => self.review_conflict(&path),
                Cmd::Workspace => {
                    self.new_workspace.clear();
                    self.popup = Some(Popup::Workspace);
                }
                Cmd::Switch(idx) => self.change_workspace(idx),
                Cmd::ShowHidden => {
                    if t.ready {
                        t.switch(&self.pool, Page::Local);
                        t.hidden_open = true;
                        if t.hidden.is_empty() {
                            self.toast("No hidden paths in this worktree.");
                        }
                    }
                }
                Cmd::Folder | Cmd::Console | Cmd::Editor => {
                    if t.ready
                        && let Err(err) = launch(&cmd, &t.root)
                    {
                        t.errors = err;
                    }
                }
                Cmd::FileHistory(path) => {
                    if !t.ready {
                        continue;
                    }
                    t.switch(&self.pool, Page::History);
                    t.path_filter = path;
                    t.history_filter.clear();
                    t.branch_filter.clear();
                    t.search = true;
                    t.history(&self.pool);
                }
                Cmd::Blame(sha, path) => {
                    if !t.ready {
                        continue;
                    }
                    if t.page != Page::Local {
                        t.panel = Panel::Changes;
                    }
                    t.show_file(
                        &self.pool,
                        File {
                            mode: "blame".into(),
                            sha,
                            path,
                            old: String::new(),
                        },
                    );
                }
                Cmd::Commit(push) => {
                    let stage_visible = ctx.input(|i| i.modifiers.command && i.modifiers.alt);
                    self.commit_index(push, stage_visible);
                }
                Cmd::Refresh => {
                    if t.ready {
                        t.refresh(&self.pool);
                    } else if t.failed && !t.root.as_os_str().is_empty() {
                        t.failed = false;
                        t.read(&self.pool, Read::Open);
                    } else {
                        self.manager.refresh = true;
                    }
                }
            }
        }
        ctx.request_repaint();
    }
}

pub(super) fn launch(action: &Cmd, root: &Path) -> Result<(), String> {
    use std::env;
    #[cfg(windows)]
    let mut command = {
        let windows =
            PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()));
        match action {
            Cmd::Folder => {
                let mut cmd = Command::new(windows.join("explorer.exe"));
                cmd.arg(root);
                cmd
            }
            Cmd::Console => return super::console::open(&windows, root),
            Cmd::Editor => {
                let code = [
                    ("LOCALAPPDATA", "Programs/Microsoft VS Code/Code.exe"),
                    ("ProgramFiles", "Microsoft VS Code/Code.exe"),
                    ("ProgramFiles(x86)", "Microsoft VS Code/Code.exe"),
                ]
                .into_iter()
                .filter_map(|(var, path)| env::var_os(var).map(|s| PathBuf::from(s).join(path)))
                .chain(
                    env::split_paths(&env::var_os("PATH").unwrap_or_default())
                        .filter(|dir| dir.is_absolute())
                        .map(|dir| dir.join("Code.exe")),
                )
                .find(|file| file.is_file())
                .ok_or_else(|| "Visual Studio Code was not found.".to_owned())?;
                let mut cmd = Command::new(code);
                cmd.arg(root);
                cmd
            }
            _ => return Ok(()),
        }
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut cmd = Command::new(match action {
            Cmd::Folder => if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            }
            .to_owned(),
            Cmd::Console => env::var("TERMINAL").unwrap_or_else(|_| "x-terminal-emulator".into()),
            _ => "code".into(),
        });
        if !matches!(action, Cmd::Console) {
            cmd.arg(root);
        }
        cmd
    };
    command
        .current_dir(root)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open external tool. {e}"))
}
