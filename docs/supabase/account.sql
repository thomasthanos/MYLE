-- Make Your Life Easier: the account's own row.
--
-- Run once in the Supabase dashboard: SQL Editor > New query > paste > Run.
-- Safe to run again: nothing that is stored changes.

-- One row per user. `data` holds MYLE's settings, the list of the owner's
-- projects and the AI keys (sealed on the PC with the password vault's key),
-- each part under a name of its own.
create table if not exists public.user_settings (
  user_id uuid primary key references auth.users (id) on delete cascade,
  data jsonb not null default '{}'::jsonb,
  updated_at timestamptz not null default now()
);

-- Each signed-in user reaches their own row only.
alter table public.user_settings enable row level security;

drop policy if exists "own settings" on public.user_settings;
create policy "own settings" on public.user_settings
  for all to authenticated
  using ((select auth.uid()) = user_id)
  with check ((select auth.uid()) = user_id);

-- Turns row level security on for every new table by itself, as the event
-- trigger `ensure_rls`. Postgres starts it; nobody has to be able to call it
-- from outside, where it would run with its owner's rights.
do $$
begin
  if to_regprocedure('public.rls_auto_enable()') is not null then
    revoke execute on function public.rls_auto_enable() from public, anon, authenticated;
  end if;
end;
$$;
