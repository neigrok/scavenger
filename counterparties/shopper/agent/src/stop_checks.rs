use llm::conversation::Message;
use shopper_actions::agent::Said;
use shopper_actions::sessions::journal::recorded;

// what the chat agent's answer breaks in the harness's own rules, and why, from the answer and all it was made from
pub fn chat_answer(said: &Said, messages: &[Message]) -> Option<String> {
    let heard = messages.iter().filter_map(|message| recorded(message).ok());
    let heard = heard.map(|(_, _, blocks)| blocks).collect::<Vec<_>>().join("\n");

    chat_words(said.words()).or_else(|| made_up_link(said.words(), &heard))
}

// an address the agent links to that stands nowhere but in its own words. What it heard holds those words too
fn made_up_link(words: &str, heard: &str) -> Option<String> {
    let addresses = words.split("](").skip(1).filter_map(|rest| rest.split_once(')'));
    let made_up = addresses
        .map(|(address, _)| address)
        .find(|address| heard.matches(address).count() <= words.matches(address).count())?;

    Some(format!(
        "you link to {made_up}, which none of what you read has. Take each address as it was given to you, or leave the \
         link out, and write the message again."
    ))
}

fn chat_words(words: &str) -> Option<String> {
    const LAID_OUT: &str = "A message is laid out with **bold**, [links](address) and lines that start with \"- \", and with \
                            nothing else of Markdown.";

    for (number, line) in words.lines().enumerate() {
        let number = number + 1;
        let trimmed = line.trim();

        let is_heading = trimmed.starts_with('#')
            && trimmed.trim_start_matches('#').chars().next().is_none_or(char::is_whitespace);
        let broken = match trimmed {
            _ if is_heading => Some("a Markdown heading"),
            line if line.starts_with("* ") || line.starts_with("+ ") => Some("a list item"),
            line if line.contains("__") || line.matches("**").count() % 2 == 1 => Some("bold"),
            line if line.contains('`') => Some("inline code"),
            line if line.starts_with('>') => Some("a quote"),
            _ => None,
        };

        if let Some(broken) = broken {
            return Some(format!(
                "line {number} has {broken} written as it can't be shown: \"{trimmed}\". {LAID_OUT} Write the message \
                 again."
            ));
        }
    }

    if has_table(words) {
        return Some(format!(
            "the message has a Markdown table, which can't be shown. {LAID_OUT} Write the message again."
        ));
    }

    None
}

fn has_table(words: &str) -> bool {
    let lines = words.lines().map(str::trim).collect::<Vec<_>>();
    lines.windows(2).any(|pair| {
        pair[0].contains('|')
            && pair[1].contains('-')
            && pair[1].chars().all(|letter| matches!(letter, '|' | '-' | ':' | ' '))
            && pair[1].contains('|')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bold_and_points_pass_and_other_markdown_names_the_line_and_what_is_wrong() {
        let laid_out = "Take the **Han**, 180,000 AED:\n- 🔋 it goes 500 km\n- 🛡 five stars\n\nhttps://example.com/han";
        let half_bold = "It is **great.";
        let heading = "Prices:\n# New cars";
        let table = "Model | Price\n------|------\nHan | 180,000";

        assert_eq!(chat_words(laid_out), None);
        assert_eq!(
            chat_words(half_bold).unwrap(),
            "line 1 has bold written as it can't be shown: \"It is **great.\". A message is laid out with **bold**, \
             [links](address) and lines that start with \"- \", and with nothing else of Markdown. Write the message again."
        );
        assert!(chat_words(heading).unwrap().starts_with("line 2 has a Markdown heading"));
        assert!(chat_words(table).unwrap().contains("Markdown table"));
    }

    #[test]
    fn a_link_to_an_address_that_nothing_read_has_is_sent_back() {
        let words = "Take [Alpha](https://shop.test/1) or [Beta](https://shop.test/2).";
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
