-- While a worker has a job, it is only noted that something the job waits for has happened. It then runs again without
-- its pause.
ALTER TABLE jobs
  ADD COLUMN running boolean NOT NULL DEFAULT false,
  ADD COLUMN woken   boolean NOT NULL DEFAULT false;
