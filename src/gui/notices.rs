use dioxus::prelude::*;

/// Something that the user is told about, until it is dismissed.
struct Notice {
    id: u64,
    text: String,
}

/// The notices that haven't been dismissed, oldest first. Cheap to copy.
#[derive(Clone, Copy)]
pub(super) struct NoticeList {
    notices: Signal<Vec<Notice>>,
    next_id: CopyValue<u64>,
}

impl Default for NoticeList {
    fn default() -> Self {
        NoticeList { notices: Signal::new(Vec::new()), next_id: CopyValue::new(0) }
    }
}

impl NoticeList {
    pub(super) fn push(&mut self, text: String) {
        let id = *self.next_id.read();
        *self.next_id.write() += 1;
        self.notices.write().push(Notice { id, text });
    }

    fn dismiss(&mut self, id: u64) {
        self.notices.write().retain(|notice| notice.id != id);
    }

    fn clear(&mut self) {
        self.notices.write().clear();
    }
}

#[component]
pub(super) fn Notices() -> Element {
    let mut list = use_context::<NoticeList>();
    let notices = list.notices.read();
    if notices.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "notices",
            if notices.len() > 1 {
                button { class: "dismiss-all", onclick: move |_| list.clear(), "Dismiss all" }
            }
            for notice in notices.iter() {
                div { key: "{notice.id}", class: "notice",
                    span { "{notice.text}" }
                    button {
                        title: "Dismiss",
                        onclick: {
                            let id = notice.id;
                            move |_| list.dismiss(id)
                        },
                        "×"
                    }
                }
            }
        }
    }
}
