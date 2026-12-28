// Writes frontend/app/pages/password-manager/two-factor.json: which websites take codes from an authenticator app and which sign in with a passkey, for the security check. It goes out with MYLE, so looking a login's website up asks nobody.
// node scripts/update-2fa.mjs
import { writeFile } from "node:fs/promises";
const read = async (url) => {
  const answer = await fetch(url, { headers: { accept: "application/json" } });
  if (!answer.ok) throw new Error(`${url}: ${answer.status}`);
  return answer.json();
};
/* The directories list what an account opens (drive.google.com), but one signs in elsewhere (accounts.google.com): the whole domain goes by one of its services. */
const HOMES = { "google.com": "drive.google.com", "live.com": "outlook.live.com", "microsoft.com": "office.microsoft.com", "apple.com": "appleid.apple.com" };
const withHomes = (sites) => {
  for (const [home, service] of Object.entries(HOMES)) if (!sites[service]) throw new Error(`${service} is no longer listed: choose another service for ${home}.`);
  return { ...Object.fromEntries(Object.entries(HOMES).map(([home, service]) => [home, sites[service]])), ...sites };
};
/** Domain -> where the site explains it ("" when the directory has no page for it), by domain. */
const pick = (sites, wanted) => Object.fromEntries(
  Object.entries(withHomes(sites))
    .filter(([domain, site]) => /^[a-z0-9.-]+\.[a-z0-9-]+$/.test(domain) && wanted(site))
    .map(([domain, site]) => [domain, /^https:\/\//.test(site.documentation ?? "") ? site.documentation : ""])
    .sort(([a], [b]) => (a < b ? -1 : 1)),
);
const [codes, passkeys] = await Promise.all([
  read("https://api.2fa.directory/v4/all.json"),
  read("https://passkeys-api.2fa.directory/v1/all.json"),
]);
const data = {
  about: "Written by scripts/update-2fa.mjs: do not edit. Data sourced from 2FA Directory (https://2fa.directory, MIT License) and Passkeys Directory (https://passkeys.2fa.directory, CC BY 4.0) by 2factorauth, cut down to the sites that support each.",
  from: new Date().toISOString().slice(0, 10),
  totp: pick(codes, (site) => site.methods?.includes("totp")),
  passkey: pick(passkeys, (site) => ["allowed", "required"].includes(site.passwordless)),
};
// A directory that answers with next to nothing is not taken for one where nothing supports 2FA.
const [totp, passkey] = [data.totp, data.passkey].map((sites) => Object.keys(sites).length);
if (totp < 1000 || passkey < 100) throw new Error(`Only ${totp} sites with codes and ${passkey} with passkeys: not written.`);
await writeFile(new URL("../frontend/app/pages/password-manager/two-factor.json", import.meta.url), `${JSON.stringify(data, null, 1)}\n`);
console.log(`${totp} sites with codes, ${passkey} with passkeys`);
