use std::collections::BTreeSet;

use amazon_domain::price::Aed;
use amazon_domain::product::{Asin, Product};
use amazon_domain::search::Search;
use scraper::{ElementRef, Html, Selector};
use url::form_urlencoded;
use web::Mismatch;

use crate::challenge::SITE;

pub fn url(search: &Search) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());

    query.append_pair("k", search.words());

    if let Some(max_price) = search.max_price() {
        query.append_pair("rh", &format!("p_36:-{}", max_price.fils()));
    }

    format!("{SITE}/s?{}", query.finish())
}

// a page that lists no product has to say that nothing was found: otherwise it no longer reads as expected
pub fn read(html: &str, search: &Search, url: &str) -> Result<Vec<Product>, Mismatch> {
    if html.contains("No results for") {
        return Ok(Vec::new());
    }

    let page = Html::parse_document(html);
    let cards = selector("div[data-component-type=\"s-search-result\"]", url)?;
    let title = selector("h2 a span, h2 span", url)?;
    // the price it is sold at: a price struck through, or one per unit, is Amazon's a-text-price
    let price = selector(".a-price:not(.a-text-price)", url)?;
    let sponsored = selector("span.puis-sponsored-label-text", url)?;

    let mut products = Vec::new();
    let mut seen = BTreeSet::new();

    for card in page.select(&cards) {
        if card.select(&sponsored).next().is_some() {
            continue;
        }

        let Some(asin) = card.value().attr("data-asin").filter(|asin| asin.len() == 10) else {
            continue;
        };
        let Some(title) =
            card.select(&title).next().map(shown_text).filter(|title| !title.is_empty())
        else {
            continue;
        };
        let Some(price) = card.select(&price).next() else {
            continue;
        };
        let Some(price) = shown_price(price, url)? else {
            continue;
        };

        if seen.insert(asin.to_owned()) {
            products.push(Product::new(Asin::new(asin), &title, price));
        }
    }

    if products.is_empty() {
        return Err(Mismatch::new(url, "the search's products"));
    }

    products.retain(|product| search.admits(product));

    Ok(products)
}

pub(crate) fn selector(css: &str, url: &str) -> Result<Selector, Mismatch> {
    Selector::parse(css).map_err(|error| Mismatch::new(url, format!("{css}: {error}")))
}

// the words an element shows: not the scripts and styles Amazon leaves inside it, nor the marks that only set
// the direction of writing
pub(crate) fn shown_text(element: ElementRef<'_>) -> String {
    let shown = element
        .descendants()
        .filter(|node| {
            let parent = node.parent().and_then(ElementRef::wrap);

            !parent.is_some_and(|parent| matches!(parent.value().name(), "script" | "style"))
        })
        .filter_map(|node| node.value().as_text().map(|text| &**text))
        .collect::<String>()
        .replace(['\u{200e}', '\u{200f}'], "");

    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

// Amazon writes a price twice: once whole, for a screen reader, and once in pieces. Either can be empty
pub(crate) fn shown_price(price: ElementRef<'_>, url: &str) -> Result<Option<Aed>, Mismatch> {
    let whole = selector(".a-offscreen", url)?;
    let dirhams = selector(".a-price-whole", url)?;
    let fils = selector(".a-price-fraction", url)?;

    if let Some(amount) = price.select(&whole).find_map(|whole| parsed_price(&shown_text(whole))) {
        return Ok(Some(amount));
    }

    let dirhams = price.select(&dirhams).next().map(shown_text).unwrap_or_default();
    let fils = price.select(&fils).next().map(shown_text).unwrap_or_else(|| "00".to_owned());

    Ok(parsed_price(&format!(
        "{}.{fils}",
        dirhams.trim_end_matches('.')
    )))
}

fn parsed_price(text: &str) -> Option<Aed> {
    let amount = text.trim().trim_start_matches("AED").replace(',', "");

    Aed::parse(amount.trim(), "AED").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(cards: &str) -> String {
        format!("<html><body>{cards}</body></html>")
    }

    fn card(asin: &str, title: &str, prices: &str) -> String {
        format!(
            r#"<div data-component-type="s-search-result" data-asin="{asin}">
                <h2><a><span>{title}</span></a></h2>
                {prices}
            </div>"#
        )
    }

    #[test]
    fn a_search_asks_for_its_words_and_its_cap_in_fils() {
        let search = Search::new("floor lamp", Some(Aed::new(200, 50)));

        assert_eq!(
            url(&search),
            "https://www.amazon.ae/s?k=floor+lamp&rh=p_36%3A-20050"
        );
    }

    #[test]
    fn a_page_lists_each_product_once_at_the_price_it_is_sold_at_without_the_sponsored() {
        let search = Search::new("floor lamp", Some(Aed::new(2000, 0)));
        let sold_at = |price: &str| {
            format!(r#"<span class="a-price"><span class="a-offscreen">{price}</span></span>"#)
        };
        let was = r#"<span class="a-price a-text-price"><span class="a-offscreen">AED 10.00</span></span>"#;

        let html = page(
            &[
                card("B000000001", "Big lamp", &sold_at("AED&nbsp;150.00")),
                card(
                    "B000000002",
                    "Lamp on sale",
                    &format!("{was}{}", sold_at("AED&nbsp;1,299.50")),
                ),
                card(
                    "B000000003",
                    "Lamp priced in pieces",
                    r#"<span class="a-price"><span class="a-offscreen"> </span>
                        <span class="a-price-whole">49<span class="a-price-decimal">.</span></span>
                        <span class="a-price-fraction">95</span></span>"#,
                ),
                card("B000000004", "Dear lamp", &sold_at("AED&nbsp;2,500.00")),
                card("B000000005", "Lamp with no price", ""),
                card("B000000001", "Big lamp again", &sold_at("AED&nbsp;150.00")),
                card(
                    "B000000006",
                    "Sponsored lamp",
                    &format!(
                        r#"<span class="puis-sponsored-label-text">Sponsored</span>{}"#,
                        sold_at("AED&nbsp;100.00")
                    ),
                ),
            ]
            .concat(),
        );

        assert_eq!(
            read(&html, &search, "search").unwrap(),
            [
                Product::new(Asin::new("B000000001"), "Big lamp", Aed::new(150, 0)),
                Product::new(Asin::new("B000000002"), "Lamp on sale", Aed::new(1299, 50)),
                Product::new(
                    Asin::new("B000000003"),
                    "Lamp priced in pieces",
                    Aed::new(49, 95)
                ),
            ]
        );
    }

    #[test]
    fn only_a_page_that_says_nothing_was_found_lists_nothing() {
        let search = Search::new("floor lamp", None);
        let nothing = page("<span>No results for your search query.</span>");
        let new_layout = page(r#"<div class="new-card">Big lamp, AED 150.00</div>"#);

        assert_eq!(read(&nothing, &search, "search").unwrap(), []);
        assert_eq!(
            read(&new_layout, &search, "search").unwrap_err(),
            Mismatch::new("search", "the search's products")
        );
    }
}
