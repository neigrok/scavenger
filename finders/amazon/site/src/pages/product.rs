use std::collections::BTreeMap;

use amazon_domain::product::{Asin, ProductPage};
use scraper::{ElementRef, Html};
use serde::Deserialize;
use web::Mismatch;

use crate::pages::search::{selector, shown_price, shown_text};

// one photo of the page's gallery, which Amazon keeps at several sizes
#[derive(Deserialize)]
struct GalleryPhoto {
    #[serde(rename = "hiRes")]
    largest: Option<String>,
    large: Option<String>,
}

pub fn read(html: &str, asin: &Asin, url: &str) -> Result<Option<ProductPage>, Mismatch> {
    let page = Html::parse_document(html);

    let Some(title) = text(&page, "#productTitle", url)? else {
        return Err(Mismatch::new(url, "the product's title"));
    };

    if named_asin(&page, url)?.is_some_and(|named| named != asin.as_str()) {
        return Ok(None);
    }

    if out_of_stock(&page, url)? {
        return Ok(None);
    }

    // what is paid for the main offer. Any other price near it is the list price, struck through, the price of a
    // unit, or another offer's
    let to_pay = selector(".priceToPay, .apex-pricetopay-value", url)?;
    let price =
        page.select(&to_pay).next().map(|price| shown_price(price, url)).transpose()?.flatten();

    let Some(price) = price else {
        return Err(Mismatch::new(url, "the product's price"));
    };

    Ok(Some(ProductPage::new(
        &title,
        price,
        &description(&page, url)?,
        details(&page, url)?,
        photos(html, &page, url)?,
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

fn out_of_stock(page: &Html, url: &str) -> Result<bool, Mismatch> {
    let sold_out = selector("#outOfStockBuyBox, #outOfStock", url)?;

    if page.select(&sold_out).next().is_some() {
        return Ok(true);
    }

    let stock = text(page, "#availability", url)?.unwrap_or_default().to_lowercase();

    Ok(stock.contains("unavailable") || stock.contains("out of stock"))
}

fn description(page: &Html, url: &str) -> Result<String, Mismatch> {
    let bullets = selector("#feature-bullets li span.a-list-item", url)?;
    let bullets = page
        .select(&bullets)
        .map(shown_text)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let paragraph = text(
        page,
        "#productDescription, #bookDescription_feature_div",
        url,
    )?
    .unwrap_or_default();

    Ok([bullets, paragraph]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n"))
}

fn details(page: &Html, url: &str) -> Result<BTreeMap<String, String>, Mismatch> {
    let mut details = BTreeMap::new();

    for (row, label, value) in [
        (
            "#productOverview_feature_div tr",
            "td:first-child",
            "td:last-child",
        ),
        ("table.prodDetTable tr", "th", "td"),
    ] {
        let rows = selector(row, url)?;
        let label = selector(label, url)?;
        let value = selector(value, url)?;

        for row in page.select(&rows) {
            let label = row.select(&label).next().map(shown_text).unwrap_or_default();
            let value = row.select(&value).next().map(shown_text).unwrap_or_default();

            if !label.is_empty() && !value.is_empty() && label != value {
                details.insert(label, value);
            }
        }
    }

    let bullets = selector("#detailBullets_feature_div li", url)?;

    for bullet in page.select(&bullets) {
        let bullet = shown_text(bullet);

        if let Some((label, value)) = bullet.split_once(':') {
            let label = label.trim();
            let value = value.trim();

            if !label.is_empty() && !value.is_empty() {
                details.insert(label.to_owned(), value.to_owned());
            }
        }
    }

    for (label, css) in [
        (
            "Condition",
            "[offer-display-feature-name=\"desktop-usedODF-condition\"] .offer-display-feature-text-message",
        ),
        (
            "Sold by",
            "[offer-display-feature-name=\"desktop-merchant-info\"] .offer-display-feature-text-message",
        ),
        ("Delivery", "#deliveryBlockMessage"),
        ("Stock", "#availability"),
    ] {
        if let Some(value) = text(page, css, url)? {
            details.entry(label.to_owned()).or_insert(value);
        }
    }

    // "Visit the Big Lamps Store", "Brand: Big Lamps", or a book's "by John Doe (Author)"
    if let Some(byline) = text(page, "#bylineInfo", url)? {
        let store = byline.strip_prefix("Visit the ").and_then(|name| name.strip_suffix(" Store"));

        match store.or(byline.strip_prefix("Brand: ")) {
            Some(brand) => details.entry("Brand".to_owned()).or_insert(brand.to_owned()),
            None => details.entry("Byline".to_owned()).or_insert(byline),
        };
    }

    if let Some(rating) = rating(page, url)? {
        details.insert("Rating".to_owned(), rating);
    }

    Ok(details)
}

fn rating(page: &Html, url: &str) -> Result<Option<String>, Mismatch> {
    let stars = selector("#acrPopover", url)?;
    let count = text(page, "#acrCustomerReviewText", url)?;

    let Some(stars) = page.select(&stars).next().and_then(|stars| stars.value().attr("title"))
    else {
        return Ok(None);
    };
    let stars = stars.trim().trim_end_matches(" stars");

    Ok(Some(match count {
        Some(count) => format!("{stars}, {} ratings", count.trim_matches(['(', ')'])),
        None => stars.to_owned(),
    }))
}

// the gallery's own list, which a script of the page holds: each photo once. The page itself shows one photo, at
// many sizes, and the others as thumbnails
fn photos(html: &str, page: &Html, url: &str) -> Result<Vec<String>, Mismatch> {
    let gallery = html
        .split_once("'colorImages'")
        .and_then(|(_, gallery)| gallery.split_once("'initial'"))
        .and_then(|(_, gallery)| gallery.find('[').map(|start| &gallery[start..]))
        .and_then(|gallery| {
            serde_json::Deserializer::from_str(gallery).into_iter::<Vec<GalleryPhoto>>().next()
        });

    if let Some(Ok(gallery)) = gallery {
        return Ok(gallery.into_iter().filter_map(|photo| photo.largest.or(photo.large)).collect());
    }

    let shown = selector("#landingImage", url)?;

    Ok(page
        .select(&shown)
        .next()
        .and_then(|shown| {
            let largest = shown.value().attr("data-old-hires").filter(|url| !url.is_empty());

            largest.or(shown.value().attr("src"))
        })
        .map(str::to_owned)
        .into_iter()
        .collect())
}

fn text(page: &Html, css: &str, url: &str) -> Result<Option<String>, Mismatch> {
    let selector = selector(css, url)?;
    let shown: Option<ElementRef<'_>> = page.select(&selector).next();

    Ok(shown.map(shown_text).filter(|text| !text.is_empty()))
}

#[cfg(test)]
mod tests {
    use amazon_domain::price::Aed;

    use super::*;

    // the parts of a product's page that are read, marked up as amazon.ae marks them
    fn page(asin: &str, prices: &str, stock: &str) -> String {
        format!(
            r#"<html><head>
                <link rel="canonical" href="https://www.amazon.ae/Big-Lamp/dp/{asin}" />
            </head><body>
                <input type="hidden" id="ASIN" name="ASIN" value="{asin}">
                <span id="productTitle"> Big white floor lamp </span>
                <a id="bylineInfo">Visit the Big Lamps Store</a>
                <span id="acrPopover" title="4.6 out of 5 stars"></span>
                <span id="acrCustomerReviewText">(1,204)</span>
                {prices}
                <div id="availability">
                    <span class="primary-availability-message"> {stock} </span>
                    <script type="a-state">{{"isInternal":false}}</script>
                </div>
                <div offer-display-feature-name="desktop-merchant-info">Sold by</div>
                <div offer-display-feature-name="desktop-merchant-info">
                    <a class="offer-display-feature-text-message">John Doe Lamps</a>
                </div>
                <div id="productOverview_feature_div"><table>
                    <tr><td>Colour</td><td>White</td></tr>
                </table></div>
                <div id="feature-bullets"><ul>
                    <li><span class="a-list-item"> Bright </span></li>
                    <li><span class="a-list-item"> Can be dimmed </span></li>
                </ul></div>
                <div id="productDescription"><style>p {{ margin: 0 }}</style>A lamp that stands.</div>
                <table class="a-keyvalue prodDetTable">
                    <tr><th> Item Weight </th><td> &lrm;6.3 Kilograms </td></tr>
                </table>
                <script>
                    var data = {{ 'colorImages': {{ 'initial': A.$.parseJSON('[
                        {{"hiRes":"https://images.example.com/1-large.jpg","large":"https://images.example.com/1.jpg"}},
                        {{"hiRes":null,"large":"https://images.example.com/2.jpg"}}]') }} }};
                </script>
            </body></html>"#
        )
    }

    fn on_sale() -> &'static str {
        r#"<div id="corePriceDisplay_desktop_feature_div">
            <span class="a-price priceToPay apex-pricetopay-value"><span class="a-offscreen"> </span>
                <span class="a-price-symbol">AED</span>
                <span class="a-price-whole">1,149<span class="a-price-decimal">.</span></span>
                <span class="a-price-fraction">95</span></span>
            <span class="a-price a-text-price apex-priceperunit-value"><span class="a-offscreen">AED7.44</span></span>
            <span class="a-price a-text-price apex-basisprice-value"><span class="a-offscreen">AED1,849.00</span></span>
        </div>"#
    }

    #[test]
    fn a_page_is_read_as_it_shows_the_product_at_the_price_that_is_paid() {
        let lamp = Asin::new("B000000001");

        let read = read(&page("B000000001", on_sale(), "In Stock"), &lamp, "product");

        assert_eq!(
            read.unwrap().unwrap(),
            ProductPage::new(
                "Big white floor lamp",
                Aed::new(1149, 95),
                "Bright\nCan be dimmed\n\nA lamp that stands.",
                [
                    ("Brand", "Big Lamps"),
                    ("Colour", "White"),
                    ("Item Weight", "6.3 Kilograms"),
                    ("Rating", "4.6 out of 5, 1,204 ratings"),
                    ("Sold by", "John Doe Lamps"),
                    ("Stock", "In Stock"),
                ]
                .map(|(label, value)| (label.to_owned(), value.to_owned()))
                .into(),
                vec![
                    "https://images.example.com/1-large.jpg".to_owned(),
                    "https://images.example.com/2.jpg".to_owned(),
                ],
            )
        );
    }

    #[test]
    fn a_page_that_names_another_asin_is_not_this_product() {
        let lamp = Asin::new("B000000001");

        let other = read(&page("B000000002", on_sale(), "In Stock"), &lamp, "product");

        assert_eq!(other.unwrap(), None);
    }

    #[test]
    fn a_product_that_cant_be_bought_has_no_page_but_one_unexplained_has_changed() {
        let lamp = Asin::new("B000000001");

        let sold_out = read(
            &page("B000000001", "", "Currently unavailable."),
            &lamp,
            "product",
        );
        let no_price = read(&page("B000000001", "", "In Stock"), &lamp, "product");
        let no_title = read("<html><body>Something new</body></html>", &lamp, "product");

        assert_eq!(sold_out.unwrap(), None);
        assert_eq!(
            [no_price.unwrap_err(), no_title.unwrap_err()],
            [
                Mismatch::new("product", "the product's price"),
                Mismatch::new("product", "the product's title"),
            ]
        );
    }
}
