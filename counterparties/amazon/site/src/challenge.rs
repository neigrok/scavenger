use scraper::{Html, Selector};
use url::form_urlencoded;

pub const SITE: &str = "https://www.amazon.ae";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Challenge {
    Pow {
        token: String,
        pow: u64,
    },
    Form {
        url: String,
    },
    Image {
        action: String,
        amzn: String,
        amzn_r: String,
        image: String,
    },
}

pub fn detect(html: &str) -> Option<Challenge> {
    pow(html).or_else(|| form(html))
}

pub fn is_challenge(html: &str) -> bool {
    html.contains("bm-verify")
        || html.contains("triggerInterstitialChallenge")
        || html.contains("validateCaptcha")
}

pub fn is_block(html: &str) -> bool {
    html.contains("automated access")
        || html.contains("Incapsula incident ID")
        || html.contains("Request unsuccessful")
}

fn pow(html: &str) -> Option<Challenge> {
    let (_, after_i) = html.split_once("var i = ")?;
    let (i, after_i) = after_i.split_once(';')?;
    let i = i.trim().parse::<u64>().ok()?;

    let (_, after_j) = after_i.split_once("var j = i + Number(\"")?;
    let (first, after_first) = after_j.split_once("\" + \"")?;
    let (second, _) = after_first.split_once("\")")?;

    let pow = i + format!("{first}{second}").parse::<u64>().ok()?;

    let (_, after_token) = html.split_once("JSON.stringify({\"bm-verify\": \"")?;
    let (token, _) = after_token.split_once('"')?;

    Some(Challenge::Pow {
        token: token.to_owned(),
        pow,
    })
}

fn form(html: &str) -> Option<Challenge> {
    let page = Html::parse_document(html);
    let form = Selector::parse("form[action*=\"validateCaptcha\"]").ok()?;
    let form = page.select(&form).next()?;

    let action = form.value().attr("action")?.to_owned();
    let mut amzn = String::new();
    let mut amzn_r = String::new();
    let mut field_keywords = String::new();
    let mut image = None;
    let input = Selector::parse("input[name]").ok()?;
    let img = Selector::parse("img[src]").ok()?;

    for input in form.select(&input) {
        let Some(name) = input.value().attr("name") else {
            continue;
        };
        let value = input.value().attr("value").unwrap_or_default();

        match name {
            "amzn" => amzn = value.to_owned(),
            "amzn-r" => amzn_r = value.to_owned(),
            "field-keywords" => field_keywords = value.to_owned(),
            _ => {}
        }
    }

    if field_keywords.is_empty() {
        image = form.select(&img).next().and_then(|img| img.value().attr("src")).map(absolute);
    }

    if let Some(image) = image {
        return Some(Challenge::Image {
            action,
            amzn,
            amzn_r,
            image,
        });
    }

    Some(Challenge::Form {
        url: form_url(&action, &amzn, &amzn_r, &field_keywords),
    })
}

pub fn form_url(action: &str, amzn: &str, amzn_r: &str, field_keywords: &str) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());

    query.append_pair("amzn", amzn);
    query.append_pair("amzn-r", amzn_r);
    query.append_pair("field-keywords", field_keywords);

    format!("{}?{}", absolute(action), query.finish())
}

pub fn absolute(url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        url.to_owned()
    } else if url.starts_with('/') {
        format!("{SITE}{url}")
    } else {
        format!("{SITE}/{url}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interstitial_names_its_arithmetic_and_token() {
        let html = r#"<script>
            var i = 1797311672; var j = i + Number("4046" + "97200");
            xhr.send(JSON.stringify({"bm-verify": "AAQAAAAO_____2Qvi", "pow": j}));
        </script>"#;

        assert_eq!(
            detect(html),
            Some(Challenge::Pow {
                token: "AAQAAAAO_____2Qvi".to_owned(),
                pow: 1797311672 + 404697200,
            })
        );
    }

    #[test]
    fn the_click_form_names_the_address_it_continues_to() {
        let html = r#"<form method="get" action="/errors_page/validateCaptcha">
            <input type="hidden" name="amzn" value="QI2lssXnTKkt9Uk6gJG5mA==" />
            <input type="hidden" name="amzn-r" value="/" />
            <input type="hidden" name="field-keywords" value="KYAPTN" />
        </form>"#;

        let Some(Challenge::Form { url }) = detect(html) else {
            panic!("no form");
        };

        assert_eq!(
            url,
            "https://www.amazon.ae/errors_page/validateCaptcha?amzn=QI2lssXnTKkt9Uk6gJG5mA%3D%3D&amzn-r=%2F&field-keywords=KYAPTN"
        );
    }
}
