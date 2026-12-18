use async_trait::async_trait;
use web::client::{Api, ClientError, Files, Image, Request, Response};
use web::impersonating::{Client, Profile};

// a road is a client that presents one browser profile: its TLS hello, its HTTP/2 settings and its headers. A
// site reads through whichever road is welcome now, and moves to the next when one is challenged
#[async_trait]
pub trait Road: Send + Sync {
    fn profile(&self) -> Profile;

    async fn send(&self, request: Request) -> Result<Response, ClientError>;

    async fn fetch(&self, url: &str) -> Result<Image, ClientError>;
}

#[async_trait]
impl Road for Client {
    fn profile(&self) -> Profile {
        Client::profile(self)
    }

    async fn send(&self, request: Request) -> Result<Response, ClientError> {
        Api::send(self, request).await
    }

    async fn fetch(&self, url: &str) -> Result<Image, ClientError> {
        Files::fetch(self, url).await
    }
}
