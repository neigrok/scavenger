use std::collections::{BTreeMap, BTreeSet};

use scraper::Html;
use serde_json::Value;
use used_cars_domain::catalogue::{BodySlug, Catalogue, CitySlug, Make, MakeSlug, ModelSlug};

use crate::names::{Names, written};
use crate::pages::document::selector;
use carswitch_domain::market::MARKET;
use web::Mismatch;
use web::flight::Rows;

const ALL_CITIES: &str = "uae";

pub fn read(sitemap: &str, search: &str, names: &Names, url: &str) -> Result<Catalogue, Mismatch> {
    let lined = landings(sitemap, url)?;
    let page = Html::parse_document(search);

    let cities = cities(&page, url)?;
    let bodies = bodies(search, &lined.bodies);

    let makes = lined
        .makes
        .into_iter()
        .map(|(make, models)| {
            let name = names.make(&make).unwrap_or_else(|| written(make.as_str()));

            let models = models
                .into_iter()
                .map(|model| {
                    let name =
                        names.model(&make, &model).unwrap_or_else(|| written(model.as_str()));

                    (model, name)
                })
                .collect();

            (make, Make::new(name, models))
        })
        .collect();

    Ok(Catalogue::new(MARKET, cities, makes, bodies))
}

struct Landings {
    makes: BTreeMap<MakeSlug, BTreeSet<ModelSlug>>,
    bodies: BTreeSet<BodySlug>,
}

fn landings(sitemap: &str, url: &str) -> Result<Landings, Mismatch> {
    let mut makes: BTreeMap<MakeSlug, BTreeSet<ModelSlug>> = BTreeMap::new();
    let mut bodies = BTreeSet::new();

    for landing in locations(sitemap) {
        let Url { city, path } = Url::of(&landing);

        if city != ALL_CITIES {
            continue;
        }

        match path.as_slice() {
            [slug] if slug.ends_with("-for-sale-in-uae") => {
                let body = slug.trim_end_matches("-for-sale-in-uae");
                let body =
                    BodySlug::new(body).map_err(|error| Mismatch::new(url, error.to_string()))?;

                bodies.insert(body);
            }
            [make] => {
                let make =
                    MakeSlug::new(make).map_err(|error| Mismatch::new(url, error.to_string()))?;

                makes.entry(make).or_default();
            }
            [make, model] => {
                let make =
                    MakeSlug::new(make).map_err(|error| Mismatch::new(url, error.to_string()))?;
                let model =
                    ModelSlug::new(model).map_err(|error| Mismatch::new(url, error.to_string()))?;

                makes.entry(make).or_default().insert(model);
            }
            _ => {}
        }
    }

    // a landing with no model under it is not a make
    makes.retain(|_, models| !models.is_empty());

    Ok(Landings { makes, bodies })
}

struct Url {
    city: String,
    path: Vec<String>,
}

impl Url {
    fn of(address: &str) -> Self {
        let mut parts = address
            .split("carswitch.com")
            .nth(1)
            .unwrap_or(address)
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();

        let city = if parts.is_empty() {
            String::new()
        } else {
            parts.remove(0)
        };

        // every landing starts with the city, then its own kind
        let path = match parts.first().map(String::as_str) {
            Some("used-cars") => parts.split_off(1),
            _ => Vec::new(),
        };

        Self { city, path }
    }
}

fn locations(sitemap: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = sitemap;

    while let Some(start) = rest.find("<loc>") {
        let after = &rest[start + "<loc>".len()..];

        let Some(end) = after.find("</loc>") else {
            break;
        };

        found.push(after[..end].trim().to_owned());
        rest = &after[end + "</loc>".len()..];
    }

    found
}

fn cities(page: &Html, url: &str) -> Result<BTreeMap<CitySlug, String>, Mismatch> {
    let anchors = selector("a[href]", url)?;
    let mut cities = BTreeMap::new();

    for anchor in page.select(&anchors) {
        let Some(href) = anchor.value().attr("href") else {
            continue;
        };

        let Some(city) = city_of(href) else {
            continue;
        };

        let name = anchor.text().collect::<String>();
        let name = name.trim().trim_start_matches("Used cars in ").trim();

        if name.is_empty() {
            continue;
        }

        cities.entry(city).or_insert_with(|| name.to_owned());
    }

    Ok(cities)
}

fn city_of(href: &str) -> Option<CitySlug> {
    let path = href.split(['?', '#']).next()?;
    let parts = path.split('/').filter(|part| !part.is_empty()).collect::<Vec<_>>();

    let [city, "used-cars", "search"] = parts.as_slice() else {
        return None;
    };

    if *city == ALL_CITIES {
        return None;
    }

    CitySlug::new(city).ok()
}

fn bodies(search: &str, landings: &BTreeSet<BodySlug>) -> BTreeMap<BodySlug, String> {
    let labels = Rows::new(search).resolved().find_map(|value| labelled(&value, "body_types"));
    let mut bodies = BTreeMap::new();

    for slug in landings {
        let name = labels.as_ref().and_then(|labels| labels[slug.as_str()].as_str());

        if let Some(name) = name {
            bodies.insert(slug.clone(), name.to_owned());
        }
    }

    bodies
}

fn labelled(value: &Value, key: &str) -> Option<Value> {
    match value {
        Value::Object(map) => {
            if let Some(labelled) = map.get(key).and_then(Value::as_object)
                && labelled.values().all(Value::is_string)
            {
                return Some(Value::Object(labelled.clone()));
            }

            map.values().find_map(|child| labelled(child, key))
        }
        Value::Array(items) => items.iter().find_map(|item| labelled(item, key)),
        Value::Bool(_) | Value::Null | Value::Number(_) | Value::String(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITEMAP: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<urlset>
<url><loc>https://carswitch.com/uae/used-cars/search</loc></url>
<url><loc>https://carswitch.com/uae/used-cars/suv-for-sale-in-uae</loc></url>
<url><loc>https://carswitch.com/uae/used-cars/sedan-for-sale-in-uae</loc></url>
<url><loc>https://carswitch.com/uae/used-cars/under-15000-for-sale-in-uae</loc></url>
<url><loc>https://carswitch.com/uae/used-cars/toyota</loc></url>
<url><loc>https://carswitch.com/uae/used-cars/toyota/camry</loc></url>
<url><loc>https://carswitch.com/uae/used-cars/cars-on-installments</loc></url>
<url><loc>https://carswitch.com/dubai/used-cars/search</loc></url>
</urlset>"#;

    fn search() -> String {
        let rows = r#"{"body_types":{"suv":"SUV","sedan":"Sedan","van":"Van"}}"#;
        let pushed = serde_json::to_string(&format!("1:{rows}\n")).unwrap_or_default();

        format!(
            r#"<html><body>
            <a href="/abudhabi/used-cars/search">Used cars in Abu Dhabi</a>
            <a href="/dubai/used-cars/search">Used cars in Dubai</a>
            <a href="/uae/used-cars/search">Used cars in UAE</a>
            <script>self.__next_f.push([1,{pushed}])</script>
            </body></html>"#
        )
    }

    #[test]
    fn the_catalogue_is_the_slugs_carswitch_lists_by() {
        let catalogue = read(SITEMAP, &search(), &Names::default(), "sitemap").unwrap();

        let cities = catalogue.cities().values().cloned().collect::<Vec<_>>();
        let makes = catalogue.makes().keys().map(|make| make.as_str()).collect::<Vec<_>>();
        let models = catalogue
            .makes()
            .values()
            .flat_map(|make| make.models().keys())
            .map(|model| model.as_str())
            .collect::<Vec<_>>();
        let bodies = catalogue.bodies().values().cloned().collect::<Vec<_>>();

        assert_eq!(cities, ["Abu Dhabi", "Dubai"]);
        assert_eq!(makes, ["toyota"]);
        assert_eq!(models, ["camry"]);
        assert_eq!(bodies, ["Sedan", "SUV"]);
    }

    #[test]
    fn a_model_no_ad_has_named_yet_is_written_as_words() {
        let catalogue = read(SITEMAP, &search(), &Names::default(), "sitemap").unwrap();
        let make = MakeSlug::new("toyota").unwrap();
        let model = ModelSlug::new("camry").unwrap();

        assert_eq!(catalogue.model_name(&make, &model), Some("Camry"));
    }
}
