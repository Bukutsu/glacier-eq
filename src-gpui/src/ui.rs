// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Small pieces shared by the views: notices, confirmations, dropdowns whose
//! options carry values, and the card and row building blocks.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Disableable as _, Selectable as _};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::searchable_list::SearchableListItem;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    Icon, IndexPath, Sizable as _, Size, StyledExt as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::{self, TYPE_LABEL, TYPE_SMALL};
use crate::i18n::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Success,
    Error,
    Info,
}

/// Something to tell the user. Models emit these; the shell shows them.
#[derive(Clone, Debug)]
pub struct Notice {
    pub kind: NoticeKind,
    pub message: SharedString,
    /// A label and the URL it opens. Such a notice stays until dismissed.
    pub link: Option<(SharedString, String)>,
}

impl Notice {
    pub fn success(message: impl Into<SharedString>) -> Self {
        Self::new(NoticeKind::Success, message)
    }

    pub fn error(message: impl Into<SharedString>) -> Self {
        Self::new(NoticeKind::Error, message)
    }

    pub fn new(kind: NoticeKind, message: impl Into<SharedString>) -> Self {
        Self {
            kind,
            message: message.into(),
            link: None,
        }
    }

    /// Replaces the notice on screen, so a burst never piles up.
    pub fn show(self, window: &mut Window, cx: &mut App) {
        struct OneNotice;
        let mut note = match self.kind {
            NoticeKind::Error => Notification::error(self.message),
            NoticeKind::Success => Notification::success(self.message),
            NoticeKind::Info => Notification::info(self.message),
        }
        .id::<OneNotice>()
        .placement(Anchor::BottomRight);
        if let Some((label, url)) = self.link {
            note = note.autohide(false).action(move |_, _, _| {
                let url = url.clone();
                Button::new("notice-link")
                    .ghost()
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .label(label.clone())
                    .on_click(move |_, _, cx| cx.open_url(&url))
            });
        }
        window.push_notification(note, cx);
    }
}

/// A question to answer before something happens.
pub struct Confirm {
    pub title: SharedString,
    pub message: SharedString,
    pub action: SharedString,
    pub danger: bool,
}

impl Confirm {
    /// Runs `on_confirm` once if the user agrees. The dialog is already
    /// closed by then, so the handler may open another one.
    pub fn ask(
        self,
        window: &mut Window,
        cx: &mut App,
        on_confirm: impl Fn(&(), &mut Window, &mut App) + 'static,
    ) {
        type Handler = Rc<Cell<Option<Box<dyn Fn(&(), &mut Window, &mut App)>>>>;
        let on_confirm: Handler = Rc::new(Cell::new(Some(Box::new(on_confirm))));
        window.open_dialog(cx, move |dialog, _, _| {
            let on_confirm = on_confirm.clone();
            let button = |id: &'static str, label: SharedString| {
                Button::new(id)
                    .h(px(36.))
                    .px(px(12.))
                    .rounded(px(6.))
                    .accessibility_label(label.clone())
                    .child(label)
            };
            let confirm =
                button("confirm-action", self.action.clone()).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    if let Some(on_confirm) = on_confirm.take() {
                        on_confirm(&(), window, cx);
                    }
                });
            let footer = h_flex()
                .w_full()
                .items_center()
                .justify_end()
                .gap(px(8.))
                .child(
                    button("confirm-cancel", t("shell:actions.cancel"))
                        .secondary()
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                )
                .child(if self.danger {
                    confirm.danger()
                } else {
                    confirm.primary()
                });
            dialog
                .title(self.title.clone())
                .centered()
                .w(px(480.))
                .child(
                    div()
                        .text_size(px(TYPE_LABEL))
                        .line_height(relative(1.6))
                        .text_color(design::muted())
                        .child(self.message.clone()),
                )
                .footer(footer)
        });
    }
}

/// Shows a view in a dialog. The view closes it with `window.close_dialog`.
pub fn open_dialog(
    title: SharedString,
    width: f32,
    view: impl Into<AnyView>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = view.into();
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(title.clone())
            .centered()
            .w(px(width))
            .child(view.clone())
    });
}

/// A dropdown option: what the user reads and what it means.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice<T> {
    pub label: SharedString,
    pub value: T,
}

impl<T> Choice<T> {
    pub fn new(label: impl Into<SharedString>, value: T) -> Self {
        Self {
            label: label.into(),
            value,
        }
    }
}

impl<T: Clone + PartialEq + 'static> SearchableListItem for Choice<T> {
    type Value = T;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &T {
        &self.value
    }
}

pub type Choices<T> = SelectState<Vec<Choice<T>>>;

pub fn choices<T: Clone + PartialEq + 'static>(
    items: Vec<Choice<T>>,
    selected: Option<&T>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Choices<T>> {
    let index = selected
        .and_then(|selected| items.iter().position(|item| item.value == *selected))
        .map(|index| IndexPath::default().row(index));
    cx.new(|cx| SelectState::new(items, index, window, cx))
}

pub fn set_choices<T: Clone + PartialEq + 'static>(
    state: &Entity<Choices<T>>,
    items: Vec<Choice<T>>,
    selected: Option<&T>,
    window: &mut Window,
    cx: &mut App,
) {
    state.update(cx, |select, cx| {
        select.set_items(items, window, cx);
        match selected {
            Some(selected) => select.set_selected_value(selected, window, cx),
            None => select.set_selected_index(None, window, cx),
        }
    });
}

/// The app's dropdown style.
pub fn select<T: Clone + PartialEq + 'static>(
    state: &Entity<Choices<T>>,
    label: SharedString,
    disabled: bool,
) -> Select<Vec<Choice<T>>> {
    Select::new(state)
        .disabled(disabled)
        .accessibility_label(label)
        .w_full()
        .h(px(36.))
        .px(px(10.))
        .rounded(px(6.))
        .bg(design::field())
        .border_color(design::input_border())
        .text_color(design::text())
        .text_size(px(TYPE_LABEL))
}

pub fn card() -> Div {
    v_flex()
        .w_full()
        .rounded(px(10.))
        .border_1()
        .border_color(design::border())
        .bg(design::card())
        .overflow_hidden()
}

/// A setting's name above its description.
pub fn info_block(title: SharedString, description: SharedString, error: bool) -> Div {
    v_flex()
        .flex_grow(1.)
        .flex_shrink(1.)
        .flex_basis(px(240.))
        .min_w(px(0.))
        .gap(px(4.))
        .child(
            div()
                .text_size(px(TYPE_LABEL))
                .font_medium()
                .text_color(design::text())
                .child(title),
        )
        .child(
            div()
                .text_size(px(TYPE_SMALL))
                .line_height(relative(1.5))
                .text_color(if error {
                    design::destructive_foreground()
                } else {
                    design::muted()
                })
                .child(description),
        )
}

pub fn error_box(message: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .rounded(px(6.))
        .border_1()
        .border_color(design::destructive_foreground().opacity(0.4))
        .px(px(12.))
        .py(px(10.))
        .text_size(px(TYPE_SMALL))
        .line_height(relative(1.5))
        .text_color(design::destructive_foreground())
        .child(message.into())
}

/// A button showing its own accessibility label.
pub fn button(id: impl Into<ElementId>, label: SharedString) -> Button {
    Button::new(id)
        .h(px(36.))
        .px(px(12.))
        .rounded(px(6.))
        .accessibility_label(label.clone())
        .child(div().text_size(px(TYPE_LABEL)).font_medium().child(label))
}

/// Like `button`, with an icon in front.
pub fn labeled_button(id: impl Into<ElementId>, icon: IconName, label: SharedString) -> Button {
    Button::new(id)
        .h(px(36.))
        .px(px(12.))
        .rounded(px(6.))
        .accessibility_label(label.clone())
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .child(Icon::new(icon).with_size(px(16.)))
                .child(div().text_size(px(TYPE_LABEL)).font_medium().child(label)),
        )
}

/// A small square button whose label is its tooltip.
pub fn icon_button(id: impl Into<ElementId>, icon: IconName, label: SharedString) -> Button {
    Button::new(id)
        .ghost()
        .size(px(28.))
        .p(px(0.))
        .rounded(px(6.))
        .accessibility_label(label.clone())
        .tooltip(label)
        .child(
            Icon::new(icon)
                .with_size(px(15.))
                .text_color(design::muted()),
        )
}

/// The app's single-line text input.
pub fn text_field(input: &Entity<InputState>, label: SharedString, invalid: bool) -> Div {
    h_flex()
        .w_full()
        .h(px(36.))
        .px(px(10.))
        .items_center()
        .rounded(px(6.))
        .border_1()
        .border_color(if invalid {
            design::destructive_foreground()
        } else {
            design::input_border()
        })
        .bg(design::field())
        .child(
            Input::new(input)
                .aria_label(label)
                .appearance(false)
                .bordered(false)
                .focus_bordered(false)
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .p(px(0.))
                .text_size(px(TYPE_LABEL))
                .text_color(design::text()),
        )
}

pub fn small(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .text_size(px(TYPE_SMALL))
        .line_height(relative(1.5))
        .text_color(color)
        .child(text.into())
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(TYPE_LABEL))
        .font_medium()
        .line_height(relative(1.4))
        .text_color(design::text())
        .child(text.into())
}

/// One line of a settings card: what it is on the left, a control on the right.
pub fn setting_row(
    title: SharedString,
    description: SharedString,
    control: impl IntoElement,
    last: bool,
) -> Div {
    h_flex()
        .w_full()
        .flex_wrap()
        .min_h(px(76.))
        .py(px(16.))
        .gap(px(24.))
        .items_center()
        .justify_between()
        .when(!last, |row| {
            row.border_b_1().border_color(design::border_medium())
        })
        .child(info_block(title, description, false))
        .child(
            h_flex()
                .flex_none()
                .items_center()
                .justify_end()
                .gap(px(8.))
                .child(control),
        )
}

pub fn toggle(
    id: &'static str,
    label: SharedString,
    checked: bool,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Switch {
    Switch::new(id)
        .with_size(Size::Large)
        .checked(checked)
        .accessibility_label(label)
        .on_change(move |checked, window, cx| on_change(*checked, window, cx))
}

/// Mutually exclusive options side by side. `current` may match none.
pub fn segmented<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: Vec<Choice<T>>,
    current: Option<T>,
    disabled: bool,
    on_change: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Stateful<Div> {
    let buttons = options.into_iter().enumerate().map(|(index, option)| {
        let active = current == Some(option.value);
        let on_change = on_change.clone();
        let color = if active {
            design::text()
        } else {
            design::muted()
        };
        let button = Button::new((id, index))
            .h(px(32.))
            .px(px(10.))
            .rounded(px(4.))
            .disabled(disabled)
            .selected(active)
            .accessibility_label(option.label.clone())
            .on_click(move |_, window, cx| on_change(option.value, window, cx))
            .child(small(option.label, color));
        if active {
            button.secondary()
        } else {
            button.ghost()
        }
    });
    h_flex()
        .id(id)
        .role(Role::Group)
        .flex_none()
        .max_w_full()
        .flex_wrap()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(6.))
        .bg(design::accent())
        .children(buttons)
}
