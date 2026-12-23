use shopper_actions::agent::Said;
use shopper_domain::answer::Showing;

// what the chat agent's answer lacks or breaks in the harness's own rules, and why, from the answer itself
pub fn chat_answer(said: &Said) -> Option<String> {
    let is_advised = |showing: &Showing| match showing {
        Showing::Advised(..) => true,
        Showing::Listing(..) => false,
    };

    if said.words().trim().is_empty() && said.showings().iter().any(is_advised) {
        return Some(
            "you show what was advised and say nothing of it. What you wrote before a tool call never reached them: only \
             what you write after your last one does. Tell them now what to take and why, without calling a tool."
                .to_owned(),
        );
    }

    chat_words(said.words())
}

fn chat_words(words: &str) -> Option<String> {
    const LAID_OUT: &str = "A message is laid out with **bold** and with lines that start with \"- \", and with nothing \
                            else of Markdown.";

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
            "line 1 has bold written as it can't be shown: \"It is **great.\". A message is laid out with **bold** and \
             with lines that start with \"- \", and with nothing else of Markdown. Write the message again."
        );
        assert!(chat_words(heading).unwrap().starts_with("line 2 has a Markdown heading"));
        assert!(chat_words(table).unwrap().contains("Markdown table"));
    }
}
