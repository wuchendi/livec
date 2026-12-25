-- Hosted PostgreSQL may expose tables through a data API; without policies only the owner has access.
ALTER TABLE rooms ENABLE ROW LEVEL SECURITY;
ALTER TABLE broadcasts ENABLE ROW LEVEL SECURITY;
ALTER TABLE whip_credentials ENABLE ROW LEVEL SECURITY;
