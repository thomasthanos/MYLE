-- Make Your Life Easier: the reminder in the last 24 hours of an emergency request.
--
-- Run once in the Supabase dashboard, after password-emergency.sql and with
-- supabase/functions/emergency deployed: SQL Editor > New query > paste > Run.
-- Safe to run again. Without it the first email still goes out; the second does not.
--
-- The database makes the secret itself and keeps it encrypted: nobody types or
-- sees it, and it can do nothing but send reminders that are due.

create extension if not exists pg_cron;
create extension if not exists pg_net with schema extensions;

select vault.create_secret(encode(extensions.gen_random_bytes(32), 'hex'), 'emergency_cron')
  where not exists (select 1 from vault.secrets where name = 'emergency_cron');

-- Every hour. A schedule of the same name is replaced.
select cron.schedule('emergency-reminders', '17 * * * *', $$
  select net.http_post(
    url := 'https://oofcywdbmhmqpowmwykz.supabase.co/functions/v1/emergency',
    headers := jsonb_build_object('Content-Type', 'application/json',
      'x-cron-secret', (select decrypted_secret from vault.decrypted_secrets where name = 'emergency_cron')),
    body := '{"action":"remind"}'::jsonb)
$$);
