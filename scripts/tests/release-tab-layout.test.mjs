// The Release tab fits the app's default window (its body is about 605×319 px at 1280×720): what keeps it compact, checked on the component's source. (Measured in Chromium while it was made: the form fits with no scroll bar, also with two failing checks shown.)
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const source = await readFile(new URL("../../frontend/app/pages/github-releases/ReleaseTab.svelte", import.meta.url), "utf8");
const markup = source.slice(source.indexOf("</script>"), source.indexOf("<style>"));
const style = source.slice(source.indexOf("<style>"));
/** What a low window changes. */
const low = style.slice(style.indexOf("@media (max-height: 800px)"));

test("the notes take the height left instead of a fixed tall box", () => {
  assert.doesNotMatch(markup, /<textarea[^>]*rows=/);
  assert.match(style, /\.words \{ flex: 1 1 0;/);
  assert.match(low, /\.words \{ min-height: 36px; \}/);
});

test("how to release and what to build are compact switches, not cards", () => {
  assert.match(markup, /<Tabs small label="How to release"/);
  assert.match(markup, /<Tabs small label="What the workflows build"/);
});

test("the version files, commits and checks open from a button", () => {
  assert.equal(markup.match(/aria-haspopup="dialog"/g)?.length, 3);
  assert.match(markup, /checks passed/);
  // A failing check is never hidden behind the button alone.
  assert.match(markup, /class="checks shown"/);
});

test("while the workflow runs, stopping is two clear actions", () => {
  assert.match(markup, /Stop following/);
  assert.match(markup, /Cancel the run/);
  assert.match(source, /title: "Cancel the run on GitHub\?"/, "cancelling on GitHub asks first");
});

test("failures come before the steps in the run view and are brought into view", () => {
  const failures = markup.indexOf('class="failures"');
  const steps = markup.indexOf('<ol class="steps">');
  assert.ok(failures > 0 && failures < steps, "failure cards before the steps");
  assert.match(source, /scrollIntoView\(/);
  assert.match(style, /\.failures \{[^}]*overflow: auto/);
});
