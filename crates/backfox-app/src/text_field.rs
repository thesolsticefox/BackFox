use gpui::{
    Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton, Render, SharedString,
    Window, div, prelude::*, px,
};

use crate::theme::Theme;

#[derive(Debug, Clone)]
pub enum TextFieldEvent {
    Changed(String),
    Submitted,
}

/// Lightweight, responsive, zero-dependency GPUI text field with keyboard editing,
/// clipboard paste/copy, placeholder, and optional secret masking (for PATs).
pub struct TextField {
    id: SharedString,
    focus_handle: FocusHandle,
    value: String,
    placeholder: SharedString,
    masked: bool,
    cursor: usize,
    select_all: bool,
    compact: bool,
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl TextField {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            id: SharedString::from(format!("field-{}", uuid::Uuid::new_v4())),
            focus_handle: cx.focus_handle(),
            value: String::new(),
            placeholder: placeholder.into(),
            masked: false,
            cursor: 0,
            select_all: false,
            compact: false,
        }
    }

    pub fn with_value(mut self, initial: impl Into<String>) -> Self {
        let val = initial.into();
        self.cursor = val.chars().count();
        self.value = val;
        self
    }

    pub fn masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }

    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn set_value(&mut self, val: impl Into<String>, cx: &mut Context<Self>) {
        self.value = val.into();
        self.cursor = self.value.chars().count();
        self.select_all = false;
        cx.emit(TextFieldEvent::Changed(self.value.clone()));
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.value.clear();
        self.cursor = 0;
        self.select_all = false;
        cx.emit(TextFieldEvent::Changed(String::new()));
        cx.notify();
    }

    fn byte_index_for_char(&self, char_idx: usize) -> usize {
        self.value
            .char_indices()
            .nth(char_idx)
            .map(|(idx, _)| idx)
            .unwrap_or(self.value.len())
    }

    fn insert_str(&mut self, text: &str, cx: &mut Context<Self>) {
        let sanitized: String = text.chars().filter(|c| !c.is_control()).collect();
        if sanitized.is_empty() {
            return;
        }
        if self.select_all {
            self.value.clear();
            self.cursor = 0;
            self.select_all = false;
        }
        let byte_idx = self.byte_index_for_char(self.cursor);
        self.value.insert_str(byte_idx, &sanitized);
        self.cursor += sanitized.chars().count();
        cx.emit(TextFieldEvent::Changed(self.value.clone()));
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let cmd_or_ctrl = ks.modifiers.platform || ks.modifiers.control;

        if cmd_or_ctrl {
            match ks.key.as_str() {
                "v" => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                    {
                        self.insert_str(&text, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                "c" => {
                    if !self.masked && !self.value.is_empty() {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(self.value.clone()));
                    }
                    cx.stop_propagation();
                    return;
                }
                "x" => {
                    if !self.masked && !self.value.is_empty() {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(self.value.clone()));
                        self.clear(cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                "a" => {
                    self.select_all = !self.value.is_empty();
                    self.cursor = self.value.chars().count();
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "u" | "backspace" => {
                    self.clear(cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        match ks.key.as_str() {
            "backspace" => {
                if self.select_all {
                    self.clear(cx);
                } else if self.cursor > 0 {
                    let end = self.byte_index_for_char(self.cursor);
                    let start = self.byte_index_for_char(self.cursor - 1);
                    self.value.replace_range(start..end, "");
                    self.cursor -= 1;
                    cx.emit(TextFieldEvent::Changed(self.value.clone()));
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "delete" => {
                if self.select_all {
                    self.clear(cx);
                } else {
                    let len = self.value.chars().count();
                    if self.cursor < len {
                        let start = self.byte_index_for_char(self.cursor);
                        let end = self.byte_index_for_char(self.cursor + 1);
                        self.value.replace_range(start..end, "");
                        cx.emit(TextFieldEvent::Changed(self.value.clone()));
                        cx.notify();
                    }
                }
                cx.stop_propagation();
            }
            "left" => {
                if self.select_all {
                    self.select_all = false;
                    self.cursor = 0;
                    cx.notify();
                } else if self.cursor > 0 {
                    self.cursor -= 1;
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "right" => {
                if self.select_all {
                    self.select_all = false;
                    self.cursor = self.value.chars().count();
                    cx.notify();
                } else if self.cursor < self.value.chars().count() {
                    self.cursor += 1;
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "home" => {
                self.select_all = false;
                self.cursor = 0;
                cx.notify();
                cx.stop_propagation();
            }
            "end" => {
                self.select_all = false;
                self.cursor = self.value.chars().count();
                cx.notify();
                cx.stop_propagation();
            }
            "enter" => {
                cx.emit(TextFieldEvent::Submitted);
                cx.stop_propagation();
            }
            "escape" => {
                cx.stop_propagation();
            }
            _ => {
                if !cmd_or_ctrl && let Some(ch) = ks.key_char.as_deref() {
                    self.insert_str(ch, cx);
                    cx.stop_propagation();
                }
            }
        }
    }
}

impl Focusable for TextField {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_focused = self.focus_handle.is_focused(window);
        let height = if self.compact { px(30.) } else { px(34.) };

        let display_text = if self.masked {
            "•".repeat(self.value.chars().count())
        } else {
            self.value.clone()
        };

        let is_empty = display_text.is_empty();
        let (before_cursor, after_cursor) = if is_empty {
            (String::new(), String::new())
        } else {
            let split_chars = self.cursor.min(display_text.chars().count());
            let before: String = display_text.chars().take(split_chars).collect();
            let after: String = display_text.chars().skip(split_chars).collect();
            (before, after)
        };

        div()
            .id(self.id.clone())
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.select_all = false;
                    this.cursor = this.value.chars().count();
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(Self::on_key_down))
            .h(height)
            .w_full()
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(Theme::bg_input())
            .border_1()
            .border_color(if is_focused {
                Theme::border_focus()
            } else {
                Theme::border_default()
            })
            .text_size(px(12.5))
            .overflow_hidden()
            .cursor_text()
            .child(if is_empty {
                div()
                    .flex()
                    .items_center()
                    .w_full()
                    .when(is_focused, |d| {
                        d.child(
                            div()
                                .w(px(1.5))
                                .h(px(14.))
                                .bg(Theme::text_primary())
                                .mr(px(1.)),
                        )
                    })
                    .child(
                        div()
                            .text_color(Theme::text_muted())
                            .truncate()
                            .child(self.placeholder.clone()),
                    )
            } else {
                if is_focused && self.select_all {
                    div().flex().items_center().w_full().child(
                        div()
                            .px(px(2.))
                            .rounded(px(3.))
                            .bg(Theme::sky_soft())
                            .text_color(Theme::text_primary())
                            .child(display_text),
                    )
                } else {
                    div()
                        .flex()
                        .items_center()
                        .w_full()
                        .text_color(Theme::text_primary())
                        .child(before_cursor)
                        .when(is_focused, |d| {
                            d.child(div().w(px(1.5)).h(px(14.)).bg(Theme::fox_orange()))
                        })
                        .child(after_cursor)
                }
            })
    }
}
