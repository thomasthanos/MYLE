-- Make Your Life Easier: vaults several people share, and invitations.
--
-- Run once in the Supabase dashboard, after password-manager.sql:
-- SQL Editor > New query > paste > Run. Safe to run again. Without it the
-- user's own vault works as always, and sharing says it is not set up.
--
-- The server keeps ciphertext. It sees which accounts share a vault, what each
-- may do there, how many entries there are and when they change; never what a
-- vault, its members or its entries are called. The vault's key is handed from
-- one member to the other locked to that person, and every entry is signed by
-- who wrote it: MYLE believes neither this server nor a member who may only
-- look. The rules below keep honest what they can on top of that.

-- A shared vault: its list of members, signed by its owner and sealed.
create table if not exists public.password_spaces (
  id uuid primary key,
  owner uuid not null references auth.users (id) on delete cascade,
  roster text not null check (length(roster) <= 65536),
  roster_version bigint not null check (roster_version > 0),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);
create index if not exists password_spaces_owner on public.password_spaces (owner);

-- Who is in it. `removed` stays as a row until that person's MYLE has read the
-- owner's signed word for it, in `grant_key`: that alone lets it delete its copy.
create table if not exists public.password_space_members (
  space_id uuid not null references public.password_spaces (id) on delete cascade,
  user_id uuid not null references auth.users (id) on delete cascade,
  role text not null check (role in ('owner', 'edit', 'view', 'removed')),
  grant_key text not null check (length(grant_key) <= 4096),
  updated_at timestamptz not null default now(),
  primary key (space_id, user_id)
);
create index if not exists password_space_members_user on public.password_space_members (user_id);

create table if not exists public.password_space_items (
  space_id uuid not null references public.password_spaces (id) on delete cascade,
  id uuid not null,
  revision bigint not null check (revision > 0),
  deleted boolean not null default false,
  ciphertext text not null default '' check (length(ciphertext) <= 262144),
  updated_at bigint not null,
  primary key (space_id, id)
);

-- An invitation. Its id comes, one way, from the secret in its code, so only
-- who has the code finds it. Both messages are sealed with that secret.
create table if not exists public.password_invites (
  id uuid primary key,
  owner uuid not null references auth.users (id) on delete cascade,
  kind text not null check (kind in ('space', 'emergency')),
  target uuid not null,
  offer text not null check (length(offer) <= 8192),
  answer text check (answer is null or length(answer) <= 8192),
  answered_by uuid references auth.users (id) on delete cascade,
  created_at timestamptz not null default now(),
  expires_at timestamptz not null
);
create index if not exists password_invites_owner on public.password_invites (owner);

alter table public.password_spaces enable row level security;
alter table public.password_space_members enable row level security;
alter table public.password_space_items enable row level security;
alter table public.password_invites enable row level security;

-- What the signed-in user may do in a shared vault; null: nothing. Asked by the
-- policies, which could not look into the members' table without asking it.
create or replace function public.password_space_role(p_space uuid)
returns text
language sql
stable
security definer
set search_path = ''
as $$
  select role from public.password_space_members
  where space_id = p_space and user_id = (select auth.uid()) and role <> 'removed';
$$;

drop policy if exists "read shared vaults" on public.password_spaces;
create policy "read shared vaults" on public.password_spaces
  for select to authenticated using (public.password_space_role(id) is not null);
-- Ending one takes everyone's copy in the account with it. All else goes through the functions.
drop policy if exists "end own shared vaults" on public.password_spaces;
create policy "end own shared vaults" on public.password_spaces
  for delete to authenticated using ((select auth.uid()) = owner);

-- One's own row only: the others are in the sealed list. Leaving is deleting it; an owner ends the vault instead.
drop policy if exists "read own membership" on public.password_space_members;
create policy "read own membership" on public.password_space_members
  for select to authenticated using ((select auth.uid()) = user_id);
drop policy if exists "leave a shared vault" on public.password_space_members;
create policy "leave a shared vault" on public.password_space_members
  for delete to authenticated using ((select auth.uid()) = user_id and role <> 'owner');

drop policy if exists "read shared items" on public.password_space_items;
create policy "read shared items" on public.password_space_items
  for select to authenticated using (public.password_space_role(space_id) is not null);
drop policy if exists "add shared items" on public.password_space_items;
create policy "add shared items" on public.password_space_items
  for insert to authenticated with check (public.password_space_role(space_id) in ('owner', 'edit'));
drop policy if exists "change shared items" on public.password_space_items;
create policy "change shared items" on public.password_space_items
  for update to authenticated
  using (public.password_space_role(space_id) in ('owner', 'edit'))
  with check (public.password_space_role(space_id) in ('owner', 'edit'));

drop policy if exists "own invitations" on public.password_invites;
create policy "own invitations" on public.password_invites
  for select to authenticated using ((select auth.uid()) = owner);
drop policy if exists "take back own invitations" on public.password_invites;
create policy "take back own invitations" on public.password_invites
  for delete to authenticated using ((select auth.uid()) = owner);

revoke all on public.password_spaces, public.password_space_members, public.password_space_items, public.password_invites from anon, authenticated;
grant select, delete on public.password_spaces, public.password_space_members, public.password_invites to authenticated;
grant select, insert, update on public.password_space_items to authenticated;

-- A row only moves forward, and stays in its vault: with MYLE's compare-and-swap
-- two devices never overwrite each other's change. 3000 rows: 1000 entries and
-- what was deleted.
create or replace function public.password_space_items_guard()
returns trigger
language plpgsql
security definer
set search_path = ''
as $$
begin
  if tg_op = 'UPDATE' then
    if new.revision <= old.revision or new.space_id <> old.space_id or new.id <> old.id then
      raise exception 'stale password item revision' using errcode = '40001';
    end if;
  elsif (select count(*) from public.password_space_items where space_id = new.space_id) >= 3000 then
    raise exception 'This shared vault is full.' using errcode = 'P0001';
  end if;
  return new;
end;
$$;
drop trigger if exists password_space_items_guard on public.password_space_items;
create trigger password_space_items_guard
  before insert or update on public.password_space_items
  for each row execute function public.password_space_items_guard();

-- A new shared vault, with its owner in it.
create or replace function public.password_space_make(p_id uuid, p_roster text, p_grant text)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  me uuid := auth.uid();
begin
  if me is null then raise exception 'Sign in first.' using errcode = '42501'; end if;
  if (select count(*) from public.password_spaces where owner = me) >= 10 then
    raise exception 'You can have up to 10 shared vaults of your own.' using errcode = 'P0001';
  end if;
  insert into public.password_spaces (id, owner, roster, roster_version) values (p_id, me, p_roster, 1);
  insert into public.password_space_members (space_id, user_id, role, grant_key) values (p_id, me, 'owner', p_grant);
end;
$$;

-- The owner's next list of members, all at once: the list, each member's role,
-- and the new keys in `p_grants` (by account; the others keep theirs).
-- `p_invite`: whose answer lets one more person in. Nobody else ever comes in.
create or replace function public.password_space_change(
  p_space uuid, p_version bigint, p_roster text, p_roles jsonb, p_grants jsonb, p_invite uuid default null
)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  me uuid := auth.uid();
  invited uuid;
begin
  if me is null or not exists (select 1 from public.password_spaces where id = p_space and owner = me) then
    raise exception 'Only its owner decides who is in a shared vault.' using errcode = '42501';
  end if;
  update public.password_spaces set roster = p_roster, roster_version = p_version, updated_at = now()
    where id = p_space and roster_version = p_version - 1;
  if not found then raise exception 'stale list of members' using errcode = '40001'; end if;

  if p_invite is not null then
    delete from public.password_invites
      where id = p_invite and owner = me and kind = 'space' and target = p_space and answered_by is not null
      returning answered_by into invited;
    if invited is null or not (p_roles ? invited::text) or not (p_grants ? invited::text) then
      raise exception 'That invitation was not answered.' using errcode = 'P0001';
    end if;
    if (select count(*) from public.password_space_members where space_id = p_space and role <> 'removed') >= 10 then
      raise exception 'A shared vault has up to 10 members.' using errcode = 'P0001';
    end if;
    insert into public.password_space_members (space_id, user_id, role, grant_key)
      values (p_space, invited, 'view', p_grants ->> invited::text)
      on conflict (space_id, user_id) do update set role = 'view', grant_key = excluded.grant_key;
  end if;

  update public.password_space_members m
    set role = case when m.user_id = me then 'owner' when p_roles ->> m.user_id::text = 'edit' then 'edit' else 'view' end,
        grant_key = coalesce(p_grants ->> m.user_id::text, m.grant_key),
        updated_at = now()
    where m.space_id = p_space and m.role <> 'removed' and p_roles ? m.user_id::text;
end;
$$;

-- Takes someone out at once: from here on the account gives them nothing. Their
-- row says so with the owner's signed word. The new list and key come after.
create or replace function public.password_space_remove(p_space uuid, p_user uuid, p_note text)
returns void
language plpgsql
security definer
set search_path = ''
as $$
begin
  if auth.uid() is null or p_user = auth.uid() or not exists (select 1 from public.password_spaces where id = p_space and owner = auth.uid()) then
    raise exception 'Only its owner decides who is in a shared vault.' using errcode = '42501';
  end if;
  update public.password_space_members set role = 'removed', grant_key = p_note, updated_at = now()
    where space_id = p_space and user_id = p_user;
end;
$$;

-- An invitation of the signed-in user's, for two days.
create or replace function public.password_invite_make(p_id uuid, p_kind text, p_target uuid, p_offer text)
returns timestamptz
language plpgsql
security definer
set search_path = ''
as $$
declare
  me uuid := auth.uid();
  ends timestamptz := now() + interval '48 hours';
begin
  if me is null then raise exception 'Sign in first.' using errcode = '42501'; end if;
  delete from public.password_invites where owner = me and expires_at < now();
  if (select count(*) from public.password_invites where owner = me) >= 20 then
    raise exception 'Too many invitations are open. Take some of them back first.' using errcode = 'P0001';
  end if;
  if p_kind = 'space' and not exists (select 1 from public.password_spaces where id = p_target and owner = me) then
    raise exception 'Only its owner decides who is in a shared vault.' using errcode = '42501';
  end if;
  insert into public.password_invites (id, owner, kind, target, offer, expires_at) values (p_id, me, p_kind, p_target, p_offer, ends);
  return ends;
end;
$$;

-- What it says, for whoever has its code and is not the one who made it.
create or replace function public.password_invite_read(p_id uuid)
returns text
language sql
stable
security definer
set search_path = ''
as $$
  select offer from public.password_invites
  where id = p_id and answered_by is null and expires_at > now() and (select auth.uid()) is not null and owner <> (select auth.uid());
$$;

-- Answers it, once. Whether it was still open.
create or replace function public.password_invite_answer(p_id uuid, p_answer text)
returns boolean
language plpgsql
security definer
set search_path = ''
as $$
begin
  if auth.uid() is null then raise exception 'Sign in first.' using errcode = '42501'; end if;
  update public.password_invites set answer = p_answer, answered_by = auth.uid()
    where id = p_id and answered_by is null and expires_at > now() and owner <> auth.uid();
  return found;
end;
$$;

revoke execute on function
  public.password_space_role(uuid), public.password_space_items_guard(), public.password_space_make(uuid, text, text),
  public.password_space_change(uuid, bigint, text, jsonb, jsonb, uuid), public.password_space_remove(uuid, uuid, text),
  public.password_invite_make(uuid, text, uuid, text), public.password_invite_read(uuid), public.password_invite_answer(uuid, text)
  from public, anon;
grant execute on function
  public.password_space_role(uuid), public.password_space_make(uuid, text, text),
  public.password_space_change(uuid, bigint, text, jsonb, jsonb, uuid), public.password_space_remove(uuid, uuid, text),
  public.password_invite_make(uuid, text, uuid, text), public.password_invite_read(uuid), public.password_invite_answer(uuid, text)
  to authenticated;

-- The files on shared entries (as in password-files.sql), by their vault.
insert into storage.buckets (id, name, public, file_size_limit)
values ('password-space-files', 'password-space-files', false, 10486000)
on conflict (id) do update set public = false, file_size_limit = excluded.file_size_limit;

-- Up to 200 in each vault.
create or replace function public.password_space_file_role(p_name text)
returns text
language plpgsql
stable
security definer
set search_path = ''
as $$
begin
  if p_name !~ '^[0-9a-f-]{36}/[0-9a-f-]{36}$' then return null; end if;
  return (select role from public.password_space_members where space_id = split_part(p_name, '/', 1)::uuid and user_id = auth.uid() and role <> 'removed');
exception when invalid_text_representation then
  return null;
end;
$$;
create or replace function public.password_space_files_count(p_name text)
returns bigint
language sql
stable
security definer
set search_path = ''
as $$
  select case when public.password_space_file_role(p_name) is null then null
    else (select count(*) from storage.objects where bucket_id = 'password-space-files' and name like split_part(p_name, '/', 1) || '/%') end;
$$;
revoke execute on function public.password_space_file_role(text), public.password_space_files_count(text) from public, anon;
grant execute on function public.password_space_file_role(text), public.password_space_files_count(text) to authenticated;

drop policy if exists "read shared password files" on storage.objects;
create policy "read shared password files" on storage.objects
  for select to authenticated using (bucket_id = 'password-space-files' and public.password_space_file_role(name) is not null);
drop policy if exists "add shared password files" on storage.objects;
create policy "add shared password files" on storage.objects
  for insert to authenticated
  with check (bucket_id = 'password-space-files' and public.password_space_file_role(name) in ('owner', 'edit') and public.password_space_files_count(name) < 200);
drop policy if exists "delete shared password files" on storage.objects;
create policy "delete shared password files" on storage.objects
  for delete to authenticated using (bucket_id = 'password-space-files' and public.password_space_file_role(name) in ('owner', 'edit'));
