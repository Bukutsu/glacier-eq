// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! A dialog that asks for a new name.

use gpui_kit::base::Disableable as _;
use gpui_kit::component::{
    WindowExt as _,
    button::ButtonVariants as _,
    h_flex,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit::*;

use crate::design;
use crate::ui::{self, button, heading, small, text_field};

/// What is wrong with the typed name.
pub enum Problem {
    /// Nothing worth saying, such as an empty or unchanged name.
    Silent,
    Explained(SharedString),
}

pub struct Labels {
    pub title: SharedString,
    pub field: SharedString,
    pub help: Option<SharedString>,
    pub cancel: SharedString,
    pub rename: SharedString,
}

type Check = Box<dyn Fn(&str, &App) -> Result<(), Problem>>;
type Submit = Box<dyn Fn(&str, &mut Rename, &mut Window, &mut Context<Rename>)>;

pub struct Rename {
    labels: Labels,
    input: Entity<InputState>,
    check: Check,
    submit: Submit,
    pub error: Option<SharedString>,
    /// Waiting for the DAC to accept the name.
    pub busy: bool,
    _typing: Subscription,
}

impl Rename {
    /// `submit` closes the dialog with `window.close_dialog`, or sets `error`.
    pub fn open(
        labels: Labels,
        current: String,
        window: &mut Window,
        cx: &mut App,
        check: impl Fn(&str, &App) -> Result<(), Problem> + 'static,
        submit: impl Fn(&str, &mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let title = labels.title.clone();
        let view = cx.new(|cx| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(current));
            input.update(cx, |input, cx| input.focus(window, cx));
            Self {
                _typing: cx.subscribe_in(
                    &input,
                    window,
                    |this: &mut Self, _, event, window, cx| match event {
                        InputEvent::Change => cx.notify(),
                        InputEvent::PressEnter { .. } => this.submit(window, cx),
                        _ => {}
                    },
                ),
                labels,
                input,
                check: Box::new(check),
                submit: Box::new(submit),
                error: None,
                busy: false,
            }
        });
        ui::open_dialog(title, 480., view, window, cx);
    }

    fn name(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_string()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name(cx);
        if self.busy || (self.check)(&name, cx).is_err() {
            return;
        }
        self.error = None;
        // Lend the callback out, since it gets the dialog itself.
        let submit = std::mem::replace(&mut self.submit, Box::new(|_, _, _, _| {}));
        submit(&name, self, window, cx);
        self.submit = submit;
        cx.notify();
    }
}

impl Render for Rename {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let problem = (self.check)(&self.name(cx), cx).err();
        let blocked = problem.is_some() || self.busy;
        let explained = match problem {
            Some(Problem::Explained(message)) => Some(message),
            _ => None,
        };
        let field = self.labels.field.clone();
        v_flex()
            .w_full()
            .gap(px(8.))
            .pt(px(12.))
            .px(px(24.))
            .pb(px(24.))
            .child(heading(field.clone()))
            .child(text_field(&self.input, field, explained.is_some()))
            .children(
                self.labels
                    .help
                    .clone()
                    .map(|help| small(help, design::muted())),
            )
            .children(explained.map(|text| small(text, design::warning_foreground())))
            .children(self.error.clone().map(ui::error_box))
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .mt(px(8.))
                    .child(
                        button("rename-cancel", self.labels.cancel.clone())
                            .ghost()
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        button("rename-save", self.labels.rename.clone())
                            .primary()
                            .disabled(blocked)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}
