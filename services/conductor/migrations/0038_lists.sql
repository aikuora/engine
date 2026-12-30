-- The writes of one `together` are approved in lists. Each keeps its own approval, step and exact
-- effect. While its group still runs, an approval is `gathering`: shown to nobody, answered by nobody
-- and never expired. Once the group comes to rest it gets the list it is answered in and its place there,
-- and from then on it is read and answered only through the list. Only added and widened: every earlier
-- approval is answered alone.
ALTER TABLE approval
    ADD COLUMN gathering boolean NOT NULL DEFAULT false,
    ADD COLUMN list_id uuid,
    ADD COLUMN list_place integer,
    ADD CONSTRAINT approval_list_place CHECK (
        (list_id IS NULL) = (list_place IS NULL) AND list_place BETWEEN 1 AND 50
    ),
    ADD CONSTRAINT approval_gathering CHECK (
        NOT gathering OR (list_id IS NULL AND expires_at IS NULL)
    );

CREATE UNIQUE INDEX approval_list ON approval (project_id, list_id, list_place)
    WHERE list_id IS NOT NULL;

-- A run names the list its last write is in, whose runs start one after another, in order. `taken_out` is
-- whether the person took that write out of the list, which ends the run and stops nothing else.
ALTER TABLE run
    ADD COLUMN list_id uuid,
    ADD COLUMN taken_out boolean NOT NULL DEFAULT false;

CREATE INDEX run_list ON run (project_id, list_id) WHERE list_id IS NOT NULL;

-- A tree is an approval's, a list's, or a screen an agent showed in a session.
ALTER TABLE interface_tree
    ADD COLUMN list_id uuid,
    DROP CONSTRAINT interface_tree_kind,
    ADD CONSTRAINT interface_tree_kind CHECK (
        CASE WHEN approval_id IS NOT NULL OR list_id IS NOT NULL
            THEN (approval_id IS NULL OR list_id IS NULL)
                 AND root IS NOT NULL AND step IS NULL AND message IS NULL AND text_form IS NULL
            ELSE root IS NULL AND session_id IS NOT NULL AND step IS NOT NULL
                 AND message IS NOT NULL AND text_form IS NOT NULL
        END
    ),
    ADD CONSTRAINT interface_tree_list UNIQUE (project_id, list_id, version);
