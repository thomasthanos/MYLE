import assert from "node:assert/strict";
import test from "node:test";
import { workingPicture } from "../../frontend/lib/profile-picture.ts";

test("a picture that is gone gives way to the one of the user's other sign-in", () => {
  const profile = { avatarUrl: "https://cdn.discordapp.com/old.png", otherPictures: ["https://lh3.googleusercontent.com/g"] };
  assert.equal(workingPicture(profile, []), profile.avatarUrl);
  assert.equal(workingPicture(profile, [profile.avatarUrl]), profile.otherPictures[0]);
  assert.equal(workingPicture(profile, [profile.avatarUrl, profile.otherPictures[0]]), null);
  // A profile saved by an older MYLE, one without a picture, and nobody signed in.
  assert.equal(workingPicture({ avatarUrl: "https://a.test/b.png" }, []), "https://a.test/b.png");
  assert.equal(workingPicture({ avatarUrl: null }, []), null);
  assert.equal(workingPicture(null, []), null);
});
