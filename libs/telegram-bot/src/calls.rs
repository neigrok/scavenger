use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::ids::{ChatId, MessageId, PressId, UpdateId};
use crate::messages::{Action, Button, Buttons, Markup, Photo, Text, Upload};
use crate::pages::{Block, Page, Span, Task};
use crate::updates::READ;

// Telegram shows up to ten photos as one album
const ALBUM: usize = 10;

// one call to the Bot API, as Telegram reads it: its method, its parameters, and the files it uploads,
// each under the name a parameter refers to it by
#[derive(Debug, PartialEq)]
pub(crate) struct Call {
    method: &'static str,
    parameters: Map<String, Value>,
    uploads: Vec<(String, Upload)>,
    // how long Telegram may hold the call before it answers
    wait: Duration,
}

impl Call {
    // asking for the updates after the last one taken confirms that one and every one before it
    pub fn get_updates(after: Option<UpdateId>, wait: Duration) -> Self {
        let offset = after.map_or(0, |last| last.value() + 1);

        let call = Self::new(
            "getUpdates",
            json!({"offset": offset, "timeout": wait.as_secs(), "allowed_updates": READ}),
        );

        Self { wait, ..call }
    }

    // the newest update only, which confirms every one before it
    pub fn get_newest_update() -> Self {
        Self::new(
            "getUpdates",
            json!({"offset": -1, "timeout": 0, "allowed_updates": READ}),
        )
    }

    pub fn send_message(chat: ChatId, text: &Text) -> Self {
        let parameters = json!({
            "chat_id": chat.value(),
            "text": text.text(),
            "link_preview_options": {"is_disabled": true},
        });

        Self::new("sendMessage", parameters).with_markup(text.markup())
    }

    pub fn send_message_reply(chat: ChatId, text: &Text, reply_to: MessageId) -> Self {
        let call = Self::send_message(chat, text);
        let mut parameters = call.parameters;
        parameters.insert(
            "reply_parameters".to_owned(),
            json!({"message_id": reply_to.value()}),
        );
        Self { parameters, ..call }
    }

    pub fn send_photo(chat: ChatId, photo: &Photo) -> Self {
        let parameters = json!({"chat_id": chat.value(), "caption": photo.caption()});

        Self::new("sendPhoto", parameters)
            .with_markup(photo.markup())
            .with_upload("photo", photo.file())
    }

    // every photo, in as few albums as Telegram allows and as even as they can be; a lone photo as itself
    pub fn send_photos(chat: ChatId, photos: &[Upload]) -> Vec<Self> {
        if let [photo] = photos {
            return vec![Self::send_photo(chat, &Photo::new(photo.clone(), ""))];
        }

        let albums = photos.len().div_ceil(ALBUM);
        let mut calls = Vec::new();
        let mut rest = photos;

        for albums_left in (1..=albums).rev() {
            let (album, after) = rest.split_at(rest.len().div_ceil(albums_left));

            calls.push(Self::send_media_group(chat, album));
            rest = after;
        }

        calls
    }

    // two to ten photos, shown together
    fn send_media_group(chat: ChatId, photos: &[Upload]) -> Self {
        let names = (1..=photos.len()).map(|number| format!("photo-{number}")).collect::<Vec<_>>();
        let media = names
            .iter()
            .map(|name| json!({"type": "photo", "media": format!("attach://{name}")}))
            .collect::<Vec<_>>();

        let call = Self::new(
            "sendMediaGroup",
            json!({"chat_id": chat.value(), "media": media}),
        );

        names.iter().zip(photos).fold(call, |call, (name, photo)| call.with_upload(name, photo))
    }

    pub fn send_rich_message(chat: ChatId, page: &Page) -> Self {
        Self::new("sendRichMessage", json!({"chat_id": chat.value()})).with_page(page)
    }

    // it comes without a sound, as nothing that can wait should wake anyone
    pub fn send_rich_message_reply(chat: ChatId, page: &Page, reply_to: MessageId) -> Self {
        let call = Self::send_rich_message(chat, page);
        let mut parameters = call.parameters;
        parameters.insert(
            "reply_parameters".to_owned(),
            json!({"message_id": reply_to.value()}),
        );
        Self { parameters, ..call }
    }

    pub fn send_silent_rich_message(chat: ChatId, page: &Page) -> Self {
        let parameters = json!({"chat_id": chat.value(), "disable_notification": true});

        Self::new("sendRichMessage", parameters).with_page(page)
    }

    pub fn edit_message_text(chat: ChatId, message: MessageId, page: &Page) -> Self {
        let parameters = json!({"chat_id": chat.value(), "message_id": message.value()});

        Self::new("editMessageText", parameters).with_page(page)
    }

    pub fn set_message_reaction(chat: ChatId, message: MessageId, emoji: &str) -> Self {
        let parameters = json!({
            "chat_id": chat.value(),
            "message_id": message.value(),
            "reaction": [{"type": "emoji", "emoji": emoji}],
        });

        Self::new("setMessageReaction", parameters)
    }

    pub fn edit_message_reply_markup(chat: ChatId, message: MessageId, buttons: &Buttons) -> Self {
        let parameters = json!({
            "chat_id": chat.value(),
            "message_id": message.value(),
            "reply_markup": buttons.json(),
        });

        Self::new("editMessageReplyMarkup", parameters)
    }

    // a notice shows over the chat for a moment; without one the press only stops waiting
    pub fn answer_callback_query(press: &PressId, notice: Option<&str>) -> Self {
        let parameters = match notice {
            Some(notice) => json!({"callback_query_id": press.as_str(), "text": notice}),
            None => json!({"callback_query_id": press.as_str()}),
        };

        Self::new("answerCallbackQuery", parameters)
    }

    pub fn delete_message(chat: ChatId, message: MessageId) -> Self {
        Self::new(
            "deleteMessage",
            json!({"chat_id": chat.value(), "message_id": message.value()}),
        )
    }

    pub fn leave_chat(chat: ChatId) -> Self {
        Self::new("leaveChat", json!({"chat_id": chat.value()}))
    }

    pub fn method(&self) -> &'static str {
        self.method
    }

    pub fn parameters(&self) -> &Map<String, Value> {
        &self.parameters
    }

    pub fn uploads(&self) -> &[(String, Upload)] {
        &self.uploads
    }

    pub fn wait(&self) -> Duration {
        self.wait
    }

    // a call that uploads goes as a form, which carries text only: a parameter's JSON is written as its text
    pub fn form_fields(&self) -> Vec<(String, String)> {
        self.parameters
            .iter()
            .map(|(name, value)| match value {
                Value::String(text) => (name.clone(), text.clone()),
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::Array(_)
                | Value::Object(_) => (name.clone(), value.to_string()),
            })
            .collect()
    }

    fn new(method: &'static str, parameters: Value) -> Self {
        let parameters = match parameters {
            Value::Object(parameters) => parameters,
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_) => {
                unreachable!("a call's parameters are written as an object")
            }
        };

        Self {
            method,
            parameters,
            uploads: Vec::new(),
            wait: Duration::ZERO,
        }
    }

    // Telegram refuses a markup of null: a message with none leaves it out
    fn with_markup(self, markup: &Markup) -> Self {
        let Some(markup) = markup.json() else {
            return self;
        };

        let mut parameters = self.parameters;
        parameters.insert("reply_markup".to_owned(), markup);

        Self { parameters, ..self }
    }

    fn with_page(self, page: &Page) -> Self {
        let mut call = self;
        let blocks = page.blocks().iter().map(|block| call.written(block)).collect::<Vec<_>>();
        call.parameters.insert("rich_message".to_owned(), json!({"blocks": blocks}));

        call
    }

    // a photo goes beside the call, and its block names it
    fn written(&mut self, block: &Block) -> Value {
        match block {
            Block::Heading(text) => json!({"type": "heading", "text": text, "size": 3}),
            Block::Paragraph(spans) => {
                let spans = spans.iter().map(Span::json).collect::<Vec<_>>();

                json!({"type": "paragraph", "text": spans})
            }
            Block::Footer(text) => json!({"type": "footer", "text": text}),
            Block::Checklist(checklist) => {
                let items = checklist.tasks().iter().map(Task::json).collect::<Vec<_>>();

                json!({"type": "list", "items": items})
            }
            Block::List(points) => {
                let items = points.iter().map(|spans| {
                    let spans = spans.iter().map(Span::json).collect::<Vec<_>>();

                    json!({"blocks": [{"type": "paragraph", "text": spans}]})
                });

                json!({"type": "list", "items": items.collect::<Vec<_>>()})
            }
            Block::Photo(photo) => {
                let name = format!("photo-{}", self.uploads.len() + 1);
                let media = format!("attach://{name}");
                self.uploads.push((name, photo.clone()));

                json!({"type": "photo", "photo": {"type": "photo", "media": media}})
            }
            Block::Buttons(buttons) => {
                let buttons = buttons.iter().map(Button::json).collect::<Vec<_>>();

                json!({"type": "buttons", "buttons": buttons})
            }
            Block::Fold { summary, blocks } => {
                let blocks = blocks.iter().map(|block| self.written(block)).collect::<Vec<_>>();

                json!({"type": "details", "summary": summary, "blocks": blocks})
            }
            Block::Divider => json!({"type": "divider"}),
        }
    }

    fn with_upload(self, name: &str, file: &Upload) -> Self {
        let mut uploads = self.uploads;
        uploads.push((name.to_owned(), file.clone()));

        Self { uploads, ..self }
    }
}

impl Markup {
    fn json(&self) -> Option<Value> {
        match self {
            Markup::None => None,
            Markup::Buttons(buttons) => Some(buttons.json()),
            Markup::ForceReply => Some(json!({"force_reply": true})),
        }
    }
}

impl Buttons {
    fn json(&self) -> Value {
        let rows = self
            .rows()
            .iter()
            .map(|row| row.iter().map(Button::json).collect::<Vec<_>>())
            .collect::<Vec<_>>();

        json!({"inline_keyboard": rows})
    }
}

impl Button {
    fn json(&self) -> Value {
        match self.action() {
            Action::Open { url } => json!({"text": self.text(), "url": url}),
            Action::Press { data } => json!({"text": self.text(), "callback_data": data}),
        }
    }
}

impl Span {
    fn json(&self) -> Value {
        match self {
            Span::Plain(text) => json!(text),
            Span::Bold(text) => json!({"type": "bold", "text": text}),
            Span::Italic(text) => json!({"type": "italic", "text": text}),
            Span::Link { text, url } => json!({"type": "url", "text": text, "url": url}),
        }
    }
}

// Telegram takes a box that is left out for none, and refuses one that is false
impl Task {
    fn json(&self) -> Value {
        let blocks = json!([{"type": "paragraph", "text": self.text()}]);

        match self.is_done() {
            true => json!({"blocks": blocks, "has_checkbox": true, "is_checked": true}),
            false => json!({"blocks": blocks, "has_checkbox": true}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::Button;
    use crate::pages::Checklist;

    fn whole(call: &Call) -> (&'static str, Value, Vec<&str>) {
        let uploads = call.uploads().iter().map(|(name, _)| name.as_str()).collect();

        (
            call.method(),
            Value::Object(call.parameters().clone()),
            uploads,
        )
    }

    #[test]
    fn a_text_carries_buttons_to_open_and_to_press_or_asks_for_a_reply_or_is_words_alone() {
        let card_buttons = Buttons::new().with_row(vec![
            Button::open("Open", "https://example.com/listing/7"),
            Button::press("✅", "fits:7"),
            Button::press("❌", "misses:7"),
        ]);
        let chat = ChatId::new(100);

        let calls = [
            Call::send_message(
                chat,
                &Text::new("Big sofa, 900 AED").with_buttons(card_buttons),
            ),
            Call::send_message(chat, &Text::new("qr or phone?").forcing_reply()),
            Call::send_message(chat, &Text::new("The counterparty started.")),
        ];

        let written = calls.iter().map(whole).collect::<Vec<_>>();

        let no_preview = json!({"is_disabled": true});
        assert_eq!(
            written,
            [
                (
                    "sendMessage",
                    json!({
                        "chat_id": 100,
                        "text": "Big sofa, 900 AED",
                        "link_preview_options": no_preview,
                        "reply_markup": {"inline_keyboard": [[
                            {"text": "Open", "url": "https://example.com/listing/7"},
                            {"text": "✅", "callback_data": "fits:7"},
                            {"text": "❌", "callback_data": "misses:7"},
                        ]]},
                    }),
                    vec![]
                ),
                (
                    "sendMessage",
                    json!({
                        "chat_id": 100,
                        "text": "qr or phone?",
                        "link_preview_options": no_preview,
                        "reply_markup": {"force_reply": true},
                    }),
                    vec![]
                ),
                (
                    "sendMessage",
                    json!({
                        "chat_id": 100,
                        "text": "The counterparty started.",
                        "link_preview_options": no_preview,
                    }),
                    vec![]
                ),
            ]
        );
    }

    #[test]
    fn a_photo_uploads_its_file_under_its_caption_and_buttons() {
        let file = Upload::new("photo-1.jpg", "image/jpeg", vec![1, 2, 3]);
        let photo = Photo::new(file, "Big sofa, 900 AED")
            .with_buttons(Buttons::new().with_row(vec![Button::press("✅", "fits:7")]));

        let call = Call::send_photo(ChatId::new(100), &photo);

        assert_eq!(
            whole(&call),
            (
                "sendPhoto",
                json!({
                    "chat_id": 100,
                    "caption": "Big sofa, 900 AED",
                    "reply_markup": {"inline_keyboard": [[{"text": "✅", "callback_data": "fits:7"}]]},
                }),
                vec!["photo"]
            )
        );
        assert_eq!(
            call.form_fields(),
            [
                ("chat_id".to_owned(), "100".to_owned()),
                ("caption".to_owned(), "Big sofa, 900 AED".to_owned()),
                (
                    "reply_markup".to_owned(),
                    r#"{"inline_keyboard":[[{"text":"✅","callback_data":"fits:7"}]]}"#.to_owned()
                ),
            ]
        );
    }

    #[test]
    fn a_page_names_each_of_its_photos_wherever_it_stands_and_is_edited_or_sent_silent_as_it_was_sent()
     {
        let chat = ChatId::new(100);
        let photo = Upload::new("photo.jpg", "image/jpeg", vec![1]);
        let checklist = Checklist::new(vec![
            Task::new("Big shop: 4 found", true),
            Task::new("Small shop", false),
        ])
        .unwrap();
        let page = Page::new()
            .with_block(Block::Heading("Grey sofa".to_owned()))
            .with_block(Block::Checklist(checklist))
            .with_block(Block::List(vec![vec![Span::Bold("Soft".to_owned())]]))
            .with_block(Block::Photo(photo.clone()))
            .with_block(Block::Paragraph(vec![
                Span::Bold("900 AED".to_owned()),
                Span::Plain(" in Dubai, ".to_owned()),
                Span::Italic("as the seller says".to_owned()),
                Span::Link {
                    text: "a test".to_owned(),
                    url: "https://example.com/tests/1".to_owned(),
                },
            ]))
            .with_block(Block::Buttons(vec![
                Button::open("Open", "https://example.com/listing/7"),
                Button::press("✅", "fits:7"),
            ]))
            .with_block(Block::Fold {
                summary: "The others".to_owned(),
                blocks: vec![Block::Photo(photo), Block::plain("Too dear")],
            })
            .with_block(Block::Divider)
            .with_block(Block::Footer("2 places".to_owned()));
        let stopped = Page::new().with_block(Block::plain("Stopped"));

        let calls = [
            Call::send_rich_message(chat, &page),
            Call::edit_message_text(chat, MessageId::new(9), &stopped),
            Call::send_silent_rich_message(chat, &stopped),
            Call::set_message_reaction(chat, MessageId::new(8), "👀"),
        ];

        let written = calls.iter().map(whole).collect::<Vec<_>>();
        let done = json!([{"type": "paragraph", "text": "Big shop: 4 found"}]);
        let underway = json!([{"type": "paragraph", "text": "Small shop"}]);
        assert_eq!(
            written,
            [
                (
                    "sendRichMessage",
                    json!({"chat_id": 100, "rich_message": {"blocks": [
                        {"type": "heading", "text": "Grey sofa", "size": 3},
                        {"type": "list", "items": [
                            {"blocks": done, "has_checkbox": true, "is_checked": true},
                            {"blocks": underway, "has_checkbox": true},
                        ]},
                        {"type": "list", "items": [
                            {"blocks": [{"type": "paragraph", "text": [{"type": "bold", "text": "Soft"}]}]},
                        ]},
                        {"type": "photo", "photo": {"type": "photo", "media": "attach://photo-1"}},
                        {"type": "paragraph", "text": [
                            {"type": "bold", "text": "900 AED"},
                            " in Dubai, ",
                            {"type": "italic", "text": "as the seller says"},
                            {"type": "url", "text": "a test", "url": "https://example.com/tests/1"},
                        ]},
                        {"type": "buttons", "buttons": [
                            {"text": "Open", "url": "https://example.com/listing/7"},
                            {"text": "✅", "callback_data": "fits:7"},
                        ]},
                        {"type": "details", "summary": "The others", "blocks": [
                            {"type": "photo", "photo": {"type": "photo", "media": "attach://photo-2"}},
                            {"type": "paragraph", "text": ["Too dear"]},
                        ]},
                        {"type": "divider"},
                        {"type": "footer", "text": "2 places"},
                    ]}}),
                    vec!["photo-1", "photo-2"]
                ),
                (
                    "editMessageText",
                    json!({"chat_id": 100, "message_id": 9, "rich_message": {"blocks": [
                        {"type": "paragraph", "text": ["Stopped"]},
                    ]}}),
                    vec![]
                ),
                (
                    "sendRichMessage",
                    json!({"chat_id": 100, "disable_notification": true, "rich_message": {"blocks": [
                        {"type": "paragraph", "text": ["Stopped"]},
                    ]}}),
                    vec![]
                ),
                (
                    "setMessageReaction",
                    json!({
                        "chat_id": 100,
                        "message_id": 8,
                        "reaction": [{"type": "emoji", "emoji": "👀"}],
                    }),
                    vec![]
                ),
            ]
        );
    }

    #[test]
    fn an_album_attaches_each_photo_by_its_own_name() {
        let photos = [
            Upload::new("photo-1.jpg", "image/jpeg", vec![1]),
            Upload::new("photo-2.png", "image/png", vec![2]),
        ];

        let calls = Call::send_photos(ChatId::new(100), &photos);

        let written = calls.iter().map(whole).collect::<Vec<_>>();

        assert_eq!(
            written,
            [(
                "sendMediaGroup",
                json!({
                    "chat_id": 100,
                    "media": [
                        {"type": "photo", "media": "attach://photo-1"},
                        {"type": "photo", "media": "attach://photo-2"},
                    ],
                }),
                vec!["photo-1", "photo-2"]
            )]
        );
    }

    #[test]
    fn photos_past_an_album_split_evenly_and_a_lone_one_goes_as_itself() {
        let photo = Upload::new("photo.jpg", "image/jpeg", vec![1]);
        let chat = ChatId::new(100);

        let eleven = Call::send_photos(chat, &vec![photo.clone(); 11]);
        let one = Call::send_photos(chat, &[photo]);

        let shapes = [eleven, one].map(|calls| {
            calls.iter().map(|call| (call.method(), call.uploads().len())).collect::<Vec<_>>()
        });

        assert_eq!(
            shapes,
            [
                vec![("sendMediaGroup", 6), ("sendMediaGroup", 5)],
                vec![("sendPhoto", 1)]
            ]
        );
    }

    #[test]
    fn a_press_is_answered_and_its_buttons_give_way() {
        let chat = ChatId::new(100);
        let marked = Buttons::new().with_row(vec![Button::press("✅ Fits", "noop")]);

        let calls = [
            Call::answer_callback_query(&PressId::new("press-1"), Some("Noted")),
            Call::answer_callback_query(&PressId::new("press-2"), None),
            Call::edit_message_reply_markup(chat, MessageId::new(9), &marked),
            Call::edit_message_reply_markup(chat, MessageId::new(9), &Buttons::new()),
            Call::delete_message(chat, MessageId::new(9)),
            Call::leave_chat(ChatId::new(-200)),
        ];

        let written = calls.iter().map(whole).collect::<Vec<_>>();

        assert_eq!(
            written,
            [
                (
                    "answerCallbackQuery",
                    json!({"callback_query_id": "press-1", "text": "Noted"}),
                    vec![]
                ),
                (
                    "answerCallbackQuery",
                    json!({"callback_query_id": "press-2"}),
                    vec![]
                ),
                (
                    "editMessageReplyMarkup",
                    json!({
                        "chat_id": 100,
                        "message_id": 9,
                        "reply_markup": {"inline_keyboard": [[{"text": "✅ Fits", "callback_data": "noop"}]]},
                    }),
                    vec![]
                ),
                (
                    "editMessageReplyMarkup",
                    json!({"chat_id": 100, "message_id": 9, "reply_markup": {"inline_keyboard": []}}),
                    vec![]
                ),
                (
                    "deleteMessage",
                    json!({"chat_id": 100, "message_id": 9}),
                    vec![]
                ),
                ("leaveChat", json!({"chat_id": -200}), vec![]),
            ]
        );
    }

    #[test]
    fn updates_are_asked_for_after_the_last_one_taken() {
        let calls = [
            Call::get_updates(None, Duration::from_secs(30)),
            Call::get_updates(Some(UpdateId::new(41)), Duration::from_secs(30)),
            Call::get_newest_update(),
        ];

        let asked = calls.iter().map(|call| (whole(call).1, call.wait())).collect::<Vec<_>>();

        let read = json!(["message", "callback_query", "my_chat_member"]);
        assert_eq!(
            asked,
            [
                (
                    json!({"offset": 0, "timeout": 30, "allowed_updates": read}),
                    Duration::from_secs(30)
                ),
                (
                    json!({"offset": 42, "timeout": 30, "allowed_updates": read}),
                    Duration::from_secs(30)
                ),
                (
                    json!({"offset": -1, "timeout": 0, "allowed_updates": read}),
                    Duration::ZERO
                ),
            ]
        );
    }
}
