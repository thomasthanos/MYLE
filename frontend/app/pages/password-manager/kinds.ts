// What a vault keeps: logins, cards, notes and the rest, and the fields each comes with. One table for the editor, the view, the list and the search. The app (backend/vault/src/kinds.rs) keeps the same fields secret.
import type { FieldInfo, FieldInput, Summary } from "./api";

export type Kind = "login" | "card" | "identity" | "note" | "wifi" | "license" | "sshKey";
export interface FieldSpec {
  id: string;
  label: string;
  /** Its value stays in the app until it is asked for. */
  hidden?: true;
  /** It is what it is: shown, and never edited. */
  fixed?: true;
  /** Takes a whole row in the editor. */
  wide?: true;
  input?: "tel" | "email" | "date";
  placeholder?: string;
  options?: { value: string; label: string }[];
  /** How it is saved, whichever way it was typed. */
  tidy?: (value: string) => string;
  /** How it is read. */
  show?: (value: string) => string;
  /** What seems wrong with it; it is saved all the same. */
  problem?: (value: string) => string | null;
}
export interface KindSpec {
  id: Kind;
  one: string;
  many: string;
  /** An example of a name. */
  example: string;
  /** What to call it in the menu that makes a new one. */
  about: string;
  fields: FieldSpec[];
  /** It can belong to a website. */
  websites?: true;
  /** The field one copies most, for the button on its row in the list. */
  main?: string;
}

const digits = (value: string) => value.replace(/[\s-]/g, "");
/** 4-4-4-4, or 4-6-5 as American Express prints it. */
export function groupedNumber(value: string): string {
  const number = digits(value);
  if (!/^\d+$/.test(number)) return value;
  return (/^3[47]/.test(number) ? number.replace(/^(\d{4})(\d{1,6})(\d*)$/, "$1 $2 $3") : number.replace(/(\d{4})(?=\d)/g, "$1 ")).trim();
}
/** The check digit every card number ends with (Luhn): it catches a wrong or missing digit. */
export function cardNumberProblem(value: string): string | null {
  const number = digits(value);
  if (!number) return null;
  if (!/^\d+$/.test(number)) return "A card number has only digits.";
  if (number.length < 12) return "This is shorter than a card number.";
  let sum = 0;
  for (let i = 0; i < number.length; i++) {
    const digit = Number(number[number.length - 1 - i]) * (i % 2 ? 2 : 1);
    sum += digit > 9 ? digit - 9 : digit;
  }
  return sum % 10 ? "There seems to be a mistake in this number." : null;
}
/** "3/29", "0329" and "03-2029" are all "03/2029". */
export function tidyExpiry(value: string): string {
  const text = value.trim();
  const [, month, year] = /^(\d{1,2})\s*[/.\-\s]\s*(\d{4}|\d{2})$/.exec(text) ?? /^(\d{2})(\d{4}|\d{2})$/.exec(text) ?? [];
  if (!month || Number(month) < 1 || Number(month) > 12) return text;
  return `${month.padStart(2, "0")}/${year.length === 2 ? `20${year}` : year}`;
}
const expiryProblem = (value: string) => (!value.trim() || /^\d{2}\/\d{4}$/.test(tidyExpiry(value)) ? null : "Write it as month/year, like 03/2029.");
export function shownDate(value: string): string {
  const date = new Date(`${value}T12:00:00`);
  return /^\d{4}-\d{2}-\d{2}$/.test(value) && !Number.isNaN(date.getTime()) ? date.toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric" }) : value;
}

export const KINDS: KindSpec[] = [
  { id: "login", one: "login", many: "logins", example: "GitHub, Steam, Bank…", about: "A website or program you sign in to", fields: [], websites: true },
  {
    id: "card", one: "card", many: "cards", example: "Visa, Revolut…", about: "Credit, debit or gift card", main: "card.number",
    fields: [
      { id: "card.holder", label: "Name on the card" },
      { id: "card.number", label: "Card number", hidden: true, input: "tel", show: groupedNumber, problem: cardNumberProblem },
      { id: "card.expiry", label: "Expires", placeholder: "MM/YYYY", tidy: tidyExpiry, problem: expiryProblem },
      { id: "card.cvv", label: "Security code (CVV)", hidden: true, input: "tel" },
      { id: "card.pin", label: "PIN", hidden: true, input: "tel" },
    ],
  },
  {
    id: "identity", one: "identity", many: "identities", example: "Home, Work…", about: "Your details, address and papers",
    fields: [
      { id: "identity.firstName", label: "First name" },
      { id: "identity.lastName", label: "Last name" },
      { id: "identity.email", label: "Email", input: "email" },
      { id: "identity.phone", label: "Phone", input: "tel" },
      { id: "identity.birthday", label: "Date of birth", input: "date", show: shownDate },
      { id: "identity.company", label: "Company" },
      { id: "identity.street", label: "Street address", wide: true },
      { id: "identity.city", label: "City" },
      { id: "identity.postcode", label: "Postal code" },
      { id: "identity.region", label: "State or region" },
      { id: "identity.country", label: "Country" },
      { id: "identity.idNumber", label: "ID card number", hidden: true },
      { id: "identity.passport", label: "Passport number", hidden: true },
      { id: "identity.drivingLicense", label: "Driving license number", hidden: true },
      { id: "identity.taxNumber", label: "Tax number", hidden: true },
      { id: "identity.socialNumber", label: "Social security number", hidden: true },
    ],
  },
  { id: "note", one: "secure note", many: "secure notes", example: "Alarm code, recovery codes…", about: "Any text you want kept encrypted", fields: [] },
  {
    id: "wifi", one: "Wi-Fi network", many: "Wi-Fi networks", example: "Home, Office…", about: "With a QR code for your phone", main: "wifi.password",
    fields: [
      { id: "wifi.name", label: "Network name" },
      { id: "wifi.password", label: "Password", hidden: true },
      { id: "wifi.security", label: "Security", options: [{ value: "WPA", label: "WPA, WPA2 or WPA3" }, { value: "WEP", label: "WEP (old)" }, { value: "nopass", label: "None, it is open" }] },
    ],
  },
  {
    id: "license", one: "software license", many: "software licenses", example: "Windows 11 Pro, WinRAR…", about: "A product key and who it is for", websites: true, main: "license.key",
    fields: [
      { id: "license.key", label: "License key", hidden: true, wide: true },
      { id: "license.version", label: "Version" },
      { id: "license.email", label: "Registered to", placeholder: "Name or email" },
      { id: "license.bought", label: "Bought on", input: "date", show: shownDate },
      { id: "license.expires", label: "Expires on", input: "date", show: shownDate },
    ],
  },
  {
    id: "sshKey", one: "SSH key", many: "SSH keys", example: "GitHub, my server…", about: "For GitHub, servers and Git", main: "sshKey.public",
    fields: [
      { id: "sshKey.public", label: "Public key", fixed: true },
      { id: "sshKey.fingerprint", label: "Fingerprint", fixed: true },
      { id: "sshKey.private", label: "Private key", hidden: true, fixed: true },
    ],
  },
];
/** What only a newer MYLE knows is shown and kept, without fields of its own. */
const UNKNOWN: Omit<KindSpec, "id"> = { one: "item", many: "items", example: "", about: "", fields: [] };
export const kindOf = (kind: string): Omit<KindSpec, "id"> => KINDS.find((spec) => spec.id === kind) ?? UNKNOWN;
export const isLogin = (entry: { kind?: string }) => !entry.kind || entry.kind === "login";

const SPECS = new Map(KINDS.flatMap((kind) => kind.fields.map((field) => [field.id, field] as const)));
export const specOf = (id: string): FieldSpec | undefined => SPECS.get(id);
/** A field's name: its kind's, or the one the user gave it. */
export const labelOf = (field: { id: string; name: string }) => SPECS.get(field.id)?.label ?? (field.name || (field.id.includes(".") ? field.id : "Field"));

/** A field in the editor. `value` null: the saved one, which stays in the app until it is shown. */
export interface EditField {
  id: string;
  name: string;
  value: string | null;
  hidden: boolean;
  /** One the user is adding: it has no id in the vault yet. */
  fresh?: true;
}
/** Every field of the kind, then those the entry has besides. */
export function editable(kind: string, saved: FieldInfo[]): EditField[] {
  const own = kindOf(kind).fields.filter((spec) => !spec.fixed).map((spec): EditField => {
    const had = saved.find((field) => field.id === spec.id);
    return { id: spec.id, name: "", value: had ? had.value : "", hidden: !!spec.hidden };
  });
  const more = saved.filter((field) => !own.some((spec) => spec.id === field.id) && !specOf(field.id)?.fixed);
  return [...own, ...more.map((field): EditField => ({ id: field.id, name: field.name, value: field.value, hidden: field.hidden }))];
}
/** As they are saved: tidied, and without the empty ones. */
export function saveable(fields: EditField[]): FieldInput[] {
  return fields
    .map((field) => ({ id: field.fresh ? "" : field.id, name: field.name.trim(), value: field.value === null ? null : (specOf(field.id)?.tidy ?? ((text) => text))(field.value), hidden: field.hidden }))
    .filter((field) => field.value !== "" || (field.name !== "" && !field.id.includes(".")));
}

const visible = (entry: Summary, id: string) => entry.fields.find((field) => field.id === id)?.value ?? "";
/** Its fields in the order of its kind, the user's own last. */
export function inOrder(entry: Summary): FieldInfo[] {
  const order = kindOf(entry.kind).fields.map((field) => field.id);
  const at = (field: FieldInfo) => (order.indexOf(field.id) + 1 || order.length + 1);
  return [...entry.fields].sort((a, b) => at(a) - at(b));
}

/** The second line of something that is not a login, in the list. */
export function subtitleOf(entry: Summary): string {
  const spec = kindOf(entry.kind);
  const first = (...parts: string[]) => parts.map((part) => part.trim()).find(Boolean) ?? spec.one[0].toUpperCase() + spec.one.slice(1);
  switch (entry.kind) {
    case "card": return first(entry.card?.last4 ? `•••• ${entry.card.last4}` : "", visible(entry, "card.holder"));
    case "identity": return first(`${visible(entry, "identity.firstName")} ${visible(entry, "identity.lastName")}`, visible(entry, "identity.email"), visible(entry, "identity.phone"));
    case "note": return entry.notes === null ? "Asks before it opens" : first(entry.notes.trim().split("\n")[0]);
    case "wifi": return first(visible(entry, "wifi.name"));
    case "sshKey": return first(visible(entry, "sshKey.fingerprint"));
    case "license": return first(visible(entry, "license.version"), visible(entry, "license.email"));
    default: return first("");
  }
}

/** When it stops working: the last day of a card's month, or a license's own (ms); null when it does not say. */
export function expiresAt(entry: Summary): number | null {
  const [, month, year] = /^(\d{2})\/(\d{4})$/.exec(visible(entry, "card.expiry")) ?? [];
  if (month) return new Date(Number(year), Number(month), 1).getTime() - 1;
  const [, y, m, d] = /^(\d{4})-(\d{2})-(\d{2})$/.exec(visible(entry, "license.expires")) ?? [];
  return y ? new Date(Number(y), Number(m) - 1, Number(d) + 1).getTime() - 1 : null;
}
const SOON = 30 * 86_400_000;
/** "It has expired", or that it does within a month. */
export function expiryNote(entry: Summary, now = Date.now()): { over: boolean; text: string } | null {
  const at = expiresAt(entry);
  if (at === null || at - now > SOON) return null;
  const what = entry.kind === "card" ? "This card" : "This license";
  if (at < now) return { over: true, text: `${what} has expired.` };
  const days = Math.max(1, Math.ceil((at - now) / 86_400_000));
  return { over: false, text: `${what} expires in ${days} ${days === 1 ? "day" : "days"}.` };
}
