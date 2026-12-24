use crate::{
    app::{App, Dialog},
    widgets::{self, Icon, Style},
};
use companion_core::{
    intent::today,
    money::{Direction, parse_amount, pounds},
};
use eframe::egui::{Align, Color32, Layout, Rect, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Form {
    #[default]
    None,
    Add(bool),
    Budget,
}

#[derive(Default)]
pub struct MoneyForm {
    form: Form,
    what: String,
    amount: String,
}

impl MoneyForm {
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl App {
    pub fn money_page(&mut self, ui: &mut Ui) {
        if !self.money_is_open() {
            return self.locked_page(ui, "My Money");
        }
        if self.offers_pin(ui, "My Money") {
            return;
        }
        let look = self.look;
        let today = today();
        let month = self.ledger.month(today);
        widgets::heading(ui, &look, "My Money");
        widgets::words(ui, &look, &format!("What you have written down for {}", today.format("%B")));
        widgets::panel(ui, &look, |ui| {
            ui.columns(2, |side| {
                widgets::ink(&mut side[0], &look, "Money coming in", 20.0, false);
                widgets::ink(&mut side[0], &look, &pounds(month.money_in), 36.0, true);
                widgets::ink(&mut side[1], &look, "Money going out", 20.0, false);
                widgets::ink(&mut side[1], &look, &pounds(month.money_out), 36.0, true);
            });
            if let Some(budget) = self.ledger.monthly_budget {
                let left = budget - month.money_out;
                let text = if left >= 0 {
                    format!("{} left of your {} budget", pounds(left), pounds(budget))
                } else {
                    format!("{} over your {} budget", pounds(-left), pounds(budget))
                };
                widgets::ink(ui, &look, &text, 20.0, true);
                let (bar, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                response.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &text));
                let part = (month.money_out as f32 / budget as f32).clamp(0.0, 1.0);
                let colour = if left < 0 { look.danger } else { look.good };
                let filled = Rect::from_min_size(bar.min, vec2(bar.width() * part, bar.height()));
                ui.painter().rect_filled(filled, 6.0, colour);
                ui.painter().rect_stroke(bar, 6.0, Stroke::new(1.5, look.ink_soft), StrokeKind::Inside);
            }
        });
        match self.money.form {
            Form::None => {
                ui.horizontal_wrapped(|ui| {
                    if widgets::button(ui, &look, None, "Add money spent", Style::Main).clicked() {
                        self.money.form = Form::Add(false);
                    }
                    if widgets::button(ui, &look, None, "Add money received", Style::Plain).clicked() {
                        self.money.form = Form::Add(true);
                    }
                    if widgets::button(ui, &look, None, "Set a monthly budget", Style::Plain).clicked() {
                        self.money.form = Form::Budget;
                    }
                    if self.ledger.can_undo() && widgets::button(ui, &look, None, "Undo", Style::Outline).clicked() {
                        if let Some(text) = self.ledger.undo() {
                            if self.money_changed() {
                                self.say(text);
                            }
                        }
                    }
                });
            }
            form => self.money_form(ui, form),
        }
        let entries: Vec<_> = self.ledger.in_month(today).into_iter().cloned().collect();
        if entries.is_empty() {
            widgets::words(ui, &look, "Nothing is written down for this month yet.");
            return;
        }
        widgets::subheading(ui, &look, "This month");
        widgets::panel(ui, &look, |ui| {
            for (index, entry) in entries.iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 330.0 * look.scale);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        widgets::ink(ui, &look, &entry.what, 20.0, true);
                        widgets::ink(ui, &look, &entry.date.format("%A, %-d %B").to_string(), 18.0, false);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, &look, None, "Remove", Style::Outline).clicked() {
                            self.dialog = Some(Dialog::RemoveEntry { id: entry.id, what: entry.what.clone() });
                        }
                        let (word, colour): (_, Color32) = match entry.direction {
                            Direction::In => ("in", look.good),
                            Direction::Out => ("out", look.ink),
                        };
                        let text = format!("{} {word}", pounds(entry.pence));
                        ui.label(RichText::new(text).font(look.bold(22.0)).color(colour));
                    });
                });
            }
        });
    }

    fn money_form(&mut self, ui: &mut Ui, form: Form) {
        let look = self.look;
        widgets::panel(ui, &look, |ui| {
            let title = match form {
                Form::Add(true) => "Add money received",
                Form::Add(false) => "Add money spent",
                _ => "Set a monthly budget",
            };
            widgets::ink(ui, &look, title, 24.0, true);
            let width = ui.available_width().min(520.0);
            if form != Form::Budget {
                widgets::field(ui, &look, "What was it for?", &mut self.money.what, width, false);
            }
            widgets::field(ui, &look, "How much, in pounds?", &mut self.money.amount, width, false);
            ui.horizontal_wrapped(|ui| {
                if widgets::button(ui, &look, Some(Icon::Money), "Save", Style::Main).clicked() {
                    self.save_money_form(form);
                }
                if widgets::button(ui, &look, None, "Cancel", Style::Outline).clicked() {
                    self.money.clear();
                }
            });
        });
    }

    fn save_money_form(&mut self, form: Form) {
        let Some(pence) = parse_amount(&self.money.amount) else {
            self.say("I could not read that amount. Please type it like 12.50");
            return;
        };
        let what = self.money.what.trim().to_owned();
        let said = match form {
            Form::Budget => {
                self.ledger.set_budget(Some(pence));
                format!("Your budget is now {} a month.", pounds(pence))
            }
            _ if what.is_empty() => {
                self.say("Please type what it was for.");
                return;
            }
            Form::Add(received) => {
                let direction = if received { Direction::In } else { Direction::Out };
                self.ledger.add(today(), &what, pence, direction);
                format!("I have written down {} for “{what}”.", pounds(pence))
            }
            Form::None => return,
        };
        self.money.clear();
        if self.money_changed() {
            self.say(said);
        }
    }
}
