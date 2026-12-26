use scraper::{Html, Selector};

use web::Mismatch;

pub fn schema(page: &Html, id: &str, what: &str, url: &str) -> Result<String, Mismatch> {
    let selector = Selector::parse(&format!("script#{id}"))
        .map_err(|error| Mismatch::new(url, format!("{id}: {error}")))?;

    let script = page.select(&selector).next().ok_or_else(|| Mismatch::new(url, what))?;

    Ok(script.text().collect())
}

pub fn selector(css: &str, url: &str) -> Result<Selector, Mismatch> {
    Selector::parse(css).map_err(|error| Mismatch::new(url, format!("{css}: {error}")))
}
