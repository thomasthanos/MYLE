-- Make Your Life Easier: sending something from the vault by a link.
--
-- Run once in the Supabase dashboard, after password-manager.sql:
-- SQL Editor > New query > paste > Run. Safe to run again. Without it the
-- vault works as always, and only "Send by link" says it is not set up.
--
-- The server keeps ciphertext and a hash. The key that opens it is in the
-- link, after its #, which no browser sends to a server. Whoever opens the
-- link shows a token made from that key; only then is the ciphertext given
-- out, and each time counts. Once a link is over, its ciphertext is emptied.

create table if not exists public.password_shares (
  id uuid primary key,
  user_id uuid not null references auth.users (id) on delete cascade,
  vault_id uuid not null,
  token_hash text not null check (token_hash ~ '^[0-9a-f]{64}$'),
  ciphertext text not null check (length(ciphertext) <= 65536),
  -- What MYLE calls it and its key, sealed with the vault's key: to list it and to copy the link again.
  sealed text not null check (length(sealed) <= 4096),
  opens_left integer not null check (opens_left between 0 and 10),
  opened integer not null default 0,
  opened_at timestamptz,
  wrong integer not null default 0,
  created_at timestamptz not null default now(),
  expires_at timestamptz not null
);

create index if not exists password_shares_user on public.password_shares (user_id, created_at desc);
create index if not exists password_shares_expiry on public.password_shares (expires_at) where ciphertext <> '';

alter table public.password_shares enable row level security;

-- Its owner sees how each link stands and ends it. New ones come only from
-- share_send, which counts the time and the opens by the server's own clock.
drop policy if exists "own password shares" on public.password_shares;
create policy "own password shares" on public.password_shares
  for select to authenticated
  using ((select auth.uid()) = user_id);
drop policy if exists "end own password shares" on public.password_shares;
create policy "end own password shares" on public.password_shares
  for delete to authenticated
  using ((select auth.uid()) = user_id);

revoke all on public.password_shares from anon, authenticated;
grant select (id, user_id, vault_id, sealed, opens_left, opened, opened_at, wrong, created_at, expires_at) on public.password_shares to authenticated;
grant delete on public.password_shares to authenticated;

-- A new link of the signed-in user's.
create or replace function public.share_send(
  p_id uuid, p_vault uuid, p_token_hash text, p_ciphertext text, p_sealed text, p_opens integer, p_hours integer
)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
  me uuid := auth.uid();
  made public.password_shares;
begin
  if me is null then
    raise exception 'Sign in first.' using errcode = '42501';
  end if;
  if p_opens is null or p_opens not between 1 and 10 or p_hours is null or p_hours not between 1 and 168 then
    raise exception 'A link opens 1 to 10 times, and lasts an hour to a week.' using errcode = 'P0001';
  end if;
  -- Nothing of a link that is over stays readable, whoever's it was; its line stays in its owner's list for a week.
  update public.password_shares set ciphertext = '', opens_left = 0 where expires_at <= now() and ciphertext <> '';
  delete from public.password_shares where user_id = me and expires_at < now() - interval '7 days';
  if (select count(*) from public.password_shares where user_id = me) >= 200
    or (select count(*) from public.password_shares where user_id = me and opens_left > 0) >= 50 then
    raise exception 'Too many links are open. End some of them first.' using errcode = 'P0001';
  end if;
  insert into public.password_shares (id, user_id, vault_id, token_hash, ciphertext, sealed, opens_left, expires_at)
  values (p_id, me, p_vault, p_token_hash, p_ciphertext, p_sealed, p_opens, now() + make_interval(hours => p_hours))
  returning * into made;
  return jsonb_build_object('created_at', made.created_at, 'expires_at', made.expires_at);
end;
$$;

-- Opens a link once, for whoever has it: no account is needed. Giving it out
-- and counting it are one step, so two at the same moment are two.
create or replace function public.share_open(p_id uuid, p_token text)
returns jsonb
language plpgsql
security definer
set search_path = ''
as $$
declare
  found_share public.password_shares;
begin
  select * into found_share from public.password_shares where id = p_id for update;
  if not found or found_share.opens_left <= 0 then
    return jsonb_build_object('ok', false, 'why', 'gone');
  end if;
  if found_share.expires_at <= now() then
    update public.password_shares set ciphertext = '', opens_left = 0 where id = p_id;
    return jsonb_build_object('ok', false, 'why', 'gone');
  end if;
  if p_token is null or p_token !~ '^[0-9a-f]{64}$'
    or encode(sha256(decode(p_token, 'hex')), 'hex') <> found_share.token_hash then
    -- Ten wrong ones and it is over.
    update public.password_shares
      set wrong = wrong + 1,
          opens_left = case when wrong >= 9 then 0 else opens_left end,
          ciphertext = case when wrong >= 9 then '' else ciphertext end
      where id = p_id;
    return jsonb_build_object('ok', false, 'why', 'password', 'left', greatest(0, 9 - found_share.wrong));
  end if;
  update public.password_shares
    set opens_left = opens_left - 1, opened = opened + 1, opened_at = now(),
        ciphertext = case when opens_left = 1 then '' else ciphertext end
    where id = p_id;
  return jsonb_build_object(
    'ok', true, 'ciphertext', found_share.ciphertext, 'left', found_share.opens_left - 1, 'until', found_share.expires_at
  );
end;
$$;

revoke execute on function public.share_send(uuid, uuid, text, text, text, integer, integer) from public, anon;
grant execute on function public.share_send(uuid, uuid, text, text, text, integer, integer) to authenticated;
revoke execute on function public.share_open(uuid, text) from public;
grant execute on function public.share_open(uuid, text) to anon, authenticated;
