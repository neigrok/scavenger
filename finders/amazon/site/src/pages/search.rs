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

pub fn read(html: &str, search: &Search, url: &str) -> Result<Vec<Product>, Mismatch> {
    let page = Html::parse_document(html);
    let cards = selector("div[data-component-type=\"s-search-result\"]", url)?;
    let title = selector("h2 a span, h2 span", url)?;
    let price = selector("span.a-offscreen", url)?;
    let whole = selector("span.a-price-whole", url)?;
    let fraction = selector("span.a-price-fraction", url)?;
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

        if !seen.insert(asin.to_owned()) {
            continue;
        }

        let Some(title) = card.select(&title).next().map(title_of) else {
            continue;
        };

        if title.is_empty() {
            continue;
        }

        let Some(price) = price_of(&card, &price, &whole, &fraction) else {
            continue;
        };

        let product = Product::new(Asin::new(asin), &title, price);

        if !search.admits(&product) {
            continue;
        }

        products.push(product);
    }

    Ok(products)
}

fn selector(css: &str, url: &str) -> Result<Selector, Mismatch> {
    Selector::parse(css).map_err(|error| Mismatch::new(url, format!("{css}: {error}")))
}

fn title_of(element: ElementRef<'_>) -> String {
    element.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn price_of(
    card: &ElementRef<'_>,
    price: &Selector,
    whole: &Selector,
    fraction: &Selector,
) -> Option<Aed> {
    for text in card.select(price).map(|element| element.text().collect::<String>()) {
        if let Some(price) = dirhams(&text) {
            return Some(price);
        }
    }

    let whole = card.select(whole).next()?.text().collect::<String>();
    let fraction = card
        .select(fraction)
        .next()
        .map(|element| element.text().collect::<String>())
        .unwrap_or_else(|| "00".to_owned());

    dirhams(&format!("{}.{fraction}", whole.trim_end_matches('.')))
}

pub(crate) fn dirhams(text: &str) -> Option<Aed> {
    let text = text.trim();
    let text = text.split(" - ").next()?.trim();
    let text = text.split_once("AED").map(|(_, amount)| amount).unwrap_or(text);
    let amount = text.replace(',', "").trim().to_owned();

    if amount.is_empty() {
        return None;
    }

    Aed::parse(&amount, "AED").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(cards: &str) -> String {
        format!("<html><body>{cards}</body></html>")
    }

    fn card(asin: &str, title: &str, price: &str) -> String {
        format!(
            r#"<div data-component-type="s-search-result" data-asin="{asin}">
                <h2><a><span>{title}</span></a></h2>
                <span class="a-price"><span class="a-offscreen">{price}</span></span>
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
    fn a_page_lists_only_the_products_that_can_be_bought_at_a_price() {
        let search = Search::new("floor lamp", Some(Aed::new(200, 0)));
        let html = page(
            &[
                card("B000000001", "Big lamp", "AED 150.00"),
                card("B000000002", "Dear lamp", "AED 250.00"),
                card("B000000003", "No price lamp", ""),
                card("B000000001", "Big lamp again", "AED 150.00"),
                r#"<div data-component-type="s-search-result" data-asin="B000000004">
                <span class="puis-sponsored-label-text">Sponsored</span>
                <h2><a><span>Sponsored lamp</span></a></h2>
                <span class="a-offscreen">AED 100.00</span>
            </div>"#
                    .to_owned(),
            ]
            .concat(),
        );
        let products = read(&html, &search, "search").unwrap();

        let listed = products
            .iter()
            .map(|product| (product.asin().as_str(), product.price()))
            .collect::<Vec<_>>();

        assert_eq!(listed, [("B000000001", Aed::new(150, 0))]);
    }

    #[test]
    fn a_price_with_commas_or_a_range_reads_as_its_first_amount() {
        assert_eq!(dirhams("AED 1,299.50"), Some(Aed::new(1299, 50)));
        assert_eq!(dirhams("AED 100.00 - AED 200.00"), Some(Aed::new(100, 0)));
        assert_eq!(dirhams(""), None);
    }
}
