//! Review the current worktree file when Git still has unmerged index entries.
//! No reconstruction from ours/theirs: the user may have combined both by hand.
use super::*;
use redgit::diff::DiffView;
use std::sync::mpsc::{self, Receiver, TryRecvError};

struct Ready {
    job: Option<Job>,
    sides: [Option<DiffView>; 2],
    selected: usize,
}

pub(super) struct Review {
    pending: Receiver<Result<Ready, String>>,
    ready: Option<Ready>,
    error: Option<String>,
    split: bool,
    pub(super) submit: Option<Job>,
}

impl Review {
    pub(super) fn begin(root: PathBuf, path: String, content: String) -> Self {
        let (tx, pending) = mpsc::channel();
        std::thread::spawn(move || {
            let result = Job::review_resolution(&root, &path, content).map(|(job, patches)| {
                let selected = usize::from(patches[0].is_none());
                let sides = patches.map(|patch| {
                    patch.map(|raw| {
                        let mut view = DiffView::default();
                        view.set(&path, &raw, "review");
                        view
                    })
                });
                Ready {
                    job: Some(job),
                    sides,
                    selected,
                }
            });
            let _ = tx.send(result);
        });
        Self {
            pending,
            ready: None,
            error: None,
            split: false,
            submit: None,
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, ctx: &Context, path: &str) -> bool {
        let p = Palette::new(ui.visuals().dark_mode);
        if self.error.is_none() && self.ready.is_none() {
            match self.pending.try_recv() {
                Ok(Ok(data)) => self.ready = Some(data),
                Ok(Err(e)) => self.error = Some(e),
                Err(TryRecvError::Disconnected) => {
                    self.error = Some("Could not load the conflict.".into())
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(45)),
            }
        }
        ui.add(Label::new(RichText::new(path).strong()).truncate())
            .on_hover_text(path);
        ui.label("No conflict markers remain. Git still needs you to confirm the saved file.");
        if let Some(ready) = &mut self.ready {
            ui.horizontal(|ui| {
                ui.weak("Compare saved file with");
                for (i, caption) in ["Ours", "Theirs"].iter().enumerate() {
                    if ready.sides[i].is_some() {
                        ui.selectable_value(&mut ready.selected, i, *caption);
                    }
                }
            });
            let area = vec2(
                ui.available_width(),
                (ctx.content_rect().height() - 276.).clamp(115., 410.),
            );
            let (rect, _) = ui.allocate_exact_size(area, Sense::hover());
            ui.painter().rect_filled(rect, 4, p.soft);
            let mut diff = ui.new_child(
                UiBuilder::new()
                    .max_rect(rect.shrink(1.))
                    .id_salt(("resolution", ready.selected)),
            );
            diff.set_clip_rect(rect.intersect(ui.clip_rect()));
            if let Some(view) = &mut ready.sides[ready.selected] {
                view.show(&mut diff, &mut self.split);
            }
        } else if let Some(error) = &self.error {
            ui.colored_label(p.red, error);
        } else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Comparing file versions…");
            });
        }
        ui.separator();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let stage = ui.add_enabled(
                self.ready.is_some(),
                Button::new(
                    RichText::new("Mark resolved")
                        .color(Color32::WHITE)
                        .strong(),
                )
                .fill(rgb(0x196bbc))
                .min_size(vec2(124., 32.))
                .corner_radius(4),
            );
            if stage.clicked()
                && let Some(ready) = &mut self.ready
            {
                self.submit = ready.job.take();
                close = true;
            }
            close |= ui
                .add(
                    Button::new("Cancel")
                        .min_size(vec2(80., 32.))
                        .corner_radius(4),
                )
                .clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.weak("Stages this file as saved. No files are overwritten.");
            });
        });
        close
    }
}
