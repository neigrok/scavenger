use async_trait::async_trait;
use broker_domain::order::{OrderId, SlotNumber};
use broker_domain::slot::FileId;

#[async_trait]
pub trait FileStore: Send + Sync {
    async fn create(&self, key: FileKey) -> Result<Box<dyn NewFile>, FileStoreError>;

    async fn delete(&self, key: FileKey) -> Result<(), FileStoreError>;

    async fn keys(&self) -> Result<Vec<FileKey>, FileStoreError>;
}

#[async_trait]
pub trait NewFile: Send {
    async fn write(&mut self, chunk: &[u8]) -> Result<(), FileStoreError>;

    async fn finish(self: Box<Self>) -> Result<(), FileStoreError>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileKey {
    order_id: OrderId,
    n: SlotNumber,
    file_id: FileId,
}

impl FileKey {
    pub fn new(order_id: OrderId, n: SlotNumber, file_id: FileId) -> Self {
        Self {
            order_id,
            n,
            file_id,
        }
    }

    pub fn order_id(&self) -> OrderId {
        self.order_id
    }

    pub fn n(&self) -> SlotNumber {
        self.n
    }

    pub fn file_id(&self) -> FileId {
        self.file_id
    }
}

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
