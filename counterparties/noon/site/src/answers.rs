use std::collections::BTreeMap;

use noon_domain::price::Aed;
use noon_domain::product::{Offer, OfferCode, Product, ProductPage, Sku};
use noon_domain::search::Search;
use scraper::Html;
use serde::Deserialize;
use serde_json::{Number, Value};
use url::form_urlencoded;
use web::Mismatch;

// the site's own catalog: the same answers its pages are built from, in the shape its app reads them
const SEARCH: &str = "https://www.noon.com/_svc/catalog/api/v3/u/search";
const PRODUCT: &str = "https://www.noon.com/_svc/catalog/api/v3/product";

// noon lists fifty a page, and its first page is the best fit: further pages fit the words less and less
const PAGE: &str = "50";

pub fn search_url(search: &Search) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());

    query.append_pair("q", search.words());
    query.append_pair("limit", PAGE);
    query.append_pair("page", "1");
    query.append_pair("sort[by]", "popularity");
    query.append_pair("sort[dir]", "desc");

    if let Some(max_price) = search.max_price() {
        query.append_pair("f[price][max]", &max_price.amount());
    }

    format!("{SEARCH}?{}", query.finish())
}

pub fn product_url(sku: &Sku) -> String {
    format!("{PRODUCT}/{}", sku.as_str())
}

#[derive(Deserialize)]
struct Refused {
    #[serde(rename = "userMessage")]
    message: String,
}

// noon's own word that it has nothing under an address: its catalog says so in JSON, with a message. An address
// its catalog no longer answers is a 404 too, but in plain text, and that is no word on what noon sells
pub fn has_nothing(answered: &str, url: &str) -> Result<String, Mismatch> {
    let refused = serde_json::from_str::<Refused>(answered)
        .map_err(|_| Mismatch::new(url, "a 404 that isn't the catalog's own"))?;

    Ok(refused.message)
}

#[derive(Deserialize)]
struct Searched {
    hits: Option<Vec<Hit>>,
}

#[derive(Deserialize)]
struct Hit {
    sku: Option<String>,
    offer_code: Option<String>,
    name: Option<String>,
    url: Option<String>,
    price: Option<Number>,
    sale_price: Option<Number>,
    is_buyable: bool,
}

// what a search lists, in noon's order: the products that can be bought now, at the price of the offer noon lists
// them by, and no dearer than the search's most price. A product listed twice is one product
pub fn listed(search: &Search, answered: &str, url: &str) -> Result<Vec<Product>, Mismatch> {
    let failed = |what: &str| Mismatch::new(url, what);
    let searched = serde_json::from_str::<Searched>(answered)
        .map_err(|error| failed(&format!("a search answer that isn't noon's: {error}")))?;
    let hits = searched.hits.ok_or_else(|| failed("a search answer with no products"))?;

    let mut products = Vec::<Product>::new();

    for hit in hits {
        if !hit.is_buyable {
            continue;
        }

        let sku = hit.sku.ok_or_else(|| failed("a product with no number"))?;
        let offer = hit.offer_code.ok_or_else(|| failed("a product with no offer"))?;
        let title = hit.name.ok_or_else(|| failed("a product with no name"))?;
        let slug = hit.url.ok_or_else(|| failed("a product with no page"))?;

        let Some(price) = hit.sale_price.or(hit.price) else {
            continue;
        };

        let price = Aed::parse(&price.to_string(), "AED")
            .map_err(|error| failed(&format!("a price noon states of {sku}: {error}")))?;
        let product = Product::new(Sku::new(&sku), OfferCode::new(&offer), &slug, &title, price);

        if !search.admits(&product) || products.iter().any(|seen| seen.sku() == product.sku()) {
            continue;
        }

        products.push(product);
    }

    Ok(products)
}

#[derive(Deserialize)]
struct Answered {
    product: Option<AnsweredProduct>,
}

#[derive(Deserialize)]
struct AnsweredProduct {
    product_title: Option<String>,
    brand: Option<String>,
    long_description: Option<String>,
    #[serde(default)]
    feature_bullets: Vec<String>,
    #[serde(default)]
    specifications: Vec<Specification>,
    #[serde(default)]
    image_urls: Vec<String>,
    #[serde(default)]
    variants: Vec<AnsweredVariant>,
    product_rating: Option<Rating>,
}

#[derive(Deserialize)]
struct Specification {
    name: String,
    value: Value,
}

#[derive(Deserialize)]
struct AnsweredVariant {
    #[serde(default)]
    variant: String,
    #[serde(default)]
    offers: Vec<AnsweredOffer>,
}

#[derive(Deserialize)]
struct AnsweredOffer {
    offer_code: Option<String>,
    price: Option<Number>,
    sale_price: Option<Number>,
    is_buyable: bool,
    stock: Option<Number>,
    store_name: Option<String>,
    estimated_delivery: Option<String>,
    warranty: Option<String>,
}

#[derive(Deserialize)]
struct Rating {
    value: Option<Number>,
    count: Option<Number>,
}

// the product whose own answer this is, as it stands now, with every offer that can be bought: noon's order of
// variants, and of the sellers of each
pub fn page(answered: &str, url: &str) -> Result<ProductPage, Mismatch> {
    let failed = |what: &str| Mismatch::new(url, what);
    let answered = serde_json::from_str::<Answered>(answered)
        .map_err(|error| failed(&format!("a product answer that isn't noon's: {error}")))?;
    let product = answered.product.ok_or_else(|| failed("a product answer with no product"))?;
    let title = product
        .product_title
        .filter(|title| !title.trim().is_empty())
        .ok_or_else(|| failed("a product with no title"))?;

    let mut offers = Vec::new();

    for variant in product.variants {
        for offer in variant.offers {
            if !offer.is_buyable {
                continue;
            }

            let code = offer.offer_code.ok_or_else(|| failed("an offer with no code"))?;
            let price =
                offer.sale_price.or(offer.price).ok_or_else(|| failed("an offer with no price"))?;
            let price = Aed::parse(&price.to_string(), "AED")
                .map_err(|error| failed(&format!("a price noon states of {title}: {error}")))?;

            let said = [
                ("Seller", offer.store_name),
                ("Stock", offer.stock.map(|stock| stock.to_string())),
                (
                    "Delivery",
                    offer.estimated_delivery.map(|delivery| plain_text(&delivery)),
                ),
                ("Warranty", offer.warranty),
            ];
            let details = said
                .into_iter()
                .filter_map(|(name, value)| value.map(|value| (name.to_owned(), value)))
                .filter(|(_, value)| !value.trim().is_empty())
                .collect();

            offers.push(Offer::new(
                OfferCode::new(&code),
                &variant.variant,
                price,
                details,
            ));
        }
    }

    let mut details = BTreeMap::new();

    if let Some(brand) = product.brand.filter(|brand| !brand.trim().is_empty()) {
        details.insert("Brand".to_owned(), brand);
    }

    if let Some(rated) = &product.product_rating
        && let Some(value) = &rated.value
    {
        details.insert("Rating".to_owned(), rating(value, rated.count.as_ref()));
    }

    for specification in product.specifications {
        let value = match specification.value {
            Value::String(text) => text,
            // counts come as numbers: "No of Drawers" is 3
            Value::Number(count) => count.to_string(),
            // none was seen yet, and a product is worth telling without it
            Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => continue,
        };

        details.insert(specification.name, value);
    }

    let mut said = Vec::new();

    if !product.feature_bullets.is_empty() {
        said.push(product.feature_bullets.join("\n"));
    }

    if let Some(description) = &product.long_description
        && !description.trim().is_empty()
    {
        said.push(plain_text(description));
    }

    Ok(ProductPage::new(
        &title,
        &said.join("\n\n"),
        details,
        product.image_urls,
        offers,
    ))
}

// "4.6 out of 5, 23,504 ratings"
fn rating(value: &Number, count: Option<&Number>) -> String {
    match count {
        Some(count) => format!("{value} out of 5, {} ratings", thousands(count)),
        None => format!("{value} out of 5"),
    }
}

fn thousands(count: &Number) -> String {
    let digits = count.to_string();

    if !digits.chars().all(|digit| digit.is_ascii_digit()) {
        return digits;
    }

    digits
        .as_bytes()
        .rchunks(3)
        .rev()
        .map(|group| String::from_utf8_lossy(group).into_owned())
        .collect::<Vec<_>>()
        .join(",")
}

// an answer's own markup, read as a person reads it
fn plain_text(html: &str) -> String {
    Html::parse_fragment(html)
        .root_element()
        .text()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use noon_domain::price::Aed;

    use super::*;

    #[test]
    fn a_search_keeps_the_products_that_can_be_bought_within_its_price_and_no_other() {
        let answer = r#"{"nbHits":4,"hits":[
            {"sku":"Z34A2D5A0CF36C8702691Z","name":"Beauenty  chair","url":"beauenty-chair","offer_code":"offer-1","price":489,"sale_price":249.9,"is_buyable":true},
            {"sku":"Z3F3AF7371FDEB78AA650Z","name":"Nike shoes","url":"nike-shoes","offer_code":"offer-2","price":629,"sale_price":null,"is_buyable":true},
            {"sku":"Z09890A54EA9C978EECC2Z","name":"Sold out chair","url":"sold-out","price":99,"sale_price":null,"is_buyable":false},
            {"sku":"ZFF231110A7FA35B087F3Z","name":"Dear chair","url":"dear-chair","offer_code":"offer-3","price":999,"sale_price":null,"is_buyable":true},
            {"sku":"Z34A2D5A0CF36C8702691Z","name":"Beauenty  chair","url":"beauenty-chair","offer_code":"offer-1","price":489,"sale_price":249.9,"is_buyable":true}
        ]}"#;
        let search = Search::new("office chair", Some(Aed::new(700, 0)));

        let listed = listed(&search, answer, "the search").unwrap();
        let found = listed
            .iter()
            .map(|product| {
                let offer = product.offer().as_str();

                (product.sku().as_str(), offer, product.price().amount())
            })
            .collect::<Vec<_>>();

        assert_eq!(
            found,
            [
                ("Z34A2D5A0CF36C8702691Z", "offer-1", "249.90".to_owned()),
                ("Z3F3AF7371FDEB78AA650Z", "offer-2", "629.00".to_owned())
            ]
        );
    }

    #[test]
    fn a_search_answer_that_no_longer_lists_products_is_changed() {
        let search = Search::new("office chair", None);
        let errors = [
            r#"{"nbHits":0}"#,
            r#"{"nbHits":1,"hits":[{"name":"No number","url":"no-number","is_buyable":true}]}"#,
            r#"{"nbHits":1,"hits":[{"sku":"N70305953V","name":"No offer","url":"no-offer","is_buyable":true}]}"#,
        ]
        .map(|answer| listed(&search, answer, "the search").unwrap_err().to_string());

        assert_eq!(
            errors,
            [
                "the search no longer parses: a search answer with no products",
                "the search no longer parses: a product with no number",
                "the search no longer parses: a product with no offer",
            ]
        );
    }

    #[test]
    fn a_page_reads_every_offer_that_can_be_bought_and_what_noon_says_of_each() {
        let answer = r#"{"product":{
            "product_title":"Nike Air Force 1",
            "brand":"Nike",
            "long_description":"<p>A shoe&nbsp;that fits.</p>",
            "feature_bullets":["A soft sole","A white upper"],
            "specifications":[
                {"name":"Colour","code":"colour","value":"White","value_code":"white"},
                {"name":"Pack Size","code":"pack_size","value":2,"value_code":2},
                {"name":"Parts","code":"parts","value":["Top","Legs"],"value_code":null}
            ],
            "image_urls":["https://f.nooncdn.com/p/pzsku/N70305953V.jpg"],
            "product_rating":{"value":4.7,"count":1534},
            "variants":[
                {"variant":"6","offers":[{"offer_code":"offer-1","price":629,"is_buyable":false}]},
                {"variant":"7","offers":[
                    {"offer_code":"offer-2","price":629,"sale_price":549.5,"is_buyable":true,"stock":3,"store_name":"First seller","estimated_delivery":"Get it <b>Tomorrow</b>","warranty":"1 year"},
                    {"offer_code":"offer-3","price":500,"sale_price":null,"is_buyable":true,"store_name":"Second seller","estimated_delivery":""}
                ]},
                {"variant":"8","offers":[{"offer_code":"offer-4","price":629,"is_buyable":true}]}
            ]
        }}"#;

        let offer = |code: &str, variant: &str, price: Aed, details: &[(&str, &str)]| {
            let details = details
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect();

            Offer::new(OfferCode::new(code), variant, price, details)
        };
        let expected = ProductPage::new(
            "Nike Air Force 1",
            "A soft sole\nA white upper\n\nA shoe that fits.",
            BTreeMap::from([
                ("Brand".to_owned(), "Nike".to_owned()),
                ("Colour".to_owned(), "White".to_owned()),
                ("Pack Size".to_owned(), "2".to_owned()),
                (
                    "Rating".to_owned(),
                    "4.7 out of 5, 1,534 ratings".to_owned(),
                ),
            ]),
            vec!["https://f.nooncdn.com/p/pzsku/N70305953V.jpg".to_owned()],
            vec![
                offer(
                    "offer-2",
                    "7",
                    Aed::new(549, 50),
                    &[
                        ("Seller", "First seller"),
                        ("Stock", "3"),
                        ("Delivery", "Get it Tomorrow"),
                        ("Warranty", "1 year"),
                    ],
                ),
                offer(
                    "offer-3",
                    "7",
                    Aed::new(500, 0),
                    &[("Seller", "Second seller")],
                ),
                offer("offer-4", "8", Aed::new(629, 0), &[]),
            ],
        );

        assert_eq!(page(answer, "the product").unwrap(), expected);
    }

    #[test]
    fn a_page_that_no_longer_says_what_is_sold_is_changed() {
        let errors = [
            r#"{"product":{"variants":[]}}"#,
            r#"{"product":{"product_title":"Big chair","variants":[{"offers":[{"price":100,"is_buyable":true}]}]}}"#,
            r#"{"product":{"product_title":"Big chair","variants":[{"offers":[{"offer_code":"offer-1","is_buyable":true}]}]}}"#,
        ]
        .map(|answer| page(answer, "the product").unwrap_err().to_string());

        assert_eq!(
            errors,
            [
                "the product no longer parses: a product with no title",
                "the product no longer parses: an offer with no code",
                "the product no longer parses: an offer with no price",
            ]
        );
    }
}
