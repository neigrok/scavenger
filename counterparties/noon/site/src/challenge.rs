use scraper::{Html, Selector};
use web::client::{Method, Response};

pub const SITE: &str = "https://www.noon.com";

// how Akamai stops a request it doesn't like. A page it answers with is often 200, so what the answer says tells
// the kinds apart
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Challenge {
    // its behavioral press-and-hold page, or a sec-cpt answer: a fresh browser profile clears them, no captcha
    // service does
    Behavior,
    // a picture to read and type into a form
    Image(ImageForm),
    // a plain no, or a page that asks nothing the client can answer, where the catalog would have answered in
    // JSON: this browser isn't let in, and another may be
    Refusal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageForm {
    pub action: String,
    pub method: Method,
    pub image: String,
    pub fields: Vec<(String, String)>,
    pub answer_field: String,
}

pub fn detect(response: &Response) -> Option<Challenge> {
    let answer = String::from_utf8_lossy(response.body());

    if answer.contains("sec-if-cpt-container")
        || answer.contains("/ucbpz/")
        || answer.contains("\"sec-cp-challenge\"")
    {
        return Some(Challenge::Behavior);
    }

    if let Some(captcha) = image(&answer) {
        return Some(captcha);
    }

    let is_page = response.status() == 200 && response.media_type().starts_with("text/html");

    if response.status() == 403 || is_page {
        return Some(Challenge::Refusal);
    }

    None
}

// the page a captcha is asked on: Akamai marks it with sec-captcha, and the form it sits in says where the
// answer goes
fn image(answer: &str) -> Option<Challenge> {
    if !answer.contains("sec-captcha") {
        return None;
    }

    let page = Html::parse_document(answer);
    let form = page.select(&Selector::parse("form[action]").ok()?).next()?;
    let action = form.value().attr("action")?;
    let method = match form.value().attr("method").unwrap_or("get").to_ascii_lowercase().as_str() {
        "post" => Method::Post,
        _ => Method::Get,
    };

    let captcha = form.select(&Selector::parse("img[src]").ok()?).find(|img| {
        img.value().attr("src").is_some_and(|src| src.to_ascii_lowercase().contains("captcha"))
    })?;
    let image = captcha.value().attr("src")?;

    let mut fields = Vec::new();
    let mut answer_field = None;

    for input in form.select(&Selector::parse("input[name]").ok()?) {
        let Some(name) = input.value().attr("name") else {
            continue;
        };

        match input.value().attr("type") {
            Some("text") => answer_field = Some(name.to_owned()),
            _ => fields.push((
                name.to_owned(),
                input.value().attr("value").unwrap_or_default().to_owned(),
            )),
        }
    }

    Some(Challenge::Image(ImageForm {
        action: absolute(action),
        method,
        image: absolute(image),
        fields,
        answer_field: answer_field.unwrap_or_else(|| "captcha".to_owned()),
    }))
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
    use web::client::Response;

    use super::*;

    fn page(status: u16, media_type: &str, html: &str) -> Response {
        Response::new(status, media_type, html.as_bytes().to_vec())
    }

    #[test]
    fn akamais_press_and_hold_page_is_a_challenge_whether_it_is_a_page_or_an_answer() {
        let behavior = r#"<script src="/ucbpz/U/ZJ/z_5s/8z49V6X4/JVEJpJNau5/MFQdMCIrCgc/d3Vpc1/4rfjF9AQ?v=x"></script>
            <div id="sec-if-cpt-container" role="main" style="display: none">"#;
        let answer = r#"{"sec-cp-challenge":"true","provider":"behavioral","branding_cust_url":"/challenge.html"}"#;

        assert_eq!(
            [
                detect(&page(200, "text/html", behavior)),
                detect(&page(428, "application/json", answer)),
                detect(&page(200, "application/json", r#"{"hits":[]}"#)),
            ],
            [Some(Challenge::Behavior), Some(Challenge::Behavior), None]
        );
    }

    #[test]
    fn a_plain_no_and_a_page_in_place_of_the_catalog_are_refusals_and_a_busy_noon_is_neither() {
        let wordless_captcha = r#"<div id="sec-captcha-container">Try again later</div>"#;

        assert_eq!(
            [
                detect(&page(403, "text/html", "Access Denied")),
                detect(&page(200, "text/html; charset=utf-8", wordless_captcha)),
                detect(&page(429, "application/json", "{}")),
                detect(&page(404, "text/plain", "404 page not found")),
            ],
            [
                Some(Challenge::Refusal),
                Some(Challenge::Refusal),
                None,
                None
            ]
        );
    }

    #[test]
    fn a_captcha_page_names_its_picture_and_the_form_its_answer_goes_to() {
        let captcha = r#"<div id="sec-captcha-container">
            <form method="post" action="/_sec/captcha/verify">
                <input type="hidden" name="token" value="AAQAAAAO" />
                <input type="hidden" name="timestamp" value="1797455102" />
                <img id="sec-captcha-img" src="/_sec/captcha/image?token=AAQAAAAO" />
                <input type="text" name="answer" />
            </form>
        </div>"#;

        assert_eq!(
            detect(&page(200, "text/html", captcha)),
            Some(Challenge::Image(ImageForm {
                action: "https://www.noon.com/_sec/captcha/verify".to_owned(),
                method: Method::Post,
                image: "https://www.noon.com/_sec/captcha/image?token=AAQAAAAO".to_owned(),
                fields: vec![
                    ("token".to_owned(), "AAQAAAAO".to_owned()),
                    ("timestamp".to_owned(), "1797455102".to_owned()),
                ],
                answer_field: "answer".to_owned(),
            }))
        );
    }
}
