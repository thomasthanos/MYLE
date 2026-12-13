/** What the two apps know of a profile's pictures. */
interface Pictures {
  avatarUrl: string | null;
  otherPictures?: string[];
}

/** The first picture that has not failed to load. Someone with two sign-ins has two, and the address of one stops working when it is changed there. */
export function workingPicture(profile: Pictures | null | undefined, failed: readonly string[]): string | null {
  if (!profile) return null;
  return [profile.avatarUrl, ...(profile.otherPictures ?? [])].find((url) => !!url && !failed.includes(url)) ?? null;
}
