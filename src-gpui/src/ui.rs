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
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    Icon, IndexPath, Sizable as _, Size, StyledExt as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::design::{self, TYPE_BODY, TYPE_LABEL, TYPE_SMALL};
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
                    .rounded(px(design::RADIUS))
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
        .h(px(design::CONTROL))
        .px(px(10.))
        .rounded(px(design::RADIUS))
        .bg(design::field())
        .border_color(transparent_black())
        .text_color(design::text())
        .text_size(px(TYPE_LABEL))
}

pub fn card() -> Div {
    v_flex()
        .w_full()
        .rounded(px(design::CARD_RADIUS))
        .bg(design::card())
        .overflow_hidden()
}

/// An icon that explains its neighbor when pointed at.
pub fn help(text: SharedString) -> Stateful<Div> {
    div()
        .id(text.clone())
        .role(Role::Image)
        .aria_label(text.clone())
        .flex_none()
        .child(
            Icon::new(IconName::Info)
                .with_size(px(14.))
                .text_color(design::muted().opacity(0.7)),
        )
        .tooltip(move |window, cx| {
            Tooltip::new(text.clone())
                .max_w(px(300.))
                .text_size(px(TYPE_SMALL))
                .build(window, cx)
        })
}

/// A setting's name, its explanation on hover, and what is wrong with it.
pub fn info_block(title: SharedString, description: SharedString, error: bool) -> Div {
    let (help_text, problem) = if error {
        (None, Some(description))
    } else {
        (Some(description).filter(|text| !text.is_empty()), None)
    };
    v_flex()
        .flex_1()
        .min_w(px(0.))
        .gap(px(2.))
        .child(
            h_flex()
                .items_center()
                .gap(px(6.))
                .child(heading(title).min_w(px(0.)))
                .children(help_text.map(help)),
        )
        .children(problem.map(|text| small(text, design::destructive_foreground())))
}

pub fn error_box(message: impl Into<SharedString>) -> Div {
    small(message, design::destructive_foreground())
        .w_full()
        .rounded(px(design::RADIUS))
        .bg(design::destructive_foreground().opacity(0.1))
        .px(px(12.))
        .py(px(8.))
}

/// A short state next to a name.
pub fn badge(text: impl Into<SharedString>, color: Hsla) -> Div {
    small(text, color)
        .flex_none()
        .font_medium()
        .rounded(px(6.))
        .bg(color.opacity(0.12))
        .px(px(7.))
        .py(px(1.))
}

/// Page sections, one of them shown.
pub fn tabs<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: impl IntoIterator<Item = Choice<T>>,
    current: T,
    on_change: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    let tabs = options.into_iter().enumerate().map(|(index, option)| {
        let active = option.value == current;
        let on_change = on_change.clone();
        button((id, index), option.label)
            .ghost()
            .h(px(30.))
            .px(px(10.))
            .selected(active)
            .text_color(if active {
                design::text()
            } else {
                design::muted()
            })
            .on_click(move |_, window, cx| on_change(option.value, window, cx))
    });
    h_flex().flex_none().gap(px(2.)).children(tabs)
}

/// Facts, one per line.
pub fn facts(rows: impl IntoIterator<Item = (SharedString, SharedString)>) -> Div {
    let rows = rows.into_iter().enumerate().map(|(index, (label, value))| {
        h_flex()
            .w_full()
            .min_h(px(40.))
            .py(px(8.))
            .items_center()
            .gap(px(16.))
            .text_size(px(TYPE_LABEL))
            .when(index > 0, |row| {
                row.border_t_1().border_color(design::border())
            })
            .child(div().flex_none().text_color(design::muted()).child(label))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_align(TextAlign::Right)
                    .text_color(design::text())
                    .child(value),
            )
    });
    card().px(px(16.)).children(rows)
}

/// What a page shows when there is nothing to work on.
pub fn empty_state(icon: IconName, title: SharedString) -> Div {
    v_flex()
        .w_full()
        .items_center()
        .gap(px(12.))
        .child(
            h_flex()
                .size(px(48.))
                .justify_center()
                .rounded(px(14.))
                .bg(design::card())
                .child(
                    Icon::new(icon)
                        .with_size(px(24.))
                        .text_color(design::text()),
                ),
        )
        .child(
            div()
                .text_size(px(TYPE_BODY))
                .font_medium()
                .text_color(design::text())
                .child(title),
        )
}

/// A button showing its own accessibility label.
pub fn button(id: impl Into<ElementId>, label: SharedString) -> Button {
    Button::new(id)
        .h(px(design::CONTROL))
        .px(px(12.))
        .rounded(px(design::RADIUS))
        .accessibility_label(label.clone())
        .child(div().text_size(px(TYPE_LABEL)).font_medium().child(label))
}

/// Like `button`, with an icon in front.
pub fn labeled_button(id: impl Into<ElementId>, icon: IconName, label: SharedString) -> Button {
    Button::new(id)
        .h(px(design::CONTROL))
        .px(px(12.))
        .rounded(px(design::RADIUS))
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
        .rounded(px(design::RADIUS))
        .text_color(design::muted())
        .accessibility_label(label.clone())
        .tooltip(label)
        .child(Icon::new(icon).with_size(px(16.)))
}

/// Makes a button unavailable and look it.
pub fn disable_if(button: Button, disabled: bool) -> Button {
    button
        .disabled(disabled)
        .when(disabled, |button| button.opacity(0.4))
}

fn bare_input(input: &Entity<InputState>, label: SharedString) -> Input {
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
        .text_color(design::text())
}

fn input_frame() -> Div {
    h_flex()
        .w_full()
        .h(px(design::CONTROL))
        .px(px(10.))
        .gap(px(8.))
        .items_center()
        .rounded(px(design::RADIUS))
        .bg(design::field())
}

/// The app's single-line text input.
pub fn text_field(input: &Entity<InputState>, label: SharedString, invalid: bool) -> Div {
    input_frame()
        .when(invalid, |frame| {
            frame
                .border_1()
                .border_color(design::destructive_foreground())
        })
        .child(bare_input(input, label))
}

pub fn search_field(input: &Entity<InputState>, label: SharedString) -> Div {
    input_frame()
        .child(
            Icon::new(IconName::Search)
                .with_size(px(15.))
                .text_color(design::muted()),
        )
        .child(bare_input(input, label))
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
        .min_h(px(52.))
        .py(px(8.))
        .gap(px(16.))
        .items_center()
        .justify_between()
        .when(!last, |row| row.border_b_1().border_color(design::border()))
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
        .with_size(Size::Medium)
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
        Button::new((id, index))
            .ghost()
            .h(px(28.))
            .px(px(10.))
            .rounded(px(6.))
            .disabled(disabled)
            .selected(active)
            .accessibility_label(option.label.clone())
            .on_click(move |_, window, cx| on_change(option.value, window, cx))
            .when(active, |button| button.bg(design::chosen_segment()))
            .child(small(option.label, color))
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
        .rounded(px(design::RADIUS))
        .bg(design::field())
        .children(buttons)
}
