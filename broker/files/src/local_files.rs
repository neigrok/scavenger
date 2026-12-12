use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use broker_actions::files::{ByteSource, ByteSourceError, FileStore, FileStoreError, NewFile};
use broker_domain::order::{OrderId, SlotNumber};
use broker_domain::slot::{FileId, FileKey};
use bytes::{Bytes, BytesMut};
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

pub trait FreeSpace: Send + Sync {
    fn bytes_free(&self, root: &Path) -> Result<u64, FileStoreError>;
}

pub struct VolumeFreeSpace;

pub struct LocalFiles {
    root: PathBuf,
    floor: u64,
    free_space: Arc<dyn FreeSpace>,
}

struct LocalStoredFile {
    file: File,
}

struct LocalNewFile {
    file: File,
    incoming: PathBuf,
    destination: PathBuf,
    root: PathBuf,
    floor: u64,
    free_space: Arc<dyn FreeSpace>,
}

impl FreeSpace for VolumeFreeSpace {
    fn bytes_free(&self, root: &Path) -> Result<u64, FileStoreError> {
        let stats = rustix::fs::statvfs(root).map_err(std::io::Error::from)?;

        Ok(stats.f_bavail.saturating_mul(stats.f_frsize))
    }
}

impl LocalFiles {
    pub async fn new(
        root: PathBuf,
        floor: u64,
        free_space: Arc<dyn FreeSpace>,
    ) -> Result<Self, FileStoreError> {
        let incoming = root.join("incoming");
        match fs::remove_dir_all(&incoming).await {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }

        fs::create_dir_all(&incoming).await?;
        fs::create_dir_all(root.join("files")).await?;

        Ok(Self {
            root,
            floor,
            free_space,
        })
    }

    fn destination(&self, key: FileKey) -> PathBuf {
        self.root
            .join("files")
            .join(key.order_id().value().to_string())
            .join(key.n().value().to_string())
            .join(key.file_id().value().to_string())
    }
}

#[async_trait]
impl FileStore for LocalFiles {
    async fn create(&self, key: FileKey) -> Result<Box<dyn NewFile>, FileStoreError> {
        let free = self.free_space.bytes_free(&self.root)?;
        if free < self.floor {
            return Err(FileStoreError::Full {
                free,
                floor: self.floor,
            });
        }

        let incoming = self.root.join("incoming").join(Uuid::new_v4().to_string());
        let file = File::create_new(&incoming).await?;

        Ok(Box::new(LocalNewFile {
            file,
            incoming,
            destination: self.destination(key),
            root: self.root.clone(),
            floor: self.floor,
            free_space: self.free_space.clone(),
        }))
    }

    async fn open(&self, key: FileKey) -> Result<Box<dyn ByteSource>, FileStoreError> {
        let file = File::open(self.destination(key)).await?;

        Ok(Box::new(LocalStoredFile { file }))
    }

    async fn delete(&self, key: FileKey) -> Result<(), FileStoreError> {
        let destination = self.destination(key);

        match fs::remove_file(&destination).await {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }

        let slot_folder = destination.parent();
        let order_folder = slot_folder.and_then(Path::parent);
        for folder in [slot_folder, order_folder].into_iter().flatten() {
            if fs::remove_dir(folder).await.is_err() {
                break;
            }
        }

        Ok(())
    }

    async fn keys(&self) -> Result<Vec<FileKey>, FileStoreError> {
        let files = self.root.join("files");
        let mut keys = Vec::new();

        for order in names_in(&files).await? {
            let Ok(order_id) = Uuid::parse_str(&order) else {
                continue;
            };

            for slot in names_in(&files.join(&order)).await? {
                let Ok(n) = slot.parse::<u64>() else {
                    continue;
                };

                for file in names_in(&files.join(&order).join(&slot)).await? {
                    let Ok(file_id) = Uuid::parse_str(&file) else {
                        continue;
                    };

                    let key = FileKey::new(
                        OrderId::new(order_id),
                        SlotNumber::new(n),
                        FileId::new(file_id),
                    );
                    keys.push(key);
                }
            }
        }

        Ok(keys)
    }
}

#[async_trait]
impl ByteSource for LocalStoredFile {
    async fn next_chunk(&mut self) -> Result<Option<Bytes>, ByteSourceError> {
        let mut chunk = BytesMut::with_capacity(64 * 1024);
        let read =
            self.file.read_buf(&mut chunk).await.map_err(|error| ByteSourceError(error.into()))?;
        if read == 0 {
            return Ok(None);
        }

        Ok(Some(chunk.freeze()))
    }
}

#[async_trait]
impl NewFile for LocalNewFile {
    async fn write(&mut self, chunk: &[u8]) -> Result<(), FileStoreError> {
        let free = self.free_space.bytes_free(&self.root)?;
        if free < self.floor.saturating_add(chunk.len() as u64) {
            return Err(FileStoreError::Full {
                free,
                floor: self.floor,
            });
        }

        self.file.write_all(chunk).await?;

        Ok(())
    }

    async fn finish(self: Box<Self>) -> Result<(), FileStoreError> {
        self.file.sync_all().await?;

        let Some(slot_folder) = self.destination.parent() else {
            unreachable!("a file's destination sits in its slot's folder");
        };
        fs::create_dir_all(slot_folder).await?;
        fs::rename(&self.incoming, &self.destination).await?;
        File::open(slot_folder).await?.sync_all().await?;

        Ok(())
    }
}

impl Drop for LocalNewFile {
    fn drop(&mut self) {
        std::fs::remove_file(&self.incoming).ok();
    }
}

async fn names_in(folder: &Path) -> Result<Vec<String>, FileStoreError> {
    let mut entries = match fs::read_dir(folder).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut names = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        names.extend(entry.file_name().to_str().map(str::to_string));
    }

    Ok(names)
}

#[cfg(test)]
mod tests {
    use broker_actions::files::{FileStore, FileStoreError};
    use broker_domain::order::{OrderId, SlotNumber};
    use broker_domain::slot::{FileId, FileKey};
    use uuid::Uuid;

    use std::path::Path;
    use std::sync::Arc;

    use super::{FreeSpace, LocalFiles, VolumeFreeSpace};

    struct SteadyFreeSpace(u64);

    impl FreeSpace for SteadyFreeSpace {
        fn bytes_free(&self, _: &Path) -> Result<u64, FileStoreError> {
            Ok(self.0)
        }
    }

    fn key(file: u128) -> FileKey {
        FileKey::new(
            OrderId::new(Uuid::from_u128(1)),
            SlotNumber::new(7),
            FileId::new(Uuid::from_u128(file)),
        )
    }

    #[tokio::test]
    async fn a_file_is_kept_and_read_back_once_finished_and_a_dropped_one_leaves_nothing() {
        let root = tempfile::tempdir().unwrap();
        let files =
            LocalFiles::new(root.path().to_path_buf(), 0, Arc::new(VolumeFreeSpace)).await.unwrap();

        let mut page = files.create(key(1)).await.unwrap();
        page.write(b"Big ").await.unwrap();
        page.write(b"task").await.unwrap();
        page.finish().await.unwrap();

        let mut photo = files.create(key(2)).await.unwrap();
        photo.write(b"half a photo").await.unwrap();
        drop(photo);

        let mut opened = files.open(key(1)).await.unwrap();
        let mut read = Vec::new();
        while let Some(chunk) = opened.next_chunk().await.unwrap() {
            read.extend_from_slice(&chunk);
        }

        let kept = files.keys().await.unwrap();
        let page_path = root.path().join(
            "files/00000000-0000-0000-0000-000000000001/7/00000000-0000-0000-0000-000000000001",
        );
        let incoming = std::fs::read_dir(root.path().join("incoming")).unwrap().count();
        assert_eq!(kept, [key(1)]);
        assert_eq!(std::fs::read_to_string(page_path).unwrap(), "Big task");
        assert_eq!(read, b"Big task");
        assert_eq!(incoming, 0);

        files.delete(key(1)).await.unwrap();
        files.delete(key(1)).await.unwrap();

        let left = std::fs::read_dir(root.path().join("files")).unwrap().count();
        assert_eq!(files.keys().await.unwrap(), []);
        assert_eq!(left, 0);
    }

    #[tokio::test]
    async fn a_file_that_would_take_the_disk_under_its_floor_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let ten_mib_free = Arc::new(SteadyFreeSpace(10 * 1024 * 1024));
        let floor_above_free = LocalFiles::new(
            root.path().to_path_buf(),
            11 * 1024 * 1024,
            ten_mib_free.clone(),
        )
        .await
        .unwrap();
        let refused_at_start = floor_above_free.create(key(1)).await.err();

        let near_floor = LocalFiles::new(root.path().to_path_buf(), 9 * 1024 * 1024, ten_mib_free)
            .await
            .unwrap();
        let mut file = near_floor.create(key(2)).await.unwrap();
        let refused_while_streaming = file.write(&vec![0; 2 * 1024 * 1024]).await.err();
        drop(file);

        assert!(matches!(
            refused_at_start,
            Some(FileStoreError::Full { .. })
        ));
        assert!(matches!(
            refused_while_streaming,
            Some(FileStoreError::Full { .. })
        ));
        assert_eq!(near_floor.keys().await.unwrap(), []);
    }
}
