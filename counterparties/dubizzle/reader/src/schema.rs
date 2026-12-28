use dubizzle_domain::filters::car::{Seller, Specs};
use dubizzle_domain::filters::goods::{Age, Condition, Usage};
use dubizzle_domain::filters::home::{Completion, Furnishing, HomeKind, Lister};
use dubizzle_domain::filters::limits::Choice;
use dubizzle_domain::filters::vehicle::{Body, Colour, Fuel, Seats, Transmission};
use dubizzle_domain::search::{Emirate, Section};
use serde_json::{Map, Value, json};

pub fn answer_schema() -> Value {
    let motors = SearchSchema::new(&[Section::Motors])
        .with_choices::<Body>("bodies")
        .with_bounds("year")
        .with_bounds("km")
        .with_choices::<Specs>("specs")
        .with_choices::<Transmission>("transmissions")
        .with_choices::<Fuel>("fuels")
        .with_choices::<Seats>("seats")
        .with_choices::<Colour>("colours")
        .with_choices::<Seller>("sellers");
    let rental_cars = SearchSchema::new(&[Section::RentalCars])
        .with_choices::<Body>("bodies")
        .with_bounds("year")
        .with_choices::<Transmission>("transmissions")
        .with_choices::<Fuel>("fuels")
        .with_choices::<Seats>("seats")
        .with_choices::<Colour>("colours");
    let property = SearchSchema::new(&[Section::PropertyForRent, Section::PropertyForSale])
        .with_choices::<HomeKind>("kinds")
        .with_bounds("bedrooms")
        .with_bounds("bathrooms")
        .with_bounds("size_sqft")
        .with_choices::<Furnishing>("furnishings")
        .with_choices::<Completion>("completions")
        .with_choices::<Lister>("listers");
    let classifieds = SearchSchema::new(&[Section::Classifieds])
        .with_choices::<Usage>("usages")
        .with_choices::<Age>("ages")
        .with_choices::<Condition>("conditions");
    let searches = [motors, rental_cars, property, classifieds].map(SearchSchema::written);

    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["outcome", "reason", "searches", "caveats"],
        "properties": {
            "outcome": { "type": "string", "enum": ["search", "unservable"] },
            "reason": { "type": ["string", "null"] },
            "searches": { "type": "array", "items": { "anyOf": searches } },
            "caveats": { "type": "array", "items": { "type": "string" } },
        },
    })
}

// a search in one section, with that section's filters and no other's
struct SearchSchema {
    properties: Map<String, Value>,
}

impl SearchSchema {
    fn new(sections: &[Section]) -> Self {
        let sections = sections.iter().map(|section| section.slug()).collect::<Vec<_>>();
        let emirates = Emirate::all().map(Emirate::slug);

        Self {
            properties: Map::from_iter([
                (
                    "section".to_owned(),
                    json!({ "type": "string", "enum": sections }),
                ),
                ("words".to_owned(), json!({ "type": "string" })),
                (
                    "max_price_aed".to_owned(),
                    json!({ "type": ["integer", "null"] }),
                ),
                // an enum takes one type: the API refuses it beside null, so null is its own branch
                (
                    "emirate".to_owned(),
                    json!({ "anyOf": [{ "type": "string", "enum": emirates }, { "type": "null" }] }),
                ),
            ]),
        }
    }

    fn with_choices<T: Choice>(mut self, name: &str) -> Self {
        let names = T::all().iter().map(|choice| choice.name()).collect::<Vec<_>>();
        let choices = json!({ "type": "array", "items": { "type": "string", "enum": names } });

        self.properties.insert(name.to_owned(), choices);
        self
    }

    fn with_bounds(mut self, name: &str) -> Self {
        for end in ["min", "max"] {
            self.properties.insert(
                format!("{name}_{end}"),
                json!({ "type": ["integer", "null"] }),
            );
        }

        self
    }

    fn written(self) -> Value {
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": self.properties.keys().collect::<Vec<_>>(),
            "properties": self.properties,
        })
    }
}
