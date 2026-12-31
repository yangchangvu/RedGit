//! A cleanup always targets a frozen list of files, never a directory pathspec.
use super::{Action, Dialog, Job, Step, valid_path};
use eframe::egui;
use std::path::Path;

#[derive(Clone, Default)]
pub struct Cleanup {
    pub tracked: Vec<String>,
    pub untracked: Vec<String>,
}

impl Cleanup {
    pub fn len(&self) -> usize {
        self.tracked.len() + self.untracked.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn verb(&self) -> &'static str {
        if self.untracked.is_empty() {
            "Discard"
        } else if self.tracked.is_empty() {
            "Delete"
        } else {
            "Discard & delete"
        }
    }
    pub(super) fn title(&self) -> &'static str {
        if self.untracked.is_empty() {
            "Discard changes"
        } else if !self.tracked.is_empty() {
            "Discard changes and delete files"
        } else if self.untracked.len() == 1 {
            "Delete untracked file"
        } else {
            "Delete untracked files"
        }
    }
    pub(super) fn job(&self) -> Result<Job, String> {
        if self.is_empty()
            || self
                .tracked
                .iter()
                .chain(&self.untracked)
                .any(|p| !valid_path(p) || p.ends_with('/'))
        {
            return Err("Choose files inside the repository.".into());
        }
        let mut job = Job {
            title: self.title().into(),
            cleanup: Some(self.clone()),
            ..Default::default()
        };
        if !self.tracked.is_empty() {
            job.steps = Job::discard(self.tracked.clone()).steps;
        }
        // git clean has no --pathspec-from-file. Leave room in the Windows
        // command line for Git's own switches, the executable and quoting.
        let mut chunk = Step::cmd(&["clean", "-f", "--"]);
        let mut units = 0;
        for path in &self.untracked {
            let cost = path.encode_utf16().count() + 3;
            if cost > 24000 {
                return Err("A selected file path is too long.".into());
            }
            if units + cost > 24000 {
                job.steps.push(chunk);
                chunk = Step::cmd(&["clean", "-f", "--"]);
                units = 0;
            }
            chunk.push(path);
            units += cost;
        }
        if units > 0 {
            job.steps.push(chunk)
        }
        Ok(job)
    }

    // Revalidate the full set before the first write, including when a
    // refresh while the confirmation was open changed the tracked state.
    pub(super) fn verify(&self, dir: &Path) -> Result<(), String> {
        let status = crate::engine::status(dir)?;
        let visible: std::collections::HashMap<_, _> = status
            .iter()
            .filter(|c| !c.conflict && c.worktree != ' ')
            .map(|c| (c.path.as_str(), c.worktree == '?'))
            .collect();
        for (paths, untracked) in [(&self.tracked, false), (&self.untracked, true)] {
            for path in paths {
                if visible.get(path.as_str()) != Some(&untracked) || dir.join(path).is_dir() {
                    return Err(format!(
                        "The selection changed. Review Local Changes and try again.\n{path}"
                    ));
                }
            }
        }
        Ok(())
    }
}

impl Dialog {
    pub fn cleanup(files: Cleanup) -> Self {
        let action = if files.untracked.is_empty() {
            Action::Discard
        } else {
            Action::DeleteFile
        };
        let mut dialog = Self::new(action, "", "", &[]);
        dialog.cleanup = Some(files);
        dialog
    }
}

impl Cleanup {
    pub(super) fn show(&self, ui: &mut egui::Ui) {
        use egui::{Align2, FontId, RichText, Sense, vec2};
        let n = self.len();
        let summary = if self.tracked.is_empty() {
            if n == 1 {
                "Delete this file permanently?".to_string()
            } else {
                format!("Delete {n} files permanently?")
            }
        } else if self.untracked.is_empty() {
            if n == 1 {
                "Discard unstaged edits to this file?".to_string()
            } else {
                format!("Discard unstaged edits to {n} files?")
            }
        } else {
            format!(
                "{} to discard  ·  {} to delete permanently",
                self.tracked.len(),
                self.untracked.len()
            )
        };
        ui.label(RichText::new(summary).strong());
        let bg = ui.visuals().faint_bg_color;
        let fg = ui.visuals().text_color();
        let muted = ui.visuals().weak_text_color();
        let mixed = !self.tracked.is_empty() && !self.untracked.is_empty();
        egui::Frame::NONE
            .fill(bg)
            .corner_radius(4)
            .inner_margin(6)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.;
                egui::ScrollArea::vertical()
                    .max_height(7. * 26.)
                    .min_scrolled_height(26.)
                    .auto_shrink([false, true])
                    .show_rows(ui, 26., n, |ui, range| {
                        for i in range {
                            let (path, verb) = if i < self.tracked.len() {
                                (&self.tracked[i], "Discard")
                            } else {
                                (&self.untracked[i - self.tracked.len()], "Delete")
                            };
                            let (r, response) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 26.),
                                Sense::hover(),
                            );
                            let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
                            let paint = ui.painter().with_clip_rect(ui.clip_rect().intersect(r));
                            let mut x = r.left() + 4.;
                            if mixed {
                                paint.text(
                                    egui::pos2(x, r.center().y),
                                    Align2::LEFT_CENTER,
                                    verb,
                                    FontId::proportional(11.5),
                                    if verb == "Delete" {
                                        ui.visuals().error_fg_color
                                    } else {
                                        muted
                                    },
                                );
                                x += 56.;
                            }
                            let mut draw = |s: &str, color, size| {
                                let mut job = egui::text::LayoutJob::simple_singleline(
                                    s.into(),
                                    FontId::proportional(size),
                                    color,
                                );
                                job.wrap.max_width = (r.right() - x - 5.).max(1.);
                                job.wrap.max_rows = 1;
                                job.wrap.break_anywhere = true;
                                let galley = paint.layout_job(job);
                                let w = galley.size().x;
                                paint.galley(
                                    egui::pos2(x, r.center().y - galley.size().y / 2.),
                                    galley,
                                    color,
                                );
                                x += w + 10.;
                            };
                            draw(name, fg, 13.);
                            if !folder.is_empty() {
                                draw(folder, muted, 12.);
                            }
                            response.on_hover_text(path);
                        }
                    });
            });
        let note = if self.tracked.is_empty() {
            "Git cannot recover deleted untracked files."
        } else if mixed {
            "Staged changes are kept. Git cannot recover deleted untracked files."
        } else {
            "Staged changes are kept. Unstaged edits will be lost."
        };
        ui.label(RichText::new(note).color(muted).size(12.));
    }
}
