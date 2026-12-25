CREATE TABLE sessions (
    token_hash bytea PRIMARY KEY,
    username text NOT NULL,
    expires_at timestamptz NOT NULL
);

-- Texts are copies, so entries still read well after a room or guest changes
CREATE TABLE audit_log (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now(),
    actor text NOT NULL,
    action text NOT NULL,
    room text,
    detail jsonb
);

ALTER TABLE sessions ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_log ENABLE ROW LEVEL SECURITY;
