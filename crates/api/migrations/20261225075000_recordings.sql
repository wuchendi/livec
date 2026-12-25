-- The result of recording a broadcast; a row appears when its files were processed
CREATE TABLE recordings (
    broadcast_id uuid PRIMARY KEY REFERENCES broadcasts (id),
    status text NOT NULL CHECK (status IN ('ready', 'failed')),
    duration_ms bigint NOT NULL,
    size_bytes bigint NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz
);
ALTER TABLE recordings ENABLE ROW LEVEL SECURITY;
