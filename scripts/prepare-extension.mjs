import { copyFile, mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { crc32, deflateRawSync, inflateRawSync } from "node:zlib";
const source = new URL("../extension/", import.meta.url);
const firefox = new URL("../extension/firefox/", import.meta.url);
// Everything but the manifests, which are each browser's own.
const sharedFiles = [
  "psl.js", "background.js", "background/sites.js", "background/native.js", "background/offers.js", "background/passkeys.js",
  "background/vault.js", "background/forms.js", "background/menus.js",
  "content/core.js", "content/fields.js", "content/layer.js", "content/menu.js", "content/save.js", "content/passkeys.js", "content/codes.js",
  "content/forms.js", "content/guard.js", "passkeys.js",
  "popup.html", "popup.css", "popup/ui.js", "popup/logins.js", "popup/vault.js", "popup/generator.js", "popup/codes.js", "popup/settings.js", "popup/main.js",
  "fonts/comic-neue-400.woff2", "fonts/comic-neue-700.woff2",
  "icons/16.png", "icons/32.png", "icons/48.png", "icons/128.png", "icons/mark.png",
];
// The copy for Firefox is made afresh: nothing an earlier version had stays in it.
for (const left of await readdir(firefox)) if (left !== "manifest.json") await rm(new URL(left, firefox), { recursive: true, force: true });
for (const file of sharedFiles) {
  await mkdir(new URL("./", new URL(file, firefox)), { recursive: true });
  await copyFile(new URL(file, source), new URL(file, firefox));
}
function buildZip(entries) {
  const localParts = [], centralParts = [];
  let offset = 0;
  for (const { name, data } of entries) {
    const nameBuf = Buffer.from(name, "utf8");
    const compressed = deflateRawSync(data, { level: 9 });
    const sum = crc32(data);
    const local = Buffer.alloc(30 + nameBuf.length);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0800, 6); // UTF-8 filename flag
    local.writeUInt16LE(8, 8); // Deflate
    local.writeUInt16LE(0, 10);
    local.writeUInt16LE(0x21, 12);
    local.writeUInt32LE(sum, 14);
    local.writeUInt32LE(compressed.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(nameBuf.length, 26);
    local.writeUInt16LE(0, 28);
    nameBuf.copy(local, 30);
    const central = Buffer.alloc(46 + nameBuf.length);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(0x0800, 8);
    central.writeUInt16LE(8, 10);
    central.writeUInt16LE(0, 12);
    central.writeUInt16LE(0x21, 14);
    central.writeUInt32LE(sum, 16);
    central.writeUInt32LE(compressed.length, 20);
    central.writeUInt32LE(data.length, 24);
    central.writeUInt16LE(nameBuf.length, 28);
    central.writeUInt16LE(0, 30);
    central.writeUInt16LE(0, 32);
    central.writeUInt16LE(0, 34);
    central.writeUInt16LE(0, 36);
    central.writeUInt32LE(0, 38);
    central.writeUInt32LE(offset, 42);
    nameBuf.copy(central, 46);
    localParts.push(local, compressed);
    centralParts.push(central);
    offset += local.length + compressed.length;
  }
  const centralSize = centralParts.reduce((n, b) => n + b.length, 0);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(0, 4);
  end.writeUInt16LE(0, 6);
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(centralSize, 12);
  end.writeUInt32LE(offset, 16);
  end.writeUInt16LE(0, 20);
  return Buffer.concat([...localParts, ...centralParts, end]);
}
// The two manifests are edited by hand: they must say the same about what the extension may do and runs, or one store gets a build the code does not fit. webNavigation stays out: it would bring back an install warning and a longer store review, and nothing needs it (background.js learns frames by census). `privacy` is Chrome's alone, to turn off the browser's own suggestions (background/menus.js).
const chromeSource = JSON.parse(await readFile(new URL("manifest.json", source), "utf8"));
const firefoxSource = JSON.parse(await readFile(new URL("manifest.json", firefox), "utf8"));
const CHROME_ONLY = ["privacy"];
const inBoth = (permissions = []) => permissions.filter((permission) => !CHROME_ONLY.includes(permission));
if (JSON.stringify(inBoth(chromeSource.permissions)) !== JSON.stringify(firefoxSource.permissions)) {
  throw new Error('extension/manifest.json and extension/firefox/manifest.json differ in "permissions"');
}
for (const key of ["version", "content_scripts", "action", "commands", "host_permissions", "optional_permissions"]) {
  if (JSON.stringify(chromeSource[key]) !== JSON.stringify(firefoxSource[key])) {
    throw new Error(`extension/manifest.json and extension/firefox/manifest.json differ in "${key}"`);
  }
}
const ALLOWED_PERMISSIONS = ["nativeMessaging", "activeTab", "storage", "alarms", "contextMenus", ...CHROME_ONLY];
for (const permission of chromeSource.permissions ?? []) {
  if (!ALLOWED_PERMISSIONS.includes(permission)) {
    throw new Error(`the extension asks for "${permission}": only ${ALLOWED_PERMISSIONS.join(", ")} are needed`);
  }
}
// The manifests load nothing that is not among the files.
for (const manifest of [chromeSource, firefoxSource]) {
  const loaded = [...manifest.content_scripts.flatMap((part) => part.js), ...(manifest.background.scripts ?? [manifest.background.service_worker]), manifest.action.default_popup];
  for (const file of loaded) if (!sharedFiles.includes(file)) throw new Error(`a manifest loads ${file}, which is not one of the extension's files`);
}
// Every shared file ships with the app too (the folder copy MYLE offers).
const bundled = Object.keys(JSON.parse(await readFile(new URL("../backend/tauri.conf.json", import.meta.url), "utf8")).bundle.resources);
for (const file of sharedFiles) {
  for (const folder of ["../extension/", "../extension/firefox/"]) {
    if (!bundled.includes(`${folder}${file}`)) throw new Error(`backend/tauri.conf.json does not bundle ${folder}${file}`);
  }
}
const loadedShared = await Promise.all(sharedFiles.map(async (name) => ({ name, data: await readFile(new URL(name, source)) })));
// Chrome Web Store & Edge Add-ons reject the unpacked `key` field on upload.
const chromeManifest = JSON.parse(await readFile(new URL("manifest.json", source), "utf8"));
delete chromeManifest.key;
const chromeManifestBuf = Buffer.from(`${JSON.stringify(chromeManifest, null, 2)}\n`, "utf8");
const firefoxManifestBuf = await readFile(new URL("manifest.json", firefox));
await rm(new URL("extension.zip", source), { force: true });
const chromeZip = buildZip([{ name: "manifest.json", data: chromeManifestBuf }, ...loadedShared]);
const firefoxZip = buildZip([{ name: "manifest.json", data: firefoxManifestBuf }, ...loadedShared]);
await writeFile(new URL("myle-passwords-chrome.zip", source), chromeZip);
await writeFile(new URL("myle-passwords-firefox.zip", source), firefoxZip);
/** The manifest a package carries: deflated, so it is read back out of the zip. */
function packedManifest(zip) {
  const local = zip.indexOf(Buffer.from([0x50, 0x4b, 0x03, 0x04])); // the first entry is the manifest
  if (local < 0) throw new Error("the package has no entries");
  const at = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
  return JSON.parse(inflateRawSync(zip.subarray(at, at + zip.readUInt32LE(local + 18))).toString("utf8"));
}
// What is uploaded must not carry the unpacked `key` (the stores answer "the key field does not match the current item"); checked, so it fails at build time.
// Compared with the source manifests, read on their own: not with the copy the package was made from.
for (const [label, expected, zip] of [["chrome", chromeSource, chromeZip], ["firefox", firefoxSource, firefoxZip]]) {
  const packed = packedManifest(zip);
  if ("key" in packed) throw new Error(`the ${label} package still has a "key": the stores refuse that on upload`);
  if (packed.version !== expected.version) throw new Error(`the ${label} package names version ${packed.version}, not ${expected.version}`);
}
