-- A tree is an approval's, as before, or a screen an agent showed in a session: the step that showed
-- it, its A2UI message and its text form, as the JSON and the text the person was given. Only
-- widened: every earlier tree is an approval's.
ALTER TABLE interface_tree
    ALTER COLUMN approval_id DROP NOT NULL,
    ALTER COLUMN root DROP NOT NULL,
    ADD COLUMN step text,
    ADD COLUMN message text,
    ADD COLUMN text_form text,
    ADD CONSTRAINT interface_tree_kind CHECK (
        CASE WHEN approval_id IS NOT NULL
            THEN root IS NOT NULL AND step IS NULL AND message IS NULL AND text_form IS NULL
            ELSE root IS NULL AND session_id IS NOT NULL AND step IS NOT NULL
                 AND message IS NOT NULL AND text_form IS NOT NULL
        END
    ),
    ADD CONSTRAINT interface_tree_step UNIQUE (project_id, session_id, step, version);

-- A session's events gain a screen an agent was refused. One it showed is an answer that names its tree.
ALTER TABLE session_event
    DROP CONSTRAINT session_event_kind_check,
    ADD CONSTRAINT session_event_kind_check CHECK (
        kind IN ('message', 'answer', 'attempt_dropped', 'tool_call', 'tool_waiting', 'tool_result',
                 'script', 'script_ended', 'tree_refused', 'turn_ended')
    );
