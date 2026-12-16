use std::collections::{BTreeMap, BTreeSet};

use amazon_domain::price::Aed;
use amazon_domain::product::{Asin, ProductPage};
use scraper::{Html, Selector};
use serde_json::Value;
use web::Mismatch;

use crate::pages::search::dirhams;

pub fn read(html: &str, asin: &Asin, url: &str) -> Result<Option<ProductPage>, Mismatch> {
    let page = Html::parse_document(html);

    let Some(title) = text(&page, "#productTitle", url)? else {
        return Ok(None);
    };

    if named_asin(&page, url)?.is_some_and(|named| named != asin.as_str()) {
        return Ok(None);
    }

    let schema = schema(&page, url)?;

    if out_of_stock(&page, schema.as_ref()) {
        return Ok(None);
    }

    let Some(price) = price(&page, schema.as_ref(), url)? else {
        return Err(Mismatch::new(url, "the product's price"));
    };

    let description = description(&page, url)?;
    let details = details(&page, url)?;
    let photos = photos(&page, schema.as_ref(), url)?;

    Ok(Some(ProductPage::new(
        &title,
        price,
        &description,
        details,
        photos,
    )))
}

fn named_asin(page: &Html, url: &str) -> Result<Option<String>, Mismatch> {
    let input = selector("input#ASIN", url)?;

    if let Some(asin) = page.select(&input).next().and_then(|input| input.value().attr("value")) {
        return Ok(Some(asin.to_owned()));
    }

    let canonical = selector("link[rel=\"canonical\"]", url)?;

    let Some(href) = page.select(&canonical).next().and_then(|link| link.value().attr("href"))
    else {
        return Ok(None);
    };

    Ok(href.split("/dp/").nth(1).and_then(|rest| rest.get(..10)).map(str::to_owned))
}

fn schema(page: &Html, url: &str) -> Result<Option<Value>, Mismatch> {
    let scripts = selector("script[type=\"application/ld+json\"]", url)?;

    for script in page.select(&scripts) {
        let text = script.text().collect::<String>();
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };

        if let Some(product) = product_of(&value) {
            return Ok(Some(product));
        }
    }

    Ok(None)
}

fn product_of(value: &Value) -> Option<Value> {
    match value {
        Value::Array(items) => items.iter().find_map(product_of),
        Value::Object(map) => {
            if map.get("@type").is_some_and(is_product) {
                return Some(value.clone());
            }

            map.get("@graph").and_then(product_of)
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    }
}

fn is_product(kind: &Value) -> bool {
    match kind {
        Value::String(kind) => kind == "Product",
        Value::Array(kinds) => kinds.iter().any(|kind| kind.as_str() == Some("Product")),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => false,
    }
}

fn price(page: &Html, schema: Option<&Value>, url: &str) -> Result<Option<Aed>, Mismatch> {
    if let Some(price) = schema.and_then(schema_price) {
        return Ok(Some(price));
    }

    let selectors = [
        "#corePriceDisplay_desktop_feature_div .a-offscreen",
        "#corePrice_feature_div .a-offscreen",
        "#apex_desktop .a-offscreen",
        "#price_inside_buybox",
        "#buybox .a-offscreen",
        "#price .a-offscreen",
        "#centerCol .a-price .a-offscreen",
    ];

    for css in selectors {
        let selector = selector(css, url)?;

        for element in page.select(&selector) {
            let text = element.text().collect::<String>();

            if let Some(price) = dirhams(&text) {
                return Ok(Some(price));
            }
        }
    }

    Ok(None)
}

fn schema_price(schema: &Value) -> Option<Aed> {
    let offers = schema.get("offers")?;
    let offers = match offers {
        Value::Array(offers) => offers.first()?,
        Value::Object(_) => offers,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => return None,
    };

    let price = offers.get("price")?;
    let price = match price {
        Value::String(price) => price.clone(),
        Value::Number(price) => price.to_string(),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => return None,
    };
    let currency = offers.get("priceCurrency").and_then(Value::as_str).unwrap_or("AED");

    Aed::parse(&price.replace(',', ""), currency).ok()
}

fn out_of_stock(page: &Html, schema: Option<&Value>) -> bool {
    if let Some(schema) = schema
        && schema.get("offers").is_some_and(out_of_stock_offers)
    {
        return true;
    }

    let unavailable = ["#outOfStockBuyBox", "#outOfStock"];

    if unavailable.iter().any(|css| {
        Selector::parse(css).is_ok_and(|selector| page.select(&selector).next().is_some())
    }) {
        return true;
    }

    let Ok(selector) = Selector::parse("#availability") else {
        return false;
    };

    page.select(&selector)
        .next()
        .map(|element| element.text().collect::<String>().to_lowercase())
        .is_some_and(|text| text.contains("unavailable") || text.contains("out of stock"))
}

fn out_of_stock_offers(offers: &Value) -> bool {
    match offers {
        Value::Array(offers) => offers.iter().any(out_of_stock_offers),
        Value::Object(offers) => offers
            .get("availability")
            .and_then(Value::as_str)
            .is_some_and(|availability| availability.contains("OutOfStock")),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
    }
}

fn description(page: &Html, url: &str) -> Result<String, Mismatch> {
    let bullets = selector("#feature-bullets li span.a-list-item", url)?;
    let paragraph = selector("#productDescription, #bookDescription_feature_div", url)?;

    let bullets = page
        .select(&bullets)
        .map(|element| clean(&element.text().collect::<String>()))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let paragraph = page
        .select(&paragraph)
        .next()
        .map(|element| clean(&element.text().collect::<String>()))
        .unwrap_or_default();

    Ok(match (bullets.is_empty(), paragraph.is_empty()) {
        (true, true) => String::new(),
        (false, true) => bullets,
        (true, false) => paragraph,
        (false, false) => format!("{bullets}\n\n{paragraph}"),
    })
}

fn details(page: &Html, url: &str) -> Result<BTreeMap<String, String>, Mismatch> {
    let mut details = BTreeMap::new();

    let rows = [
        ("#productOverview_feature_div tr", "td", "td"),
        ("#productDetails_techSpec_section_1 tr", "th", "td"),
        ("#productDetails_detailBullets_sections1 tr", "th", "td"),
        ("#productDetails_db_sections tr", "th", "td"),
    ];

    for (row, labels, values) in rows {
        let rows = selector(row, url)?;
        let labels = selector(labels, url)?;
        let values = selector(values, url)?;

        for row in page.select(&rows) {
            let Some(label) =
                row.select(&labels).next().map(|cell| clean(&cell.text().collect::<String>()))
            else {
                continue;
            };
            let Some(value) =
                row.select(&values).last().map(|cell| clean(&cell.text().collect::<String>()))
            else {
                continue;
            };

            if !label.is_empty() && !value.is_empty() && label != value {
                details.insert(label, value);
            }
        }
    }

    let bullets = selector("#detailBullets_feature_div li", url)?;

    for bullet in page.select(&bullets) {
        let text = clean(&bullet.text().collect::<String>());

        if let Some((label, value)) = text.split_once(':') {
            let label = label.trim();
            let value = value.trim();

            if !label.is_empty() && !value.is_empty() {
                details.insert(label.to_owned(), value.to_owned());
            }
        }
    }

    for (label, css) in [
        ("Brand", "#bylineInfo"),
        ("Condition", "#condition"),
        ("Sold by", "#merchant-info"),
        ("Delivery", "#deliveryBlockMessage"),
        ("Stock", "#availability"),
    ] {
        if let Some(value) = text(page, css, url)?
            && !value.is_empty()
        {
            let value = match label {
                "Brand" => {
                    value.trim_start_matches("Visit the ").trim_end_matches(" Store").to_owned()
                }
                _ => value,
            };

            details.entry(label.to_owned()).or_insert(value);
        }
    }

    let rating = rating(page, url)?;

    if let Some(rating) = rating {
        details.insert("Rating".to_owned(), rating);
    }

    Ok(details)
}

fn rating(page: &Html, url: &str) -> Result<Option<String>, Mismatch> {
    let stars = selector("#acrPopover", url)?;
    let count = selector("#acrCustomerReviewText", url)?;

    let stars = page
        .select(&stars)
        .next()
        .and_then(|stars| stars.value().attr("title"))
        .map(str::trim)
        .map(|stars| stars.trim_end_matches(" stars"))
        .filter(|stars| !stars.is_empty());
    let count = page
        .select(&count)
        .next()
        .map(|count| clean(&count.text().collect::<String>()))
        .filter(|count| !count.is_empty());

    Ok(match (stars, count) {
        (Some(stars), Some(count)) => Some(format!("{stars}, {count}")),
        (Some(stars), None) => Some(stars.to_owned()),
        (None, _) => None,
    })
}

fn photos(page: &Html, schema: Option<&Value>, url: &str) -> Result<Vec<String>, Mismatch> {
    let mut photos = Vec::new();
    let mut seen = BTreeSet::new();

    if let Some(images) = schema.and_then(|schema| schema.get("image")) {
        collect_images(images, &mut photos, &mut seen);
    }

    let landing = selector("#landingImage", url)?;

    if let Some(landing) = page.select(&landing).next() {
        if let Some(dynamic) = landing.value().attr("data-a-dynamic-image") {
            let dynamic: Value = serde_json::from_str(dynamic).unwrap_or(Value::Null);
            let mut sized = dynamic
                .as_object()
                .map(|images| {
                    images
                        .iter()
                        .map(|(url, size)| {
                            let width = size.get(0).and_then(Value::as_u64).unwrap_or_default();
                            let height = size.get(1).and_then(Value::as_u64).unwrap_or_default();

                            (width.saturating_mul(height), url.clone())
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();

            sized.sort_by_key(|(area, _)| std::cmp::Reverse(*area));

            for (_, url) in sized {
                push_photo(&url, &mut photos, &mut seen);
            }
        }

        if let Some(src) = landing.value().attr("src") {
            push_photo(src, &mut photos, &mut seen);
        }
    }

    let alt = selector("#altImages img", url)?;

    for image in page.select(&alt) {
        if let Some(src) = image.value().attr("src") {
            push_photo(src, &mut photos, &mut seen);
        }
    }

    Ok(photos.into_iter().filter(|url| url.starts_with("https://")).collect())
}

fn collect_images(value: &Value, photos: &mut Vec<String>, seen: &mut BTreeSet<String>) {
    match value {
        Value::String(url) => {
            push_photo(url, photos, seen);
        }
        Value::Array(images) => {
            for image in images {
                collect_images(image, photos, seen);
            }
        }
        Value::Object(image) => {
            if let Some(url) = image.get("url") {
                collect_images(url, photos, seen);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn push_photo(url: &str, photos: &mut Vec<String>, seen: &mut BTreeSet<String>) {
    if url.starts_with("https://") && seen.insert(url.to_owned()) {
        photos.push(url.to_owned());
    }
}

fn text(page: &Html, css: &str, url: &str) -> Result<Option<String>, Mismatch> {
    let selector = selector(css, url)?;

    Ok(page.select(&selector).next().map(|element| clean(&element.text().collect::<String>())))
}

fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn selector(css: &str, url: &str) -> Result<Selector, Mismatch> {
    Selector::parse(css).map_err(|error| Mismatch::new(url, format!("{css}: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(asin: &str, price: Option<&str>, stock: &str) -> String {
        let shown = price
            .map(|price| format!(r#"<span class="a-offscreen">AED {price}</span>"#))
            .unwrap_or_default();
        let offer = price
            .map(|price| format!(r#","offers":{{"price":"{price}","priceCurrency":"AED"}}"#))
            .unwrap_or_default();

        format!(
            r#"<html><head>
                <link rel="canonical" href="https://www.amazon.ae/dp/{asin}" />
                <script type="application/ld+json">
                    {{"@type":"Product","name":"Big white floor lamp","image":["https://images.example.com/1.jpg"]{offer}}}
                </script>
            </head><body>
                <input type="hidden" id="ASIN" value="{asin}" />
                <h1 id="productTitle">Big white floor lamp</h1>
                <div id="corePrice_feature_div">{shown}</div>
                <div id="availability">{stock}</div>
                <div id="feature-bullets"><ul><li><span class="a-list-item">Bright</span></li></ul></div>
                <div id="productDescription">A lamp that stands on the floor.</div>
                <table id="productOverview_feature_div"><tr><td>Brand</td><td>Big</td></tr></table>
                <table id="productDetails_techSpec_section_1"><tr><th>Colour</th><td>White</td></tr></table>
                <div id="acrPopover" title="4.6 out of 5 stars"></div>
                <div id="acrCustomerReviewText">1,204 ratings</div>
                <img id="landingImage" data-a-dynamic-image="{{&quot;https://images.example.com/small.jpg&quot;:[100,100],&quot;https://images.example.com/large.jpg&quot;:[1000,1000]}}" />
            </body></html>"#
        )
    }

    #[test]
    fn a_product_page_reads_what_it_states_and_its_detail_rows() {
        let page = read(
            &page("B000000001", Some("149.95"), "In Stock"),
            &Asin::new("B000000001"),
            "product",
        )
        .unwrap()
        .unwrap();

        assert_eq!(
            page.product(&Asin::new("B000000001")).title(),
            "Big white floor lamp"
        );
        assert_eq!(
            page.product(&Asin::new("B000000001")).price(),
            Aed::new(149, 95)
        );
        assert_eq!(
            page.description(),
            "Bright\n\nA lamp that stands on the floor."
        );
        assert_eq!(page.details().get("Brand").map(String::as_str), Some("Big"));
        assert_eq!(
            page.details().get("Colour").map(String::as_str),
            Some("White")
        );
        assert_eq!(
            page.details().get("Rating").map(String::as_str),
            Some("4.6 out of 5, 1,204 ratings")
        );
        assert_eq!(
            page.photos(),
            [
                "https://images.example.com/1.jpg",
                "https://images.example.com/large.jpg",
                "https://images.example.com/small.jpg"
            ]
        );
    }

    #[test]
    fn a_page_that_names_another_asin_is_not_this_product() {
        let product = read(
            &page("B000000002", Some("149.95"), "In Stock"),
            &Asin::new("B000000001"),
            "product",
        )
        .unwrap();

        assert_eq!(product, None);
    }

    #[test]
    fn a_sold_out_product_has_no_page_but_an_unexplained_absence_is_changed() {
        let sold_out = read(
            &page("B000000001", None, "Currently unavailable"),
            &Asin::new("B000000001"),
            "product",
        )
        .unwrap();
        let changed = read(
            &page("B000000001", None, "In Stock"),
            &Asin::new("B000000001"),
            "product",
        );

        assert_eq!(sold_out, None);
        assert!(matches!(changed, Err(Mismatch { .. })));
    }
}
