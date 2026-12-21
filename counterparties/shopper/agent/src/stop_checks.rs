// what the chat agent's last words break in the harness's own rules, and why, from the words themselves
pub fn chat_words(words: &str) -> Option<String> {
    for (number, line) in words.lines().enumerate() {
        let number = number + 1;
        let trimmed = line.trim();

        if trimmed.starts_with('#')
            && trimmed.trim_start_matches('#').chars().next().is_none_or(char::is_whitespace)
        {
            return Some(format!(
                "line {number} is a Markdown heading (\"{trimmed}\"). Write the message again in plain words, with no \
                 Markdown: no bold, headings, lists or tables."
            ));
        }

        if is_list_item(trimmed) {
            return Some(format!(
                "line {number} is a Markdown list item (\"{trimmed}\"). Write the message again in plain words, with \
                 no Markdown: no bold, headings, lists or tables."
            ));
        }

        if let Some(mark) = markdown_in_line(trimmed) {
            return Some(format!(
                "line {number} has Markdown in it ({mark}): \"{trimmed}\". Write the message again in plain words, \
                 with no Markdown: no bold, headings, lists or tables."
            ));
        }
    }

    if has_table(words) {
        return Some(
            "the message is laid out as a Markdown table. Write it again in plain words: when you set things side by \
             side, say it in sentences. No Markdown: no bold, headings, lists or tables."
                .to_owned(),
        );
    }

    None
}

fn is_list_item(trimmed: &str) -> bool {
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return true;
    }

    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return false;
    }
    let rest = &trimmed[digits..];
    rest.starts_with(". ") || rest.starts_with(") ")
}

fn markdown_in_line(line: &str) -> Option<&'static str> {
    if line.contains("**") || line.contains("__") {
        return Some("bold");
    }
    if line.contains('`') {
        return Some("inline code");
    }
    if line.starts_with('>') {
        return Some("a quote");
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
    fn plain_words_pass_and_markdown_names_the_line_and_what_is_wrong() {
        let plain = "New from the dealer at 180,000 AED, as their site says today:\nhttps://example.com/han";
        let bold = "It is **great**.";
        let heading = "Prices:\n# New cars";
        let list = "Two to look at:\n- the Han\n- the Seal";
        let table = "Model | Price\n------|------\nHan | 180,000";

        assert_eq!(chat_words(plain), None);
        assert_eq!(
            chat_words(bold).unwrap(),
            "line 1 has Markdown in it (bold): \"It is **great**.\". Write the message again in plain words, with \
             no Markdown: no bold, headings, lists or tables."
        );
        assert!(chat_words(heading).unwrap().starts_with("line 2 is a Markdown heading"));
        assert!(chat_words(list).unwrap().starts_with("line 2 is a Markdown list item"));
        assert!(chat_words(table).unwrap().contains("Markdown table"));
    }
}
