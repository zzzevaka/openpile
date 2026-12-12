-- A retried job waits until next_attempt_at instead of stalling the whole queue.
ALTER TABLE processing_jobs ADD COLUMN next_attempt_at INTEGER;
