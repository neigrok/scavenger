use used_cars_domain::ad::Ad;

// a page of ads as CarSwitch lists them, whatever it was asked for
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    ads: Vec<Ad>,
    last_page: Option<u16>,
    total: Option<u32>,
}

impl Listing {
    pub fn new(ads: Vec<Ad>, last_page: Option<u16>, total: Option<u32>) -> Self {
        Self {
            ads,
            last_page,
            total,
        }
    }

    pub fn ads(&self) -> &[Ad] {
        &self.ads
    }

    pub fn last_page(&self) -> Option<u16> {
        self.last_page
    }

    pub fn total(&self) -> Option<u32> {
        self.total
    }
}
