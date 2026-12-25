use llm::conversation::Message;
use shopper_actions::agent::Said;
use shopper_actions::sessions::journal::recorded;

// what the chat agent's answer breaks in the harness's own rules, and why, from the answer and all it was made from
pub fn chat_answer(said: &Said, messages: &[Message]) -> Option<String> {
    let heard = messages.iter().filter_map(|message| recorded(message).ok());
    let heard = heard.map(|(_, _, blocks)| blocks).collect::<Vec<_>>().join("\n");

    chat_words(said.words()).or_else(|| made_up_link(said.words(), &heard))
}

// an address the agent gives that stands nowhere but in its own words. What it heard holds those words too
fn made_up_link(words: &str, heard: &str) -> Option<String> {
    let addresses =
        words.split_whitespace().filter_map(|word| word.find("http").map(|at| &word[at..]));
    let made_up = addresses
        .map(|address| address.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '»']))
        .find(|address| heard.matches(address).count() <= words.matches(address).count())?;

    Some(format!(
        "you link to {made_up}, which none of what you read has. Take each address as it was given to you, or leave the \
         link out, and write the message again."
    ))
}

fn chat_words(words: &str) -> Option<String> {
    // Telegram takes 4,096, and the coordinator's mark is among them
    const MOST_LETTERS: usize = 4000;
    const PLAIN: &str = "Write as a person does in a messenger, in plain sentences with no formatting. Write the message \
                         again.";

    for line in words.lines().map(str::trim) {
        let is_heading =
            line.starts_with('#') && line.trim_start_matches('#').starts_with(char::is_whitespace);
        let is_point =
            ["- ", "– ", "— ", "* ", "+ ", "• ", "> "].iter().any(|point| line.starts_with(point));
        let is_numbered = line.split_once(['.', ')']).is_some_and(|(number, item)| {
            matches!(number.len(), 1 | 2)
                && number.chars().all(|digit| digit.is_ascii_digit())
                && item.starts_with(' ')
        });
        let formatted = match line {
            _ if is_heading => "a heading",
            _ if is_point || is_numbered => "a list or a quote",
            line if line.contains("**") => "bold",
            line if line.contains('`') => "code",
            line if line.contains("](") => "a link in brackets",
            line if line.matches('|').count() > 1 => "a table",
            _ => continue,
        };

        return Some(format!("\"{line}\" has {formatted}. {PLAIN}"));
    }

    let letters = words.encode_utf16().count();
    if letters > MOST_LETTERS {
        return Some(format!(
            "the message is {letters} characters long, and one can hold {MOST_LETTERS}. Write it again, shorter."
        ));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_sentences_pass_and_formatting_or_a_message_too_long_is_sent_back() {
        let plain = "I'd take the Han, it's 180,000 AED - and it goes 500 km.\n\nhttps://shop.test/han_a__1";
        let formatted = [
            "It is **great**.",
            "Two of them:\n- a Han",
            "1. The Han",
            "# New cars",
            "Han | 180,000 | new",
            "See [the ad](https://shop.test/han)",
        ];

        let sent_back = formatted.map(|words| chat_words(words).unwrap());

        assert_eq!(chat_words(plain), None);
        assert_eq!(
            sent_back.map(|why| why.split(". Write as").next().unwrap().to_owned()),
            [
                "\"It is **great**.\" has bold",
                "\"- a Han\" has a list or a quote",
                "\"1. The Han\" has a list or a quote",
                "\"# New cars\" has a heading",
                "\"Han | 180,000 | new\" has a table",
                "\"See [the ad](https://shop.test/han)\" has a link in brackets",
            ]
        );
        assert!(chat_words(&"a".repeat(4001)).unwrap().starts_with("the message is 4001"));
    }

    #[test]
    fn a_link_to_an_address_that_nothing_read_has_is_sent_back() {
        let words = "Take https://shop.test/1, or this one (https://shop.test/2).";
        let read = "#1 Alpha, https://shop.test/1\n#2 Beta, https://shop.test/2\n";
        let half_read = "#1 Alpha, https://shop.test/1\n";

        assert_eq!(made_up_link(words, &format!("{read}{words}")), None);
        assert!(
            made_up_link(words, &format!("{half_read}{words}"))
                .unwrap()
                .starts_with("you link to https://shop.test/2, which none of what you read has.")
        );
    }
}
