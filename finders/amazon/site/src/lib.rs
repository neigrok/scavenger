use amazon_actions::site::{Photo, Site, SiteError};
use amazon_domain::product::{Asin, Product, ProductPage};
use amazon_domain::search::Search;
use async_trait::async_trait;

// the client: amazon.ae's answers, fetched and read into the domain
#[derive(Default)]
pub struct AmazonSite;

impl AmazonSite {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Site for AmazonSite {
    async fn search(&self, _search: &Search) -> Result<Vec<Product>, SiteError> {
        todo!("the first page of what Amazon lists for the search")
    }

    async fn product(&self, _asin: &Asin) -> Result<Option<ProductPage>, SiteError> {
        todo!("the product's own page, or None when it can't be bought now")
    }

    async fn photo(&self, _url: &str) -> Result<Photo, SiteError> {
        todo!("the photo's bytes and media type")
    }
}
