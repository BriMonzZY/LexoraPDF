use super::*;
use gpui_kit::component::{
    Disableable, IndexPath,
    checkbox::Checkbox,
    input::{Textarea, TextareaState},
    scroll::ScrollableElement,
    searchable_list::SearchableListItem,
    select::{Select, SelectEvent, SelectState},
};
use reader_app::settings::{
    DEFAULT_PROMPT, LANGUAGES, MAX_FONT_SIZE, MIN_FONT_SIZE, Preferences, Profile, Settings,
};

const RED: u32 = 0xb4353d;
const GREEN: u32 = 0x007858;

fn key_placeholder(draft: &Settings, address: &str) -> &'static str {
    if draft.ready() && draft.profile().same_service(address) {
        // A fixed placeholder keeps both the key and its length out of the input.
        "••••••••••••"
    } else {
        "输入服务商提供的 API Key"
    }
}

pub(super) struct Panel {
    store: Preferences,
    pub active: Settings,
    loading: bool,
    open_after_load: Option<bool>,
    load_error: bool,
    form: Option<Form>,
}

#[derive(Clone)]
struct Language {
    code: &'static str,
    name: &'static str,
}

impl SearchableListItem for Language {
    type Value = &'static str;

    fn title(&self) -> SharedString {
        self.name.into()
    }

    fn value(&self) -> &Self::Value {
        &self.code
    }
}

type LanguageSelect = Entity<SelectState<Vec<Language>>>;

struct Form {
    address: Entity<InputState>,
    model: Entity<InputState>,
    key: Entity<InputState>,
    source: LanguageSelect,
    target: LanguageSelect,
    font_size: u16,
    prompt: Entity<TextareaState>,
    remember: bool,
    activate: bool,
    draft: Settings,
    new_key: bool,
    confirming: bool,
    saving: bool,
    test: Option<Task<()>>,
    notice: Option<(String, u32)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Operation {
    Test,
    Forget,
    Save,
    Cancel,
}

impl Panel {
    pub fn new(store: Preferences, w: &mut Window, cx: &mut Context<Reader>) -> Self {
        let reply = store.load();
        cx.spawn_in(w, async move |weak, cx| {
            let loaded = reply.await;
            let _ = weak.update_in(cx, |s, w, cx| {
                s.settings.loading = false;
                s.settings.load_error = loaded.is_err();
                s.settings.active = loaded.unwrap_or_default();
                s.auto_translate = s.settings.active.ready() && s.auto_translate_pref;
                if let Some(activate) = s.settings.open_after_load.take()
                    && (!activate || !s.settings.active.ready())
                {
                    s.open_settings(activate, w, cx);
                }
                cx.notify();
            });
        })
        .detach();
        Self {
            store,
            active: Settings::default(),
            loading: true,
            open_after_load: None,
            load_error: false,
            form: None,
        }
    }

    pub fn visible(&self) -> bool {
        self.form.is_some()
    }
}

impl Form {
    fn busy(&self) -> bool {
        self.saving || self.test.is_some()
    }

    fn edited(&mut self) {
        self.confirming = false;
        self.notice = None;
    }

    fn reset_key_field(&self, w: &mut Window, cx: &mut Context<Reader>) {
        let placeholder = key_placeholder(&self.draft, &self.address.read(cx).value());
        self.key.update(cx, |field, cx| {
            // set_value also clears the input's undo history.
            field.set_value("", w, cx);
            field.set_placeholder(placeholder, w, cx);
        });
    }

    fn candidate(&self, cx: &App) -> Result<Settings, &'static str> {
        self.draft.edit(
            Profile {
                base_url: self.address.read(cx).value().to_string(),
                model: self.model.read(cx).value().to_string(),
                source: self
                    .source
                    .read(cx)
                    .selected_value()
                    .ok_or("请选择源语言。")?
                    .to_string(),
                target: self
                    .target
                    .read(cx)
                    .selected_value()
                    .ok_or("请选择目标语言。")?
                    .to_string(),
                prompt: self.prompt.read(cx).value().to_string(),
            },
            self.font_size,
            self.key.read(cx).value().to_string(),
            self.remember,
        )
    }
}

impl Reader {
    fn language_select(
        selected: &str,
        allow_auto: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> LanguageSelect {
        let items: Vec<_> = LANGUAGES
            .iter()
            .filter(|&&(code, _)| allow_auto || code != "auto")
            .map(|&(code, name)| Language { code, name })
            .collect();
        let index = items
            .iter()
            .position(|item| item.code == selected)
            .map(IndexPath::new);
        let field = cx.new(|cx| SelectState::new(items, index, w, cx));
        cx.subscribe(&field, |s, _, _: &SelectEvent<Vec<Language>>, cx| {
            if let Some(form) = &mut s.settings.form
                && !form.busy()
            {
                form.edited();
                cx.notify();
            }
        })
        .detach();
        field
    }

    pub(super) fn open_settings(&mut self, activate: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.settings.loading {
            self.settings.open_after_load = Some(activate);
            return;
        }
        self.gesture = None;
        self.history.hide();
        self.translate_when_ready = false;
        let draft = self.settings.active.clone();
        let p = draft.profile();
        let address = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(p.base_url.clone())
                .placeholder("https://api.openai.com/v1")
        });
        let model = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(p.model.clone())
                .placeholder("输入服务商提供的模型名称")
        });
        let key = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .placeholder(key_placeholder(&draft, &p.base_url))
        });
        let prompt = cx.new(|cx| {
            TextareaState::new(w, cx)
                .default_value(p.prompt.clone())
                .placeholder("输入翻译指令，或点击「恢复默认」")
        });
        cx.subscribe(&prompt, |s, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(form) = &mut s.settings.form
                && !form.busy()
            {
                form.edited();
                cx.notify();
            }
        })
        .detach();
        for field in [&address, &model, &key] {
            cx.subscribe_in(field, w, |s, input, event: &InputEvent, w, cx| {
                let Some(form) = &mut s.settings.form else {
                    return;
                };
                if form.busy() {
                    return;
                }
                if matches!(event, InputEvent::Change) {
                    form.edited();
                    if input == &form.address {
                        if !form.key.read(cx).value().is_empty() {
                            form.notice =
                                Some(("服务地址已更改，请重新输入 API Key。".into(), RED));
                        }
                        form.reset_key_field(w, cx);
                    }
                    cx.notify();
                }
            })
            .detach();
        }
        let notice = if self.settings.load_error {
            Some(("无法读取本地配置，请检查应用数据目录。".into(), RED))
        } else if draft.remembered() && !draft.ready() {
            Some(("无法解密已保存的密钥，请重新输入或删除。".into(), RED))
        } else {
            None
        };
        if draft.ready() {
            w.focus(&self.focus, cx);
        } else {
            key.update(cx, |field, cx| field.focus(w, cx));
        }
        self.settings.form = Some(Form {
            address,
            model,
            key,
            source: Self::language_select(&p.source, true, w, cx),
            target: Self::language_select(&p.target, false, w, cx),
            font_size: draft.font_size(),
            prompt,
            remember: draft.remembered(),
            activate,
            draft,
            new_key: false,
            confirming: false,
            saving: false,
            test: None,
            notice,
        });
        cx.notify();
    }

    pub(super) fn close_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &self.settings.form {
            if form.saving {
                return;
            }
            form.reset_key_field(w, cx);
        }
        self.settings.form = None;
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn submit_settings(&mut self, op: Operation, w: &mut Window, cx: &mut Context<Self>) {
        if op == Operation::Cancel {
            self.close_settings(w, cx);
            return;
        }
        let Some(form) = &mut self.settings.form else {
            return;
        };
        if form.busy() {
            return;
        }
        w.focus(&self.focus, cx);
        cx.notify();
        let next = if op == Operation::Forget {
            if !form.confirming {
                form.confirming = true;
                form.notice = Some(("再次点击「确认删除」将清除密钥并关闭划词翻译。".into(), RED));
                return;
            }
            self.settings.active.without_key()
        } else {
            match form.candidate(cx) {
                Ok(next) => next,
                Err(error) => {
                    form.notice = Some((error.into(), RED));
                    return;
                }
            }
        };
        if !form.key.read(cx).value().is_empty() {
            form.new_key = true;
        }
        form.confirming = false;
        form.draft = next.clone();
        form.reset_key_field(w, cx);
        if op == Operation::Test {
            let reply = self.commands.translate.test(&next);
            form.notice = Some(("正在测试连接…".into(), BLUE));
            form.test = Some(cx.spawn_in(w, async move |weak, cx| {
                let result = reply.await;
                let _ = weak.update_in(cx, |s, _, cx| {
                    let Some(form) = &mut s.settings.form else {
                        return;
                    };
                    form.test = None;
                    form.notice = Some(match result {
                        Ok(elapsed) => (
                            format!("连接成功，延迟 {} ms。", elapsed.as_millis()),
                            GREEN,
                        ),
                        Err(error) => (error.message().into(), RED),
                    });
                    cx.notify();
                });
            }));
            return;
        }

        form.saving = true;
        form.notice = Some(("正在保存…".into(), BLUE));
        let reply = self.settings.store.save(next.clone());
        cx.spawn_in(w, async move |weak, cx| {
            let saved = reply.await;
            let _ = weak.update_in(cx, |s, w, cx| {
                let Some(form) = &mut s.settings.form else {
                    return;
                };
                form.saving = false;
                match saved {
                    Ok(clean) => {
                        let profile_changed = s.settings.active.profile() != next.profile();
                        let font_changed = s.settings.active.font_size() != next.font_size();
                        if !next.ready() || form.activate {
                            s.auto_translate_pref = true;
                        }
                        s.auto_translate = next.ready() && s.auto_translate_pref;
                        s.settings.active = next;
                        s.settings.load_error = false;
                        if profile_changed || form.new_key || !s.auto_translate {
                            s.dismiss_translation();
                            s.translation.clear();
                        } else if font_changed {
                            s.popup_placement = popup::Placement::default();
                        }
                        s.close_settings(w, cx);
                        if !clean {
                            s.open_settings(false, w, cx);
                            s.settings.form.as_mut().unwrap().notice = Some((
                                "设置已更新，旧密文文件删除失败，请检查 credentials 目录。".into(),
                                RED,
                            ));
                        }
                    }
                    Err(_) => {
                        form.notice = Some((
                            "未能保存，请检查应用数据目录权限或取消记住密钥。".into(),
                            RED,
                        ));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn font_size_row(&self, f: &Form, small: bool, cx: &Context<Self>) -> Div {
        let height = if small { 24. } else { 30. };
        let step = |id: &'static str, label: &'static str, glyph: &'static str, target: u16| {
            let enabled = !f.busy() && target != f.font_size;
            row()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .justify_center()
                .size(p(height))
                .rounded(p(6.))
                .border_1()
                .border_color(rgb(LINE))
                .text_color(rgb(INK))
                .child(icon(glyph, 14.))
                .when(!enabled, |d| d.opacity(0.48))
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(rgb(0xe8f3ff)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(f) = &mut s.settings.form {
                                f.font_size = target;
                                f.edited();
                                cx.notify();
                            }
                        }))
                })
                .test_support()
        };
        let dec = f.font_size.saturating_sub(1).max(MIN_FONT_SIZE);
        let inc = f.font_size.saturating_add(1).min(MAX_FONT_SIZE);
        let value = format!("{} px", f.font_size);
        let controls = row()
            .gap(p(4.))
            .child(step("font-size-dec", "减小译文字号", "minus", dec))
            .child(
                row()
                    .id("font-size-value")
                    .role(Role::Label)
                    .aria_label(value.clone())
                    .aria_value(value.clone())
                    .justify_center()
                    .w(p(50.))
                    .h(p(height))
                    .text_size(p(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(INK))
                    .child(value)
                    .test_support(),
            )
            .child(step("font-size-inc", "增大译文字号", "plus", inc));
        line("译文字号", controls)
    }

    fn prompt_editor(&self, f: &Form, small: bool, cx: &Context<Self>) -> Div {
        let reset = row()
            .id("reset-prompt")
            .role(Role::Button)
            .aria_label("恢复默认提示词")
            .h(p(if small { 22. } else { 24. }))
            .px(p(6.))
            .rounded(p(5.))
            .text_color(rgb(BLUE))
            .text_size(p(13.))
            .child("恢复默认")
            .when(f.busy(), |d| d.opacity(0.5))
            .when(!f.busy(), |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(rgb(0xe8f3ff)))
                    .on_click(cx.listener(|s, _, w, cx| {
                        if let Some(form) = &s.settings.form {
                            form.prompt.update(cx, |field, cx| {
                                field.replace_all(DEFAULT_PROMPT, w, cx);
                                field.focus(w, cx);
                            });
                        }
                    }))
            })
            .test_support();
        column()
            .flex_shrink_0()
            .gap(p(if small { 2. } else { 4. }))
            .child(
                row()
                    .text_color(rgb(MUTED))
                    .justify_between()
                    .child("系统提示词")
                    .child(reset),
            )
            .child(
                Textarea::new(&f.prompt)
                    .accessibility_id("system-prompt")
                    .aria_label("系统提示词")
                    .disabled(f.busy())
                    .w_full()
                    .when(small, |field| field.small())
                    .h(p(if small { 54. } else { 112. })),
            )
    }

    pub(super) fn settings_panel(&self, height: f64, cx: &Context<Self>) -> Option<Div> {
        let f = self.settings.form.as_ref()?;
        let compact = height < 720.;
        let small = height < 530.;
        let action = |id: &'static str, label: &'static str, op: Operation| {
            let enabled = !f.busy() || (op == Operation::Cancel && !f.saving);
            row()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .justify_center()
                .h(p(33.))
                .px(p(15.))
                .rounded(p(6.))
                .border_1()
                .border_color(rgb(LINE))
                .bg(rgb(0xffffff))
                .text_size(p(13.))
                .child(label)
                .when(op == Operation::Save, |d| {
                    d.bg(rgb(BLUE))
                        .border_color(rgb(BLUE))
                        .text_color(rgb(0xffffff))
                })
                .when(op == Operation::Forget, |d| {
                    d.text_color(rgb(RED)).border_0().px(p(6.))
                })
                .when(!enabled, |d| d.opacity(0.5))
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(move |s| {
                            s.bg(rgb(if op == Operation::Save {
                                0x075ab2
                            } else {
                                0xe8f3ff
                            }))
                        })
                        .on_click(cx.listener(move |s, _, w, cx| s.submit_settings(op, w, cx)))
                })
                .test_support()
        };
        let state = if !f.key.read(cx).value().is_empty() {
            "已输入 · 待提交"
        } else if f.draft.ready() {
            if !f.draft.profile().same_service(&f.address.read(cx).value()) {
                "新地址需要密钥"
            } else if f.new_key {
                "已输入 · 待保存"
            } else if self.settings.active.remembered() {
                "已配置"
            } else {
                "已配置 · 会话内"
            }
        } else {
            "未配置密钥"
        };
        let header = row()
            .flex_shrink_0()
            .px(p(24.))
            .gap(p(10.))
            .h(p(if small {
                38.
            } else if compact {
                40.
            } else {
                60.
            }))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(icon("languages", 21.).text_color(rgb(BLUE)))
            .child(
                div()
                    .text_size(p(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("翻译设置"),
            );
        let input = |id: &'static str, label: &'static str, field: &Entity<InputState>| {
            line(
                label,
                div().flex_1().min_w_0().child(
                    Input::new(field)
                        .id(id)
                        .aria_label(label)
                        .when(small, |field| field.small())
                        .disabled(f.busy())
                        .w_full(),
                ),
            )
        };
        let language = |id: &'static str, label: &'static str, field: &LanguageSelect| {
            line(
                label,
                div().flex_1().min_w_0().child(
                    Select::new(field)
                        .id(id)
                        .accessibility_label(label)
                        .when(small, |field| field.small())
                        .disabled(f.busy()),
                ),
            )
            .flex_1()
        };
        let body = column()
            .flex_shrink_0()
            .px(p(24.))
            .py(p(if small {
                4.
            } else if compact {
                5.
            } else {
                20.
            }))
            .gap(p(if small {
                3.
            } else if compact {
                4.
            } else {
                13.
            }))
            .child(input("base-url", "服务地址", &f.address))
            .child(input("model", "模型名称", &f.model))
            .child(input("api-key", "API Key", &f.key))
            .child(
                row()
                    .pl(p(86.))
                    .h(p(if small { 22. } else { 24. }))
                    .gap(p(8.))
                    .child(
                        Checkbox::new("remember-key")
                            .small()
                            .label("记住密钥")
                            .checked(f.remember)
                            .disabled(f.busy())
                            .on_change(cx.listener(|s, checked, _, cx| {
                                if let Some(f) = &mut s.settings.form {
                                    f.remember = *checked;
                                    f.edited();
                                    cx.notify();
                                }
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("key-status")
                            .role(Role::Label)
                            .aria_label(state)
                            .aria_value(state)
                            .text_size(p(12.))
                            .text_color(rgb(MUTED))
                            .child(state)
                            .test_support(),
                    )
                    .when(
                        self.settings.active.ready() || self.settings.active.remembered(),
                        |d| {
                            d.child(action(
                                "forget-key",
                                if f.confirming {
                                    "确认删除"
                                } else {
                                    "删除密钥"
                                },
                                Operation::Forget,
                            ))
                        },
                    ),
            )
            .when(!compact, |d| {
                d.child(div().my(p(3.)).h(p(1.)).bg(rgb(LINE)))
            })
            .child(
                row()
                    .flex_shrink_0()
                    .gap(p(24.))
                    .child(language("source-language", "源语言", &f.source))
                    .child(language("target-language", "目标语言", &f.target)),
            )
            .child(self.font_size_row(f, small, cx))
            .child(self.prompt_editor(f, small, cx));
        let notice = f.notice.clone().map(|(message, color)| {
            div()
                .id("settings-notice")
                .role(Role::Label)
                .aria_label(message.clone())
                .aria_value(message.clone())
                .text_size(p(13.))
                .line_height(p(18.))
                .text_color(rgb(color))
                .child(message)
                .test_support()
        });
        let footer = row()
            .px(p(24.))
            .h(p(if small {
                44.
            } else if compact {
                46.
            } else {
                62.
            }))
            .gap(p(9.))
            .border_t_1()
            .border_color(rgb(LINE))
            .flex_shrink_0()
            .bg(rgb(PAPER))
            .child(action("test-connection", "测试连接", Operation::Test))
            .child(div().flex_1().min_w_0().children(notice))
            .child(action("cancel-settings", "取消", Operation::Cancel))
            .child(action(
                "save-settings",
                if f.activate || (!self.settings.active.ready() && self.auto_translate_pref) {
                    "保存并开启"
                } else {
                    "保存"
                },
                Operation::Save,
            ));
        Some(
            div()
                .absolute()
                .inset_0()
                .top(p(TITLE_BAR_HEIGHT))
                .px(p(12.))
                .py(p(if compact { 5. } else { 12. }))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .bg(rgba(0x142e4b58))
                .child(
                    column()
                        .id("settings-panel")
                        .role(Role::Dialog)
                        .aria_label("翻译设置")
                        .w_full()
                        .max_w(p(596.))
                        .max_h_full()
                        .rounded(p(12.))
                        .overflow_hidden()
                        .shadow_lg()
                        .bg(rgb(0xffffff))
                        .child(header)
                        .child(div().min_h_0().child(body).overflow_y_scrollbar())
                        .child(footer)
                        .test_support(),
                ),
        )
    }
}

fn line(label: &'static str, content: impl IntoElement) -> Div {
    row()
        .flex_shrink_0()
        .child(div().w(p(86.)).text_color(rgb(MUTED)).child(label))
        .child(content)
}
