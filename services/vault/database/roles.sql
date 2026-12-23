-- The database and roles of vault, created by whoever runs PostgreSQL before the first migration:
-- vault keeps its data in a database of its own, which its migrator owns and runs the migrations
-- in, and the application connects as a role that owns nothing and cannot bypass row-level
-- security. The passwords are for a local database that lives only while it runs.
CREATE ROLE aikuora_vault_migrator LOGIN PASSWORD 'aikuora_vault_migrator';
CREATE ROLE aikuora_vault LOGIN PASSWORD 'aikuora_vault' NOSUPERUSER NOBYPASSRLS;
CREATE DATABASE vault OWNER aikuora_vault_migrator;
