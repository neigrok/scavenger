use std::collections::BTreeSet;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FilterError {
    #[error("the {kind} \"{name}\", which Dubizzle doesn't list")]
    Unlisted { kind: &'static str, name: String },
    #[error("the {kind} from {min} to {max}, which nothing fits")]
    Crossed {
        kind: &'static str,
        min: u32,
        max: u32,
    },
}

// what a seller picks from one of Dubizzle's lists, and seldom writes
pub trait Choice: Copy + Ord + 'static {
    const KIND: &'static str;

    fn all() -> &'static [Self];

    // as Dubizzle lists it
    fn name(self) -> &'static str;
}

// those of one list that will do; none when any will
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Choices<T: Choice> {
    chosen: BTreeSet<T>,
}

impl<T: Choice> Choices<T> {
    pub fn new(chosen: &[T]) -> Self {
        Self {
            chosen: chosen.iter().copied().collect(),
        }
    }

    pub fn any() -> Self {
        Self::new(&[])
    }

    pub fn named(names: &[String]) -> Result<Self, FilterError> {
        let chosen = names.iter().map(|name| {
            let listed = T::all().iter().copied().find(|choice| choice.name() == name);

            listed.ok_or_else(|| FilterError::Unlisted {
                kind: T::KIND,
                name: name.clone(),
            })
        });

        Ok(Self {
            chosen: chosen.collect::<Result<_, _>>()?,
        })
    }

    pub fn is_any(&self) -> bool {
        self.chosen.is_empty()
    }

    pub fn chosen(&self) -> &BTreeSet<T> {
        &self.chosen
    }

    pub fn names(&self) -> Vec<String> {
        self.chosen.iter().map(|choice| choice.name().to_owned()).collect()
    }

    // Sedan or Hatchback
    pub fn describe(&self) -> Option<String> {
        (!self.is_any()).then(|| self.names().join(" or "))
    }
}

// a number a thing has, by which Dubizzle filters
pub trait Figure: Copy + Ord + fmt::Display {
    const KIND: &'static str;

    fn new(value: u32) -> Self;

    fn value(self) -> u32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Bounds<T: Figure> {
    min: Option<T>,
    max: Option<T>,
}

impl<T: Figure> Bounds<T> {
    pub fn new(min: Option<u32>, max: Option<u32>) -> Result<Self, FilterError> {
        if let (Some(min), Some(max)) = (min, max)
            && min > max
        {
            return Err(FilterError::Crossed {
                kind: T::KIND,
                min,
                max,
            });
        }

        Ok(Self {
            min: min.map(T::new),
            max: max.map(T::new),
        })
    }

    pub fn any() -> Self {
        Self {
            min: None,
            max: None,
        }
    }

    pub fn min(&self) -> Option<T> {
        self.min
    }

    pub fn max(&self) -> Option<T> {
        self.max
    }

    // 2020 to 2022; from 2021; up to 90,000 km
    pub fn describe(&self) -> Option<String> {
        match (self.min, self.max) {
            (Some(min), Some(max)) if min == max => Some(min.to_string()),
            (Some(min), Some(max)) => Some(format!("{min} to {max}")),
            (Some(min), None) => Some(format!("from {min}")),
            (None, Some(max)) => Some(format!("up to {max}")),
            (None, None) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filters::vehicle::{Fuel, Year};

    #[test]
    fn what_dubizzle_cant_filter_by_is_refused_in_the_words_it_was_asked_in() {
        let unlisted = Choices::<Fuel>::named(&["Petrol".to_owned(), "Steam".to_owned()]);
        let crossed = Bounds::<Year>::new(Some(2022), Some(2020));

        assert_eq!(
            unlisted.unwrap_err().to_string(),
            "the fuel \"Steam\", which Dubizzle doesn't list"
        );
        assert_eq!(
            crossed.unwrap_err().to_string(),
            "the year from 2022 to 2020, which nothing fits"
        );
    }
}
