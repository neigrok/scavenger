use used_cars_domain::catalogue::Catalogue;

pub fn reference(catalogue: &Catalogue) -> String {
    let cities = catalogue
        .cities()
        .iter()
        .map(|(slug, name)| format!("{slug} ({name})"))
        .collect::<Vec<_>>()
        .join(", ");

    let bodies = catalogue
        .bodies()
        .iter()
        .map(|(slug, name)| format!("{slug} ({name})"))
        .collect::<Vec<_>>()
        .join(", ");

    let makes = catalogue
        .makes()
        .iter()
        .map(|(slug, make)| {
            let models = make
                .models()
                .iter()
                .map(|(model, name)| format!("{model} ({name})"))
                .collect::<Vec<_>>()
                .join(", ");

            format!("{slug} ({}): {models}", make.name())
        })
        .collect::<Vec<_>>()
        .join("\n");

    format!("cities: {cities}\nbodies: {bodies}\ntransmissions: automatic, manual\nmakes:\n{makes}")
}
