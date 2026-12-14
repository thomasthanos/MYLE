import assert from "node:assert/strict";
import test from "node:test";
import { spokenQuestion } from "../../frontend/app/pages/subtitle-translator/spoken.ts";

const video = (kind, language) => ({ name: "Episode", spoken: { kind, language } });

test("Japanese videos start without a question, and so do files that could not be read", () => {
  assert.deepEqual(spokenQuestion([video("japanese"), video("japanese")]), {});
  assert.deepEqual(spokenQuestion([]), {});
});

test("English and unnamed audio is asked about", () => {
  assert.match(spokenQuestion([video("english")]).question.message, /in English, not Japanese/);
  assert.match(spokenQuestion([video("unknown")]).question.message, /does not say/);
  const { question, refusal } = spokenQuestion([video("japanese"), video("english"), video("other", "ger")]);
  assert.equal(refusal, undefined);
  assert.equal(question.message, "1 of 3 episodes is in English, not Japanese.\n1 of 3 episodes will be skipped, because of the language (German).");
});

test("only other languages is refused, and next to Japanese they are left to be skipped", () => {
  assert.match(spokenQuestion([video("other", "fre")]).refusal, /another language \(French\)/);
  assert.deepEqual(spokenQuestion([video("japanese"), video("other", "fre")]), {});
});
