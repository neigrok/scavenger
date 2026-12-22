use serde_json::Value;
use shopper_actions::sessions::journal::joined_text;
use shopper_domain::entry::Entry;

// the words said in an entry, blank for one of calls, thinking or tools' answers alone
pub fn entry_words(entry: &Entry) -> String {
    let blocks = serde_json::from_str::<Vec<Value>>(entry.blocks()).unwrap_or_default();

    joined_text(&blocks)
}
