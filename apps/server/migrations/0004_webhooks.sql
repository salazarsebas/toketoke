-- Who wants to hear of the changes of one transfer. Nothing of this is ever shown by the API.
CREATE TABLE webhooks (
  transfer_id uuid  PRIMARY KEY REFERENCES transfers (id),
  url         text  NOT NULL,
  host        text  NOT NULL,   -- so that one receiver gets only so many at once
  secret      bytea NOT NULL    -- of its signatures, which we have to make again for every attempt
);

-- One row for each change of status that was not delivered yet.
CREATE TABLE webhook_deliveries (
  transfer_id uuid        NOT NULL REFERENCES webhooks (transfer_id),
  seq         integer     NOT NULL,             -- of transfer_events
  attempts    integer     NOT NULL DEFAULT 0,   -- also the fencing token
  next_at     timestamptz DEFAULT now(),        -- null once given up
  last_error  text,                             -- our own words, nothing the receiver said
  PRIMARY KEY (transfer_id, seq),
  FOREIGN KEY (transfer_id, seq) REFERENCES transfer_events (transfer_id, seq)
);
CREATE INDEX webhook_deliveries_due_idx ON webhook_deliveries (next_at) WHERE next_at IS NOT NULL;

-- A trigger, so that no change can be stored without its delivery, whoever writes it. The first entry is no change:
-- whoever created the transfer has it in the answer.
CREATE FUNCTION webhook_delivery() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.seq > 1
     AND EXISTS (SELECT 1 FROM webhooks WHERE transfer_id = NEW.transfer_id)
     AND NEW.status IS DISTINCT FROM
         (SELECT status FROM transfer_events WHERE transfer_id = NEW.transfer_id AND seq = NEW.seq - 1)
  THEN
    INSERT INTO webhook_deliveries (transfer_id, seq) VALUES (NEW.transfer_id, NEW.seq);
  END IF;
  RETURN NULL;
END $$;

CREATE TRIGGER transfer_events_webhook AFTER INSERT ON transfer_events
  FOR EACH ROW EXECUTE FUNCTION webhook_delivery();
