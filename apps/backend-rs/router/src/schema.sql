-- The AI-Router's database: the one schema this build has (router.db).
-- Nothing carries a file across a change of it: `db::open` stops on a file
-- made with another schema, and the operator deletes it (ai-router-2026-11-01.md
-- section 5). The tokens, the endpoint table and the bundles live here and
-- not in the TOML file: the admin CLI writes them while the server runs.

-- An access token. The token itself is never kept, only the SHA-256 of it;
-- `id` is what the CLI names it by. A revoked token stays as a row, so the
-- list says what was revoked and when.
CREATE TABLE tokens (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    hash       TEXT NOT NULL UNIQUE,
    -- The token's `Policy`, as JSON.
    policy     TEXT NOT NULL,
    -- Milliseconds since the epoch.
    created_at INTEGER NOT NULL,
    revoked_at INTEGER
) WITHOUT ROWID;

-- A name is the operator's handle on a token: one live token has it.
CREATE UNIQUE INDEX tokens_live_name ON tokens(name) WHERE revoked_at IS NULL;

-- The endpoint table (`rag_core::config::AiEndpoint` rows), in the order the
-- operator wrote them. `body` is the whole row as JSON, key included; the
-- other columns are copies the queries use.
CREATE TABLE endpoints (
    position INTEGER PRIMARY KEY,
    id       TEXT NOT NULL UNIQUE,
    service  TEXT NOT NULL,
    url      TEXT NOT NULL,
    body     TEXT NOT NULL
);

-- A bundle (`rag_core::llm_bundles::ModelBundle`): LLM rows the admin declares
-- to be the same model, shown under one name. `members` is a JSON array of
-- endpoint ids, in the order they are tried.
CREATE TABLE bundles (
    id      TEXT PRIMARY KEY,
    label   TEXT,
    members TEXT NOT NULL
) WITHOUT ROWID;
