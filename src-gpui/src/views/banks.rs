// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! User EQ banks on the DAC: the list in Profiles, and the question where to
//! save an EQ.

use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{Disableable as _, Selectable as _};
use gpui_kit::component::{
    Sizable as _, Size, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    switch::Switch,
    v_flex,
};
use gpui_kit::*;

use super::actions;
use super::rename::{Labels, Problem, Rename};
use crate::design::{self, TYPE_LABEL, TYPE_SMALL};
use crate::i18n::{t, tr};
use crate::models::{Connected, Models};
use crate::ui::{self, Choice, Choices, Confirm, button, heading, icon_button, small};

fn open_bank(bank: u8, models: &Models, window: &mut Window, cx: &mut App) {
    let dac = models.dac(cx);
    let Some(connected) = dac.connected().filter(|_| dac.can_use_eq(cx)) else {
        return;
    };
    if connected.bank == Some(bank) && connected.problem.is_none() {
        return;
    }
    let open = move |models: &Models, _: &mut Window, cx: &mut App| {
        models.dac.update(cx, |dac, cx| dac.open_bank(bank, cx));
    };
    let question = match connected.bank {
        Some(current) if dac.has_unsaved_eq(cx) => {
            let current = connected.bank_number(current).to_string();
            let next = connected.bank_number(bank).to_string();
            Confirm {
                title: t("device:melodyBanks.discardTitle"),
                message: tr("device:melodyBanks.discardMessage", &[("number", &current)]),
                action: tr("device:melodyBanks.discardAndSwitch", &[("number", &next)]),
                danger: true,
            }
        }
        None if models.doc(cx).is_dirty() => actions::discard_for_dac(),
        _ => return open(models, window, cx),
    };
    actions::ask_about_dac(question, models, window, cx, open);
}

fn rename_bank(bank: u8, models: &Models, window: &mut Window, cx: &mut App) {
    let Some(connected) = models.dac(cx).connected() else {
        return;
    };
    let number = connected.bank_number(bank).to_string();
    let current = connected.bank_names.get(&bank).cloned().unwrap_or_default();
    let labels = Labels {
        title: tr("device:melodyBanks.renameLabel", &[("number", &number)]),
        field: t("device:melodyControls.slotName"),
        help: Some(t("device:melodyControls.nameDescription")),
        cancel: t("device:melodyBanks.cancelRename"),
        rename: t("device:melodyControls.rename"),
    };
    let dac = models.dac.clone();
    let unchanged = current.clone();
    Rename::open(
        labels,
        current,
        window,
        cx,
        move |name, _| {
            let fits =
                (1..=8).contains(&name.len()) && name.chars().all(|c| c.is_ascii_alphanumeric());
            if fits && !name.eq_ignore_ascii_case(&unchanged) {
                Ok(())
            } else {
                Err(Problem::Silent)
            }
        },
        move |name, dialog, window, cx| {
            dialog.busy = true;
            let view = cx.weak_entity();
            let window = window.window_handle();
            dac.update(cx, |dac, cx| {
                dac.rename_bank(bank, name.to_string(), cx, move |error, cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        if error.is_none() {
                            window.close_dialog(cx);
                        }
                        let _ = view.update(cx, |dialog, cx| {
                            dialog.busy = false;
                            dialog.error = error.map(SharedString::from);
                            cx.notify();
                        });
                    });
                });
            });
        },
    );
}

/// The banks of the connected DAC, if it has several.
pub fn list(models: &Models, cx: &App) -> Option<Div> {
    let dac = models.dac(cx);
    let connected = dac.connected().filter(|c| !c.banks().is_empty())?;
    let busy = dac.is_busy() || models.editor.read(cx).has_pending_draft();
    let named = connected.live_needs_bank();
    let heading = v_flex()
        .w_full()
        .gap(px(4.))
        .child(small(t("device:melodyBanks.title"), design::muted()).font_medium())
        .child(small(t("device:melodyBanks.instructions"), design::muted()));
    let rows = connected
        .banks()
        .iter()
        .map(|bank| row(*bank, connected, busy, models));
    let live = named.then(|| {
        let label = t("device:melodyBanks.live");
        let dac = models.dac.clone();
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(small(label.clone(), design::muted()))
                    .child(
                        Switch::new("melody-live")
                            .with_size(Size::Large)
                            .checked(!connected.is_live_paused())
                            .disabled(busy)
                            .accessibility_label(label)
                            .on_change(move |live, _, cx| {
                                let paused = !*live;
                                dac.update(cx, |dac, cx| dac.pause_live(paused, cx));
                            }),
                    ),
            )
            .child(small(
                t("device:melodyBanks.liveDescription"),
                design::muted(),
            ))
    });
    Some(
        v_flex()
            .w_full()
            .gap(px(8.))
            .mt(px(12.))
            .pb(px(12.))
            .border_b_1()
            .border_color(design::border_subtle())
            .child(heading)
            .child(v_flex().w_full().gap(px(2.)).px(px(8.)).children(rows))
            .children(live)
            .children(connected.problem.clone().map(ui::error_box)),
    )
}

fn row(bank: u8, connected: &Connected, busy: bool, models: &Models) -> Div {
    let index = usize::from(bank);
    let current = connected.bank == Some(bank);
    let number = connected.bank_number(bank).to_string();
    let number = [("number", number.as_str())];
    let name = connected
        .bank_names
        .get(&bank)
        .map(|name| SharedString::from(name.clone()))
        .unwrap_or_else(|| t("device:melodyBanks.storedOnDac"));
    let action = |run: fn(u8, &Models, &mut Window, &mut App)| {
        let models = models.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| run(bank, &models, window, cx)
    };
    let open = Button::new(("melody-bank-open", index))
        .ghost()
        .flex_1()
        .min_w(px(0.))
        .h(px(52.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(6.))
        .selected(current)
        .disabled(busy)
        .accessibility_label(tr("device:melodyBanks.openLabel", &number))
        .on_click(action(open_bank))
        .child(
            v_flex()
                .w_full()
                .min_w(px(0.))
                .items_start()
                .gap(px(2.))
                .child(heading(tr("device:melodySave.userBank", &number)))
                .child(small(name, design::muted())),
        );
    let editing = current.then(|| {
        div()
            .flex_none()
            .rounded(px(6.))
            .border_1()
            .border_color(design::primary().opacity(0.4))
            .bg(design::primary().opacity(0.08))
            .px(px(8.))
            .py(px(2.))
            .text_size(px(TYPE_SMALL))
            .font_medium()
            .text_color(design::primary())
            .child(t("device:melodyBanks.editing"))
    });
    let save = (!current).then(|| {
        let label = tr("device:melodyBanks.saveEditorLabel", &number);
        icon_button(("melody-bank-save", index), AssetIcon::Save, label)
            .disabled(busy)
            .on_click(action(actions::write_to_bank))
    });
    let rename = connected.live_needs_bank().then(|| {
        let label = tr("device:melodyBanks.renameLabel", &number);
        icon_button(("melody-bank-rename", index), AssetIcon::Pencil, label)
            .disabled(busy)
            .on_click(action(rename_bank))
    });
    super::selectable_row(current)
        .child(open)
        .children(editing)
        .children(save)
        .children(rename)
}

/// Asks which bank to save to, when none is open.
pub struct BankChooser {
    models: Models,
    bank: Entity<Choices<u8>>,
    session: u64,
    _dac: Subscription,
}

impl BankChooser {
    pub fn open(models: &Models, window: &mut Window, cx: &mut App) {
        let dac = models.dac(cx);
        let session = dac.session_id();
        let Some(connected) = dac.connected() else {
            return;
        };
        let choice = |bank: &u8| {
            let number = connected.bank_number(*bank).to_string();
            let label = match connected.bank_names.get(bank) {
                Some(name) => tr(
                    "device:melodySave.userBankNamed",
                    &[("number", &number), ("name", name)],
                ),
                None => tr("device:melodySave.userBank", &[("number", &number)]),
            };
            Choice::new(label, *bank)
        };
        let items: Vec<_> = connected.banks().iter().map(choice).collect();
        let first = items.first().map(|item| item.value);
        let bank = ui::choices(items, first.as_ref(), window, cx);
        let view = cx.new(|cx| Self {
            _dac: cx.observe_in(&models.dac, window, |this: &mut Self, dac, window, cx| {
                if !dac.read(cx).is_session(this.session) {
                    window.close_dialog(cx);
                }
                cx.notify();
            }),
            models: models.clone(),
            bank,
            session,
        });
        ui::open_dialog(t("device:melodySave.title"), 460., view, window, cx);
    }
}

impl Render for BankChooser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let (count, preamp) = actions::eq_summary(&self.models, cx);
        let busy = self.models.dac(cx).is_busy();
        let label = t("device:melodySave.bank");
        let text = |text| {
            div()
                .text_size(px(TYPE_LABEL))
                .line_height(relative(1.5))
                .text_color(design::muted())
                .child(text)
        };
        v_flex()
            .w_full()
            .gap(px(16.))
            .px(px(24.))
            .pb(px(20.))
            .child(text(tr(
                "device:pushEq.confirmWrite",
                &[("count", &count), ("preamp", &preamp)],
            )))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(6.))
                    .child(heading(label.clone()))
                    .child(ui::select(&self.bank, label, busy)),
            )
            .child(text(t("device:melodySave.effect")))
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        button("bank-chooser-cancel", t("device:melodySave.cancel"))
                            .ghost()
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        button("bank-chooser-save", t("device:melodySave.save"))
                            .primary()
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let bank = this.bank.read(cx).selected_value().copied();
                                window.close_dialog(cx);
                                this.models.dac.update(cx, |dac, cx| dac.push(bank, cx));
                            })),
                    ),
            )
    }
}
