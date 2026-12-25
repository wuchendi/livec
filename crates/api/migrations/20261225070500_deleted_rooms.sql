-- Deleted rooms keep their row because broadcasts refer to them
ALTER TABLE rooms ADD COLUMN deleted_at timestamptz;
