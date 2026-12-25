// The extension's scripts as its tests load them: the files a manifest names, in its order.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const folder = new URL("../../extension/", import.meta.url);
/** A file of the extension, with the line ends the tests look for (a Windows checkout may have others). */
export const read = (path) => readFileSync(new URL(path, folder), "utf8").replace(/\r\n/g, "\n");
/** Firefox's manifest names the background's parts too; Chrome's loads them with importScripts. */
const manifest = JSON.parse(read("firefox/manifest.json"));
export const backgroundFiles = manifest.background.scripts;
export const contentFiles = manifest.content_scripts[1].js;
export const popupFiles = [...read("popup.html").matchAll(/<script src="([^"]+)"/g)].map(([, src]) => src);

/** The whole page script, part after part. */
export const content = contentFiles.map(read).join("\n");

/** One function of `source`, by name: its text. */
export function textOf(name, source = content) {
  const found = source.search(new RegExp(`^  (?:async )?function ${name}\\(`, "m"));
  assert.ok(found >= 0, `${name} is in the extension's scripts`);
  return source.slice(found, source.indexOf("\n  }\n", found) + 4).trim();
}

/** One function of the page script, run on its own, with `context` as its world. */
export const pick = (name, context = {}) => vm.runInNewContext(`(${textOf(name)})`, context);

/** One constant of the page script, by name (a regular expression, say). */
export function constant(name, context = {}) {
  const start = content.indexOf(`  const ${name} = `);
  assert.ok(start >= 0, `${name} is in the extension's scripts`);
  return vm.runInNewContext(content.slice(start + `  const ${name} = `.length, content.indexOf(";\n", start)), context);
}

/** The background's parts, run in `context` as the browser runs them. */
export function loadBackground(context) {
  for (const file of backgroundFiles) vm.runInContext(read(file), context, { filename: file });
}
