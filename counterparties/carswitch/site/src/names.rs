use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use used_cars_domain::catalogue::{MakeSlug, ModelSlug};

#[derive(Debug, Default)]
pub struct Names {
    makes: Mutex<BTreeMap<MakeSlug, String>>,
    models: Mutex<BTreeMap<(MakeSlug, ModelSlug), String>>,
}

impl Names {
    pub fn learn_make(&self, make: &MakeSlug, name: &str) {
        self.makes().entry(make.clone()).or_insert_with(|| name.to_owned());
    }

    pub fn learn_model(&self, make: &MakeSlug, model: &ModelSlug, name: &str) {
        self.models().entry((make.clone(), model.clone())).or_insert_with(|| name.to_owned());
    }

    pub fn make(&self, make: &MakeSlug) -> Option<String> {
        self.makes().get(make).cloned()
    }

    pub fn model(&self, make: &MakeSlug, model: &ModelSlug) -> Option<String> {
        self.models().get(&(make.clone(), model.clone())).cloned()
    }

    fn makes(&self) -> MutexGuard<'_, BTreeMap<MakeSlug, String>> {
        self.makes.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn models(&self) -> MutexGuard<'_, BTreeMap<(MakeSlug, ModelSlug), String>> {
        self.models.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub fn written(slug: &str) -> String {
    slug.split('-')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = word.chars();
            match letters.next() {
                Some(first) => first.to_uppercase().chain(letters).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_learned_from_an_ad_is_kept_as_carswitch_writes_it() {
        let names = Names::default();
        let make = MakeSlug::new("lexus").unwrap();
        let model = ModelSlug::new("gx460").unwrap();

        names.learn_make(&make, "Lexus");
        names.learn_model(&make, &model, "GX460");

        assert_eq!(names.make(&make).as_deref(), Some("Lexus"));
        assert_eq!(names.model(&make, &model).as_deref(), Some("GX460"));
    }

    #[test]
    fn a_slug_no_ad_has_named_yet_is_written_as_words() {
        assert_eq!(written("mercedes-benz"), "Mercedes Benz");
        assert_eq!(written("3-series"), "3 Series");
    }
}
