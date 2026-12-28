// What a file on an entry is, and where it is, in words.
import type { FilePlace } from "./api";

/** As in the app (`files.rs`). */
export const FILE_MOST = 10 * 1024 * 1024;

const endOf = (name: string) => /\.([a-z\d]+)$/i.exec(name)?.[1].toLowerCase() ?? "";
/** By its name, for its icon only: what is shown is decided by what is in it. */
export function kindOfFile(name: string): "picture" | "text" | "key" | "other" {
  const end = endOf(name);
  if (/^(?:png|jpe?g|gif|webp|heic|bmp|tiff?)$/.test(end)) return "picture";
  if (/^(?:pdf|txt|md|docx?|odt|rtf|csv)$/.test(end)) return "text";
  return /^(?:pem|key|pub|p12|pfx|crt|cer|ovpn|kdbx|asc|gpg)$/.test(end) ? "key" : "other";
}
/** The pictures MYLE can show itself. */
export const canShow = (name: string) => /^(?:png|jpe?g|gif|webp)$/.test(endOf(name));

/** What to say of where a file is: nothing, when it is both here and in the account. */
export function placeNote(place: FilePlace | undefined, sync: string, device: string): { text: string; title: string; warn: boolean } | null {
  if (!place) return null;
  if (!place.here) return { text: "in your account", title: `It comes to this ${device} the first time you open it.`, warn: false };
  if (place.inAccount) return null;
  const signedOut = sync === "signedOut";
  return { text: `only on this ${device}`, title: signedOut ? "Sign in to have it on your other devices, and to keep it if this one is lost." : "It goes to your account with the next sync, once files are set up there.", warn: !signedOut };
}
