use async_trait::async_trait;
use broker_domain::blob::BlobId;
use bytes::Bytes;

#[async_trait]
pub trait FileStore: Send + Sync {
    async fn create(&self, id: BlobId) -> Result<Box<dyn NewFile>, FileStoreError>;

    async fn open(&self, id: BlobId) -> Result<Box<dyn ByteSource>, FileStoreError>;

    async fn delete(&self, id: BlobId) -> Result<(), FileStoreError>;

    async fn ids(&self) -> Result<Vec<BlobId>, FileStoreError>;
}

#[async_trait]
pub trait NewFile: Send {
    async fn write(&mut self, chunk: &[u8]) -> Result<(), FileStoreError>;

    async fn finish(self: Box<Self>) -> Result<(), FileStoreError>;
}

#[async_trait]
pub trait ByteSource: Send {
    async fn next_chunk(&mut self) -> Result<Option<Bytes>, ByteSourceError>;
}

#[derive(Debug, thiserror::Error)]
#[error("the bytes stopped before their end: {0}")]
pub struct ByteSourceError(#[source] pub Box<dyn std::error::Error + Send + Sync>);

#[derive(Debug, thiserror::Error)]
pub enum FileStoreError {
    #[error("only {free} bytes of disk are free, under the floor of {floor}")]
    Full { free: u64, floor: u64 },
    #[error("the file store failed: {0}")]
    Failed(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl From<std::io::Error> for FileStoreError {
    fn from(error: std::io::Error) -> Self {
        FileStoreError::Failed(error.into())
    }
}
