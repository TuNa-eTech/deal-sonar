-- 0005_post_data_management.sql
-- Raw post browsing, retention and manual content purge (04-data-model.md §2, §5).

-- Retained posts (text still stored), newest first: global browse and per-source counts/browse.
CREATE INDEX posts_retained_captured ON posts(captured_at DESC, id DESC) WHERE text IS NOT NULL;
CREATE INDEX posts_retained_source ON posts(source_id, captured_at DESC, id DESC) WHERE text IS NOT NULL;

-- "Does this post have a lead?" (purge guards, post detail, storage stats).
CREATE INDEX leads_post ON leads(post_id);

-- Deleting old ai_calls sets evaluations.ai_call_id to NULL (FK ON DELETE SET NULL); without
-- this index every deleted ai_call scans the whole evaluations table.
CREATE INDEX evaluations_ai_call ON evaluations(ai_call_id);

-- Raw post browser "AI lỗi" filter (mirrors evaluations_pending).
CREATE INDEX evaluations_failed ON evaluations(state, radar_version_id) WHERE state = 'ai_failed';

-- Posts the extension had to drop for a crawl run (queue overflow, oversize chunk, ...).
ALTER TABLE crawl_runs ADD COLUMN posts_dropped INTEGER NOT NULL DEFAULT 0;

-- Crawl run that first delivered the post. No FK: crawl_runs rows are deleted after 90 days.
ALTER TABLE posts ADD COLUMN first_run_id TEXT;

-- Daily purge now only scrubs evaluations of posts it purges in that run. Scrub, once, anything
-- an older build left behind on already purged posts.
UPDATE evaluations
SET summary = NULL,
    reason = NULL,
    fields = NULL
WHERE post_id IN (SELECT id FROM posts WHERE purged_at IS NOT NULL)
  AND (summary IS NOT NULL OR reason IS NOT NULL OR fields IS NOT NULL);
