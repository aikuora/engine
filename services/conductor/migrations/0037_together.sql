-- A script may call a tool with many inputs in one call. Each input is a run of its own, at a place
-- of its own among the script's calls, and `parent_group` is the place of the first of them, so the
-- script goes on only once every run of the call ended. `refused` is whether the engine refused a call
-- of the run, so the script is told so and not in the tool's words. Only added: no earlier run was
-- started with others.
ALTER TABLE run
    ADD COLUMN parent_group integer,
    ADD COLUMN refused boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT run_parent_group CHECK (parent_group BETWEEN 1 AND parent_call),
    ADD CONSTRAINT run_parent_group_call CHECK (parent_group IS NULL OR parent_call IS NOT NULL);
