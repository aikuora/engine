-- A run handed out is held by the `sandbox` that runs it, which says every few seconds that it still
-- does; one nobody holds any more was lost with its process, and is queued again. `lost` counts how
-- many times in a row that happened, so a run that ends its own process does not go on for ever.
-- Only added: a run running now is held from now, as if it were just handed out.
ALTER TABLE run
    ADD COLUMN held_until timestamptz,
    ADD COLUMN lost integer NOT NULL DEFAULT 0 CHECK (lost >= 0);

ALTER TABLE run NO FORCE ROW LEVEL SECURITY;
UPDATE run SET held_until = now() + interval '30 seconds' WHERE state = 'running';
ALTER TABLE run FORCE ROW LEVEL SECURITY;

CREATE INDEX run_held ON run (held_until) WHERE state = 'running';

-- Which projects have a run nobody holds, so the sweep queues it again. It reads across every
-- project, so it runs as aikuora_work, which reads only these columns of running runs through a policy
-- of its own, and only conductor calls it.
CREATE POLICY run_held ON run
    FOR SELECT
    TO aikuora_work
    USING (state = 'running');

GRANT SELECT (held_until) ON run TO aikuora_work;

CREATE FUNCTION projects_with_lost_runs() RETURNS SETOF uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT DISTINCT project_id FROM public.run WHERE state = 'running' AND held_until < now();
$$;

ALTER FUNCTION projects_with_lost_runs() OWNER TO aikuora_work;
REVOKE EXECUTE ON FUNCTION projects_with_lost_runs() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION projects_with_lost_runs() TO aikuora_conductor;
