-- Make Your Life Easier: the files on the vault's entries.
--
-- Run once in the Supabase dashboard, after password-manager.sql:
-- SQL Editor > New query > paste > Run. Safe to run again. Without it a file
-- stays on the device it was added on, and MYLE says so.
--
-- The server keeps ciphertext. Each file has a key of its own, inside its
-- entry, which is encrypted before it is synced; here a file has neither a
-- name nor a type, only an id under its owner's.

-- 10 MB, and what encrypting adds.
insert into storage.buckets (id, name, public, file_size_limit)
values ('password-files', 'password-files', false, 10486000)
on conflict (id) do update set public = false, file_size_limit = excluded.file_size_limit;

-- How many the signed-in user has: asked by the policy below, which could not
-- count its own table without asking itself.
create or replace function public.password_files_count()
returns bigint
language sql
stable
security definer
set search_path = ''
as $$
  select count(*) from storage.objects
  where bucket_id = 'password-files' and name like (select auth.uid())::text || '/%';
$$;
revoke execute on function public.password_files_count() from public, anon;
grant execute on function public.password_files_count() to authenticated;

-- Each user reaches what is under their own id only. Nothing is ever changed
-- in place: a file is added, read and deleted.
drop policy if exists "read own password files" on storage.objects;
create policy "read own password files" on storage.objects
  for select to authenticated
  using (bucket_id = 'password-files' and (storage.foldername(name))[1] = (select auth.uid())::text);

drop policy if exists "add own password files" on storage.objects;
create policy "add own password files" on storage.objects
  for insert to authenticated
  with check (
    bucket_id = 'password-files'
    and (storage.foldername(name))[1] = (select auth.uid())::text
    and name ~ '^[0-9a-f-]{36}/[0-9a-f-]{36}$'
    and (select public.password_files_count()) < 100
  );

drop policy if exists "delete own password files" on storage.objects;
create policy "delete own password files" on storage.objects
  for delete to authenticated
  using (bucket_id = 'password-files' and (storage.foldername(name))[1] = (select auth.uid())::text);
