-- Something that the job waits for has happened since it last began, so it runs again without its pause.
ALTER TABLE jobs ADD COLUMN woken boolean NOT NULL DEFAULT false;
