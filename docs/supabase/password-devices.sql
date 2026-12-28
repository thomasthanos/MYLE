-- Make Your Life Easier: the devices that have the password vault.
--
-- Run once in the Supabase dashboard, after password-manager.sql:
-- SQL Editor > New query > paste > Run. Safe to run again. Without it the
-- vault syncs as always, and only its list of devices stays empty.
--
-- The server sees that a user has devices and when a row last changed. What
-- each is called, and the note that takes the vault off one, are encrypted
-- with the vault key: neither the server nor someone who gets into the
-- account can read the names, or make a device delete its vault.

create table if not exists public.password_devices (
  user_id uuid not null references auth.users (id) on delete cascade,
  device_id uuid not null,
  vault_id uuid not null,
  sealed text not null check (length(sealed) <= 4096),
  removed text check (removed is null or length(removed) <= 1024),
  updated_at timestamptz not null default now(),
  primary key (user_id, device_id)
);

alter table public.password_devices enable row level security;

drop policy if exists "own password devices" on public.password_devices;
create policy "own password devices" on public.password_devices
  for all to authenticated
  using ((select auth.uid()) = user_id)
  with check ((select auth.uid()) = user_id);

revoke all on public.password_devices from anon;
grant select, insert, update, delete on public.password_devices to authenticated;

-- A removal stands until the device deletes its own row: the device itself,
-- saying it is still here, cannot take the note back.
create or replace function public.password_devices_keep_removal()
returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.removed = coalesce(old.removed, new.removed);
  new.updated_at = now();
  return new;
end;
$$;

drop trigger if exists password_devices_keep_removal on public.password_devices;
create trigger password_devices_keep_removal
  before update on public.password_devices
  for each row execute function public.password_devices_keep_removal();
