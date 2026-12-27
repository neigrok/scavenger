-- Bytes are kept once, however many files hold them. The file store knows them by their id alone; the hash is only ever
-- in here. A blob its last file let go of is deleted by the tick: first its row, then its bytes.
CREATE TABLE blobs (
    id uuid PRIMARY KEY,
    sha256 text NOT NULL UNIQUE CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    size bigint NOT NULL CHECK (size >= 0),
    let_go_at timestamptz
);

-- of the files with the same bytes the first one's are kept, under its id
INSERT INTO blobs (id, sha256, size)
SELECT DISTINCT ON (sha256) file_id, sha256, size
FROM slot_files WHERE discarded_at IS NULL
ORDER BY sha256, uploaded_at, file_id;

DELETE FROM slot_files WHERE discarded_at IS NOT NULL;

-- fingerprint: what the counterparty knows the file by before it has it, such as the hash of a photo's address
ALTER TABLE slot_files
    ADD COLUMN blob_id uuid REFERENCES blobs (id),
    ADD COLUMN fingerprint text CHECK (fingerprint ~ '^[0-9a-f]{64}$');

UPDATE slot_files SET blob_id = blobs.id FROM blobs WHERE blobs.sha256 = slot_files.sha256;

DROP INDEX slot_files_by_name;
DROP INDEX slot_files_discarded;

ALTER TABLE slot_files
    ALTER COLUMN blob_id SET NOT NULL,
    DROP COLUMN sha256,
    DROP COLUMN size,
    DROP COLUMN discarded_at;

CREATE UNIQUE INDEX slot_files_by_name ON slot_files (order_id, n, folded_name);
CREATE INDEX slot_files_by_blob ON slot_files (blob_id);
CREATE INDEX slot_files_by_fingerprint ON slot_files (fingerprint) WHERE fingerprint IS NOT NULL;
CREATE INDEX blobs_let_go ON blobs (let_go_at) WHERE let_go_at IS NOT NULL;

-- what the counterparty knows the whole finding by, such as the hash of the ad's line in a list
ALTER TABLE slots
    ADD COLUMN fingerprint text CHECK (fingerprint ~ '^[0-9a-f]{64}$'),
    ADD CHECK (state = 'ready' OR fingerprint IS NULL);

CREATE INDEX findings_by_fingerprint ON slots (holder, fingerprint, posted_seq) WHERE fingerprint IS NOT NULL;
