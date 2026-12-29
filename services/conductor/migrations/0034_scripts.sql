-- A script an agent wrote is a run, and each tool it calls is a run of its own, asked for once by
-- its place among the script's calls. A run keeps when it ended, so the builder's trace shows how
-- long each took. Only added: earlier runs have neither.
ALTER TABLE run
    ADD COLUMN ended_at timestamptz,
    ADD COLUMN parent_run_id uuid,
    ADD COLUMN parent_call integer CHECK (parent_call BETWEEN 1 AND 200),
    ADD CONSTRAINT run_parent CHECK ((parent_run_id IS NULL) = (parent_call IS NULL)),
    ADD CONSTRAINT run_parent_run
        FOREIGN KEY (project_id, parent_run_id) REFERENCES run (project_id, id);

CREATE UNIQUE INDEX run_parent_call ON run (project_id, parent_run_id, parent_call);

-- The script of a run: its text, which is content of the person it acts for, with its SHA-256; the
-- tools its agent offered it; and what makes it repeat itself when it runs again, fixed when it is
-- first handed out: the time it reads, the seed of its random numbers and the component it runs on.
-- `calls` is how many of its calls its latest attempt asked for. `refused` keeps each call that was
-- refused, by its place, with the SHA-256 of what was asked, when and why, and the tool when it was
-- one offered, so a refused call starts no run and is refused again in a later attempt.
CREATE TABLE script (
    project_id uuid NOT NULL,
    run_id uuid NOT NULL,
    text text NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    tools jsonb NOT NULL,
    unix_seconds bigint,
    seed bytea CHECK (octet_length(seed) = 32),
    component_sha256 text CHECK (component_sha256 ~ '^[0-9a-f]{64}$'),
    calls integer NOT NULL DEFAULT 0 CHECK (calls BETWEEN 0 AND 200),
    refused jsonb NOT NULL DEFAULT '{}',
    PRIMARY KEY (project_id, run_id),
    FOREIGN KEY (project_id, run_id) REFERENCES run (project_id, id)
);

ALTER TABLE script ENABLE ROW LEVEL SECURITY;
ALTER TABLE script FORCE ROW LEVEL SECURITY;

CREATE POLICY script_isolation ON script
    USING (project_id = current_setting('aikuora.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('aikuora.project_id', true)::uuid);

GRANT SELECT, INSERT ON script TO aikuora_conductor;
GRANT UPDATE (unix_seconds, seed, component_sha256, calls, refused) ON script TO aikuora_conductor;

CREATE INDEX script_component_of ON script (project_id, component_sha256);

-- The component a project's waiting scripts began with, by the SHA-256 `conductor` computed of its
-- bytes, so they go on with it after an update of the engine. It is never replaced, and is removed
-- once no unfinished script of the project names it.
CREATE TABLE script_component (
    project_id uuid NOT NULL,
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    bytes bytea NOT NULL,
    PRIMARY KEY (project_id, sha256)
);

ALTER TABLE script_component ENABLE ROW LEVEL SECURITY;
ALTER TABLE script_component FORCE ROW LEVEL SECURITY;

CREATE POLICY script_component_isolation ON script_component
    USING (project_id = current_setting('aikuora.project_id', true)::uuid)
    WITH CHECK (project_id = current_setting('aikuora.project_id', true)::uuid);

GRANT SELECT, INSERT, DELETE ON script_component TO aikuora_conductor;

-- A session's events gain the script an agent wrote and how it ended.
ALTER TABLE session_event
    DROP CONSTRAINT session_event_kind_check,
    ADD CONSTRAINT session_event_kind_check CHECK (
        kind IN ('message', 'answer', 'attempt_dropped', 'tool_call', 'tool_waiting', 'tool_result',
                 'script', 'script_ended', 'turn_ended')
    );

-- An entry about a script's run, or about a run it started, names the script by its SHA-256, and
-- never its text. Only added: earlier entries are about no script.
ALTER TABLE record_entry ADD COLUMN script_sha256 text;
