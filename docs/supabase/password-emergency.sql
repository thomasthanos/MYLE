-- Make Your Life Easier: emergency access to a user's passwords.
--
-- Run once in the Supabase dashboard, after password-spaces.sql (whose
-- invitations it uses): SQL Editor > New query > paste > Run. Safe to run
-- again. Without it everything else works, and emergency access says it is not
-- set up. The emails need supabase/functions/emergency as well; the reminder
-- the day before needs the last part of this file filled in.
--
-- The server keeps a copy of what the contact is to see, encrypted for them
-- alone: it cannot read it, and they do not get it before the time is up or
-- the user says so. What rests on this server is that waiting. Together with
-- the contact it could cut it short; neither can alone.

create table if not exists public.password_emergency (
  id uuid primary key,
  owner uuid not null references auth.users (id) on delete cascade,
  contact uuid not null references auth.users (id) on delete cascade,
  wait_days integer not null check (wait_days between 1 and 30),
  state text not null default 'ready' check (state in ('ready', 'asked', 'open')),
  asked_at timestamptz,
  opens_at timestamptz,
  denied_at timestamptz,
  reminded_at timestamptz,
  -- SHA-256 of what the "deny" link holds, in the first email and in the reminder.
  deny_hash text,
  remind_hash text,
  -- The object in storage that holds the copy, and since when.
  copy_name uuid,
  copy_at timestamptz,
  created_at timestamptz not null default now(),
  unique (owner, contact)
);
create index if not exists password_emergency_contact on public.password_emergency (contact);

alter table public.password_emergency enable row level security;
drop policy if exists "read own emergency access" on public.password_emergency;
create policy "read own emergency access" on public.password_emergency
  for select to authenticated using ((select auth.uid()) in (owner, contact));
-- Either of them ends it. Everything else goes through the functions.
drop policy if exists "end own emergency access" on public.password_emergency;
create policy "end own emergency access" on public.password_emergency
  for delete to authenticated using ((select auth.uid()) in (owner, contact));
revoke all on public.password_emergency from anon, authenticated;
grant select (id, owner, contact, wait_days, state, asked_at, opens_at, denied_at, copy_name, copy_at, created_at) on public.password_emergency to authenticated;
grant delete on public.password_emergency to authenticated;

-- Whoever answered the invitation becomes a contact. An account without an
-- email address cannot have one: there would be nowhere to write.
create or replace function public.password_emergency_make(p_id uuid, p_days integer, p_invite uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  me uuid := auth.uid();
  invited uuid;
begin
  if me is null then raise exception 'Sign in first.' using errcode = '42501'; end if;
  if (select count(*) from public.password_emergency where owner = me) >= 5 then
    raise exception 'You can have up to 5 emergency contacts.' using errcode = 'P0001';
  end if;
  if (select coalesce(email, '') from auth.users where id = me) = '' then
    raise exception 'Your account has no email address, so nobody could tell you of a request. Sign in with one that has.' using errcode = 'P0001';
  end if;
  delete from public.password_invites
    where id = p_invite and owner = me and kind = 'emergency' and target = p_id and answered_by is not null
    returning answered_by into invited;
  if invited is null then raise exception 'That invitation was not answered.' using errcode = 'P0001'; end if;
  insert into public.password_emergency (id, owner, contact, wait_days) values (p_id, me, invited, p_days);
exception when unique_violation then
  raise exception 'They are an emergency contact of yours already.' using errcode = 'P0001';
end;
$$;

-- A newer copy is there. Returns the one it replaces, to be deleted.
create or replace function public.password_emergency_copy(p_id uuid, p_name uuid)
returns uuid
language plpgsql
security definer
set search_path = ''
as $$
declare
  before uuid;
begin
  select copy_name into before from public.password_emergency where id = p_id and owner = auth.uid() for update;
  if not found then raise exception 'That contact is no longer there.' using errcode = 'P0001'; end if;
  update public.password_emergency set copy_name = p_name, copy_at = now() where id = p_id;
  return before;
end;
$$;

-- How long they wait. Not while they do: that would be a way around the email.
create or replace function public.password_emergency_days(p_id uuid, p_days integer)
returns void
language plpgsql
security definer
set search_path = ''
as $$
begin
  update public.password_emergency set wait_days = p_days where id = p_id and owner = auth.uid() and state = 'ready';
  if not found then raise exception 'Answer their request first.' using errcode = 'P0001'; end if;
end;
$$;

-- The user's answer to a request: yes opens it now; no, also later on, closes it.
create or replace function public.password_emergency_answer(p_id uuid, p_yes boolean)
returns void
language plpgsql
security definer
set search_path = ''
as $$
begin
  if p_yes then
    update public.password_emergency set state = 'open', opens_at = now(), deny_hash = null, remind_hash = null where id = p_id and owner = auth.uid() and state = 'asked';
  else
    update public.password_emergency set state = 'ready', denied_at = now(), asked_at = null, opens_at = null, reminded_at = null, deny_hash = null, remind_hash = null
      where id = p_id and owner = auth.uid() and state <> 'ready';
  end if;
  if not found then raise exception 'There is no request to answer any more.' using errcode = 'P0001'; end if;
end;
$$;

-- "Deny" from the email, with nobody signed in. It can say no, and nothing else.
create or replace function public.password_emergency_deny(p_id uuid, p_token text)
returns boolean
language plpgsql
security definer
set search_path = ''
as $$
begin
  if p_token is null or p_token !~ '^[0-9a-f]{64}$' then return false; end if;
  update public.password_emergency set state = 'ready', denied_at = now(), asked_at = null, opens_at = null, reminded_at = null, deny_hash = null, remind_hash = null
    where id = p_id and state = 'asked' and encode(sha256(decode(p_token, 'hex')), 'hex') in (deny_hash, remind_hash);
  return found;
end;
$$;

-- Only the function that sends the emails calls these three.

-- Whom to write to when this contact asks, if they may ask now: not while a
-- request is open, nor within three days of a "no".
create or replace function public.password_emergency_who(p_id uuid, p_contact uuid)
returns jsonb
language plpgsql
stable
security definer
set search_path = ''
as $$
declare
  found_row public.password_emergency;
begin
  select * into found_row from public.password_emergency where id = p_id and contact = p_contact;
  if not found then return jsonb_build_object('why', 'gone'); end if;
  if found_row.state <> 'ready' then return jsonb_build_object('why', 'asked'); end if;
  if found_row.denied_at > now() - interval '3 days' then return jsonb_build_object('why', 'denied'); end if;
  if found_row.copy_name is null then return jsonb_build_object('why', 'empty'); end if;
  return jsonb_build_object(
    'to', (select email from auth.users where id = found_row.owner),
    'from', (select coalesce(nullif(email, ''), 'an account without an email address') from auth.users where id = p_contact),
    'days', found_row.wait_days);
end;
$$;

-- The email was taken for sending: from here on the time runs.
create or replace function public.password_emergency_ask(p_id uuid, p_contact uuid, p_deny_hash text)
returns timestamptz
language sql
security definer
set search_path = ''
as $$
  update public.password_emergency
    set state = 'asked', asked_at = now(), opens_at = now() + make_interval(days => wait_days), reminded_at = null, deny_hash = p_deny_hash, remind_hash = null
    where id = p_id and contact = p_contact and state = 'ready'
    returning opens_at;
$$;

-- The requests that open within a day and were not said again: their ids for
-- no id, whom to write to for one; and with a hash, that the email was taken.
create or replace function public.password_emergency_remind(p_id uuid, p_hash text)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
begin
  if p_id is null then
    return coalesce((select jsonb_agg(id) from public.password_emergency
      where state = 'asked' and reminded_at is null and wait_days > 1 and opens_at between now() and now() + interval '24 hours'), '[]'::jsonb);
  end if;
  if p_hash is not null then
    update public.password_emergency set reminded_at = now(), remind_hash = p_hash where id = p_id and state = 'asked' and reminded_at is null;
    return to_jsonb(found);
  end if;
  return (select jsonb_build_object(
      'to', (select email from auth.users where id = owner),
      'from', (select coalesce(nullif(email, ''), 'an account without an email address') from auth.users where id = contact),
      'opens', opens_at)
    from public.password_emergency where id = p_id and state = 'asked' and reminded_at is null);
end;
$$;

revoke execute on function
  public.password_emergency_make(uuid, integer, uuid), public.password_emergency_copy(uuid, uuid), public.password_emergency_days(uuid, integer),
  public.password_emergency_answer(uuid, boolean), public.password_emergency_deny(uuid, text),
  public.password_emergency_who(uuid, uuid), public.password_emergency_ask(uuid, uuid, text), public.password_emergency_remind(uuid, text)
  from public, anon, authenticated;
grant execute on function
  public.password_emergency_make(uuid, integer, uuid), public.password_emergency_copy(uuid, uuid), public.password_emergency_days(uuid, integer),
  public.password_emergency_answer(uuid, boolean) to authenticated;
grant execute on function public.password_emergency_deny(uuid, text) to anon, authenticated;
grant execute on function
  public.password_emergency_who(uuid, uuid), public.password_emergency_ask(uuid, uuid, text), public.password_emergency_remind(uuid, text) to service_role;

-- The copies: <contact's row>/<copy>, for the owner to write and the contact to
-- read, and that only once it is open, and only the latest.
insert into storage.buckets (id, name, public, file_size_limit)
values ('password-emergency', 'password-emergency', false, 20971520)
on conflict (id) do update set public = false, file_size_limit = excluded.file_size_limit;

create or replace function public.password_emergency_may(p_name text, p_write boolean)
returns boolean
language plpgsql
stable
security definer
set search_path = ''
as $$
begin
  if p_name !~ '^[0-9a-f-]{36}/[0-9a-f-]{36}$' then return false; end if;
  return exists (
    select 1 from public.password_emergency
    where id = split_part(p_name, '/', 1)::uuid and (
      owner = auth.uid()
      or (not p_write and contact = auth.uid() and copy_name = split_part(p_name, '/', 2)::uuid
        and (state = 'open' or (state = 'asked' and opens_at <= now())))));
exception when invalid_text_representation then
  return false;
end;
$$;
revoke execute on function public.password_emergency_may(text, boolean) from public, anon;
grant execute on function public.password_emergency_may(text, boolean) to authenticated;

drop policy if exists "read emergency copies" on storage.objects;
create policy "read emergency copies" on storage.objects
  for select to authenticated using (bucket_id = 'password-emergency' and public.password_emergency_may(name, false));
drop policy if exists "add emergency copies" on storage.objects;
create policy "add emergency copies" on storage.objects
  for insert to authenticated with check (bucket_id = 'password-emergency' and public.password_emergency_may(name, true));
drop policy if exists "delete emergency copies" on storage.objects;
create policy "delete emergency copies" on storage.objects
  for delete to authenticated using (bucket_id = 'password-emergency' and public.password_emergency_may(name, true));

-- The email the day before. Once, by hand, with the function deployed and the
-- same secret set there as CRON_SECRET (it can do nothing but send reminders
-- that are due):
--
--   create extension if not exists pg_cron;
--   create extension if not exists pg_net with schema extensions;
--   select vault.create_secret('<a long random text>', 'emergency_cron');
--   select cron.schedule('emergency-reminders', '17 * * * *', $$
--     select net.http_post(
--       url := 'https://oofcywdbmhmqpowmwykz.supabase.co/functions/v1/emergency',
--       headers := jsonb_build_object('Content-Type', 'application/json',
--         'x-cron-secret', (select decrypted_secret from vault.decrypted_secrets where name = 'emergency_cron')),
--       body := '{"action":"remind"}'::jsonb)
--   $$);
