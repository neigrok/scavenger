use crate::filters::limits::{Choice, Choices};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Usage {
    Never,
    Once,
    Light,
    Normal,
    Heavy,
}

impl Choice for Usage {
    const KIND: &'static str = "usage";

    fn all() -> &'static [Self] {
        &[
            Usage::Never,
            Usage::Once,
            Usage::Light,
            Usage::Normal,
            Usage::Heavy,
        ]
    }

    fn name(self) -> &'static str {
        match self {
            Usage::Never => "Never Used",
            Usage::Once => "Used Once",
            Usage::Light => "Light Usage",
            Usage::Normal => "Normal Usage",
            Usage::Heavy => "Heavy Usage",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Age {
    BrandNew,
    UnderAMonth,
    UnderSixMonths,
    UnderAYear,
    UnderTwoYears,
    UnderFiveYears,
    UnderTenYears,
    TenYearsAndMore,
}

impl Choice for Age {
    const KIND: &'static str = "age";

    fn all() -> &'static [Self] {
        &[
            Age::BrandNew,
            Age::UnderAMonth,
            Age::UnderSixMonths,
            Age::UnderAYear,
            Age::UnderTwoYears,
            Age::UnderFiveYears,
            Age::UnderTenYears,
            Age::TenYearsAndMore,
        ]
    }

    fn name(self) -> &'static str {
        match self {
            Age::BrandNew => "Brand New",
            Age::UnderAMonth => "0-1 month",
            Age::UnderSixMonths => "1-6 months",
            Age::UnderAYear => "6-12 months",
            Age::UnderTwoYears => "1-2 years",
            Age::UnderFiveYears => "2-5 years",
            Age::UnderTenYears => "5-10 years",
            Age::TenYearsAndMore => "10+ years",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Condition {
    Flawless,
    Excellent,
    Good,
    Average,
    Poor,
}

impl Choice for Condition {
    const KIND: &'static str = "condition";

    fn all() -> &'static [Self] {
        &[
            Condition::Flawless,
            Condition::Excellent,
            Condition::Good,
            Condition::Average,
            Condition::Poor,
        ]
    }

    fn name(self) -> &'static str {
        match self {
            Condition::Flawless => "Flawless",
            Condition::Excellent => "Excellent",
            Condition::Good => "Good",
            Condition::Average => "Average",
            Condition::Poor => "Poor",
        }
    }
}

// what a thing in Classifieds is held to. Not every kind of thing there is told by these, and one that isn't is let through
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GoodsFilters {
    usages: Choices<Usage>,
    ages: Choices<Age>,
    conditions: Choices<Condition>,
}

impl GoodsFilters {
    pub fn any() -> Self {
        Self {
            usages: Choices::any(),
            ages: Choices::any(),
            conditions: Choices::any(),
        }
    }

    pub fn with_usages(self, usages: Choices<Usage>) -> Self {
        Self { usages, ..self }
    }

    pub fn with_ages(self, ages: Choices<Age>) -> Self {
        Self { ages, ..self }
    }

    pub fn with_conditions(self, conditions: Choices<Condition>) -> Self {
        Self { conditions, ..self }
    }

    pub fn usages(&self) -> &Choices<Usage> {
        &self.usages
    }

    pub fn ages(&self) -> &Choices<Age> {
        &self.ages
    }

    pub fn conditions(&self) -> &Choices<Condition> {
        &self.conditions
    }

    // Never Used or Used Once; aged 1-2 years; Flawless condition
    pub fn describe(&self) -> Vec<String> {
        [
            self.usages.describe(),
            self.ages.describe().map(|ages| format!("aged {ages}")),
            self.conditions.describe().map(|conditions| format!("{conditions} condition")),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}
