-- Support bounded lookups of recent terminal failures without indexing the
-- whole job history. Roll back by restoring the pre-upgrade database.
CREATE INDEX jobs_failed_finished_idx ON jobs (finished_at)
    WHERE state = 'failed';
