import assert from "node:assert/strict";
import test from "node:test";
import {
  actionEnabled,
  actionLabel,
  actionNote,
  countByStatus,
  expiryLabel,
  formatClock,
  formatDuration,
  formatEta,
  isAutomatable,
  liveProgress,
  opensInDiscord,
  unsupportedCount,
  withoutUnsupported,
  looksLikeToken,
  parseTokenInput,
  matchesFilters,
  primaryAction,
  progressLabel,
  restrictionOf,
  settledCount,
  sortForPage,
  taskGroup,
  taskLabel,
  visibleQuests,
  withoutSettled,
} from "../../frontend/app/pages/discord-quests/model.ts";

const NOW = 1_795_639_134;

function quest(overrides = {}) {
  return {
    id: "1",
    applicationId: "10",
    gameName: "Hades II",
    questName: "Play Hades II",
    task: "watchVideo",
    taskRaw: "WATCH_VIDEO",
    targetSeconds: 300,
    progressSeconds: 0,
    enrolled: true,
    completed: false,
    claimed: false,
    enrolledAt: NOW - 60,
    expiresAt: NOW + 7200,
    reward: { name: "Keepsake", kind: "reward_code" },
    imageUrl: null,
    executable: "game.exe",
    status: "inProgress",
    progressRatio: 0,
    ...overrides,
  };
}

const session = (overrides = {}) => ({ state: null, quest: null, ...overrides });

test("each task reads as the words the page uses", () => {
  assert.equal(taskLabel("watchVideo"), "PC Video");
  assert.equal(taskLabel("watchVideoOnMobile"), "Mobile Video");
  assert.equal(taskLabel("playOnDesktop"), "Play");
  assert.equal(taskLabel("streamOnDesktop"), "Stream");
  assert.equal(taskLabel("playOnXbox"), "Xbox");
  assert.equal(taskLabel("achievementInActivity"), "Activity Achievement");
  assert.equal(taskGroup("achievementInActivity"), "other");
  assert.equal(taskGroup("watchVideo"), "pcVideo");
  assert.equal(taskGroup("watchVideoOnMobile"), "mobileVideo");
  assert.equal(taskGroup("playActivity"), "activity");
  assert.equal(taskGroup("playOnPlaystation"), "other");
});

test("durations, clocks, ETAs and expiries read as words", () => {
  assert.equal(formatDuration(0), "—");
  assert.equal(formatDuration(45), "45s");
  assert.equal(formatDuration(60), "1 minute");
  assert.equal(formatDuration(900), "15 minutes");
  assert.equal(formatDuration(3600), "1 hour");
  assert.equal(formatDuration(4800), "1 hour 20 min");
  assert.equal(formatClock(0), "00:00");
  assert.equal(formatClock(252), "04:12");
  assert.equal(formatClock(3852), "1:04:12");
  assert.equal(formatEta(null), "counting time");
  assert.equal(formatEta(0), "done");
  assert.equal(formatEta(20), "almost done");
  assert.equal(formatEta(180), "~3 min left");
  assert.equal(formatEta(5400), "~1 h 30 min left");
  assert.equal(expiryLabel(null, NOW), "No end date");
  assert.equal(expiryLabel(NOW - 1, NOW), "Expired");
  assert.equal(expiryLabel(NOW + 1800, NOW), "Ends in 30 min");
  assert.equal(expiryLabel(NOW + 7200, NOW), "Ends in 2 h");
  assert.equal(expiryLabel(NOW + 86_400, NOW), "Ends tomorrow");
  assert.equal(expiryLabel(NOW + 3 * 86_400, NOW), "Ends in 3 days");
  assert.equal(progressLabel(quest({ progressSeconds: 120 })), "2 minutes of 5 minutes");
  assert.equal(progressLabel(quest({ progressSeconds: 0 })), "0 min of 5 minutes");
  assert.equal(progressLabel(quest({ targetSeconds: 0 })), "Discord did not say how long this takes");
});

test("the tabs are counted from each quest's status", () => {
  const quests = [
    quest({ id: "1", status: "available" }),
    quest({ id: "2", status: "inProgress" }),
    quest({ id: "3", status: "readyToClaim" }),
    quest({ id: "4", status: "readyToClaim" }),
    quest({ id: "5", status: "completed" }),
    quest({ id: "6", status: "expired" }),
  ];
  assert.deepEqual(countByStatus(quests), {
    all: 6,
    available: 1,
    inProgress: 1,
    readyToClaim: 2,
    completed: 1,
  });
});

test("a tab, a type and a search narrow the list together", () => {
  const video = quest({ id: "1", task: "watchVideo" });
  const mobile = quest({ id: "2", task: "watchVideoOnMobile", gameName: "Wuthering Waves", status: "available" });
  const play = quest({ id: "3", task: "playOnDesktop", gameName: "Fortnite", questName: "Play Fortnite" });
  assert.equal(matchesFilters(video, "all", "all", ""), true);
  assert.equal(matchesFilters(mobile, "available", "all", ""), true);
  assert.equal(matchesFilters(video, "available", "all", ""), false);
  assert.equal(matchesFilters(video, "all", "mobileVideo", ""), false);
  assert.equal(matchesFilters(mobile, "all", "mobileVideo", ""), true);
  assert.equal(matchesFilters(play, "all", "play", ""), true);
  assert.equal(matchesFilters(play, "all", "all", "FORTNITE"), true);
  assert.equal(matchesFilters(play, "all", "all", "hades"), false);
  assert.equal(matchesFilters(quest({ questName: "Watch the launch trailer" }), "all", "all", "launch"), true);
  // The task's own name is searched too, so "mobile" finds the mobile quests.
  assert.equal(matchesFilters(mobile, "all", "all", "mobile video"), true);
});

test("claimable quests come first and expired ones last", () => {
  const quests = [
    quest({ id: "expired", status: "expired", gameName: "A", questName: "A" }),
    quest({ id: "done", status: "completed", gameName: "B", questName: "B" }),
    quest({ id: "open", status: "available", gameName: "C", questName: "C", task: "playOnDesktop" }),
    quest({ id: "running", status: "inProgress", gameName: "D", questName: "D" }),
    quest({ id: "claim", status: "readyToClaim", gameName: "E", questName: "E" }),
  ];
  assert.deepEqual(sortForPage(quests).map((item) => item.id), ["claim", "running", "open", "done", "expired"]);
  assert.deepEqual(visibleQuests(quests, "readyToClaim", "all", "").map((item) => item.id), ["claim"]);
  assert.deepEqual(visibleQuests(quests, "all", "play", "").map((item) => item.id), ["open"]);
});

test("quests only Discord can finish are hidden from the list", () => {
  const video = quest({ id: "v", task: "watchVideo" });
  const play = quest({ id: "p", task: "playOnDesktop" });
  const stream = quest({ id: "s", task: "streamOnDesktop" });
  const mobile = quest({ id: "m", task: "watchVideoOnMobile" });
  const activity = quest({ id: "a", task: "playActivity" });
  const achievement = quest({ id: "aa", task: "achievementInActivity" });
  const consoleQuest = quest({ id: "c", task: "playOnXbox" });
  const all = [video, play, stream, mobile, activity, achievement, consoleQuest];
  assert.deepEqual(withoutUnsupported(all).map((item) => item.id), ["v", "p", "s", "m"]);
  assert.equal(unsupportedCount(all), 3);
  assert.equal(isAutomatable(video), true);
  assert.equal(isAutomatable(activity), false, "an activity is Discord's to run");
  assert.equal(isAutomatable(achievement), false);
  assert.equal(isAutomatable(consoleQuest), false);
});

test("claimed and expired quests are hidden unless asked for", () => {
  const quests = [
    quest({ id: "1", status: "available" }),
    quest({ id: "2", status: "inProgress" }),
    quest({ id: "3", status: "readyToClaim" }),
    quest({ id: "4", status: "completed" }),
    quest({ id: "5", status: "expired" }),
  ];
  assert.deepEqual(withoutSettled(quests).map((item) => item.id), ["1", "2", "3"]);
  assert.equal(settledCount(quests), 2);
  assert.deepEqual(countByStatus(withoutSettled(quests)), { all: 3, available: 1, inProgress: 1, readyToClaim: 1, completed: 0 });
});

test("the one button a card shows follows its status and what is running", () => {
  assert.equal(primaryAction(quest({ enrolled: false, status: "available" }), session()), "enroll");
  assert.equal(primaryAction(quest(), session()), "start");
  assert.equal(primaryAction(quest({ completed: true, status: "readyToClaim" }), session()), "claim");
  assert.equal(primaryAction(quest({ claimed: true, status: "completed" }), session()), "done");
  assert.equal(primaryAction(quest({ status: "expired" }), session()), "expired");
  assert.equal(primaryAction(quest(), session({ state: "running", quest: quest() })), "running");
  assert.equal(primaryAction(quest(), session({ state: "paused", quest: quest() })), "paused");
  // Nothing on this PC can count a console quest, or an activity nobody started.
  assert.equal(primaryAction(quest({ task: "playOnXbox" }), session()), "console");
  assert.equal(primaryAction(quest({ task: "playOnPlaystation" }), session()), "console");
  assert.equal(primaryAction(quest({ task: "playActivity" }), session()), "activity");
  assert.equal(primaryAction(quest({ task: "playActivity", enrolled: false, status: "available" }), session()), "enroll");
  assert.equal(primaryAction(quest({ task: "achievementInActivity" }), session()), "achievement");
  assert.equal(actionLabel("achievement"), "Launch in Discord");
  assert.equal(actionLabel("activity"), "Launch in Discord");
  assert.match(actionNote("achievement"), /played for real/);
  assert.equal(actionLabel("claim"), "Claim in Discord", "a captcha is only a person's to answer");
  assert.equal(actionLabel("start"), "Start");
  assert.equal(actionLabel("console"), "Console only");

  assert.equal(actionEnabled("running"), false);
  assert.equal(actionEnabled("start"), true);
  assert.equal(actionEnabled("claim"), true);
  assert.equal(actionEnabled("console"), false);
  assert.equal(actionEnabled("activity"), true);
  assert.equal(actionEnabled("achievement"), true);
  assert.match(actionNote("console"), /Xbox or a PlayStation/);
  assert.match(actionNote("activity"), /Only Discord can run this activity/);
  assert.equal(actionNote("start"), null);
  for (const task of ["playOnDesktop", "streamOnDesktop"]) {
    const action = primaryAction(quest({ executable: null, task }), session());
    assert.equal(action, "unresolved");
    assert.equal(actionEnabled(action), true);
    assert.equal(opensInDiscord(action), true);
    assert.equal(actionLabel(action), "Open in Discord");
    assert.match(actionNote(action), /missing the game executable/);
  }
  assert.equal(primaryAction(quest({ executable: null, task: "watchVideo" }), session()), "start");
});

test("a video quest counts on between Discord's reports, a game quest does not", () => {
  const video = quest({ task: "watchVideo", targetSeconds: 100, progressSeconds: 20 });
  const running = session({ state: "running", quest: video, progressSeconds: 20, targetSeconds: 100 });
  // Discord last reported 20s ten seconds ago: a video counts real time.
  const live = liveProgress(video, running, (NOW - 10) * 1000, NOW);
  assert.equal(Math.round(live.seconds), 30);
  assert.equal(live.fraction, 0.3);
  assert.equal(live.etaSeconds, 70);
  assert.equal(live.extrapolated, true);
  // A game quest is left at Discord's own number, which arrives in bursts.
  const game = quest({ task: "playOnDesktop", targetSeconds: 900, progressSeconds: 60 });
  const gameSession = session({ state: "running", quest: game, progressSeconds: 60, targetSeconds: 900 });
  const gameLive = liveProgress(game, gameSession, (NOW - 40) * 1000, NOW);
  assert.equal(gameLive.seconds, 60);
  assert.equal(gameLive.extrapolated, false);
  // Paused: nothing is counted.
  const pausedLive = liveProgress(video, session({ state: "paused", quest: video, progressSeconds: 20, targetSeconds: 100 }), (NOW - 10) * 1000, NOW);
  assert.equal(pausedLive.seconds, 20);
  // The bar never passes the end.
  const full = liveProgress(video, session({ state: "running", quest: video, progressSeconds: 95, targetSeconds: 100 }), (NOW - 30) * 1000, NOW);
  assert.equal(full.fraction, 1);
  assert.equal(full.etaSeconds, 0);
  assert.deepEqual(liveProgress(null, null, 0, NOW), { seconds: 0, fraction: 0, etaSeconds: null, extrapolated: false });
});

test("a pasted token is unwrapped from whatever the browser copied", () => {
  const token = `${"x".repeat(24)}.${"y".repeat(6)}.${"z".repeat(30)}`;
  // The plain value, and the same with a Bearer prefix and quotes.
  assert.equal(parseTokenInput(token), token);
  assert.equal(parseTokenInput(`  "${token}"  `), token);
  assert.equal(parseTokenInput(`Bearer ${token}`), token);
  // An authorization header line, which is what the panel offers to copy.
  assert.equal(parseTokenInput(`authorization: ${token}`), token);
  assert.equal(parseTokenInput(`authorization: Bearer ${token}\nhost: discord.com`), token);
  // A whole "Copy as cURL", which is the shortcut the dialog suggests.
  const curl = `curl 'https://discord.com/api/v9/quests/@me' -H 'authorization: ${token}' -H 'accept: */*'`;
  assert.equal(parseTokenInput(curl), token);
  assert.equal(parseTokenInput("nothing useful here"), "nothing useful here");
  assert.equal(looksLikeToken(token), true);
  assert.equal(looksLikeToken("MTIzNDU2Nzg5"), false);
  assert.equal(looksLikeToken(""), false);
});

test("an empty list says why, and only a real limit is called a restriction", () => {
  const none = { suspendedUntil: null, enrolmentBlockedUntil: null, excluded: 0 };
  // A plain empty answer: Discord simply offers nothing.
  assert.equal(restrictionOf(none, NOW), null);
  assert.equal(restrictionOf(null, NOW), null);
  const paused = restrictionOf({ ...none, suspendedUntil: NOW + 86_400 }, NOW);
  assert.ok(paused);
  assert.match(paused.title, /paused quests/);
  assert.match(paused.text, /not MYLE's/);
  // Once the date has passed it says nothing at all.
  assert.equal(restrictionOf({ ...none, suspendedUntil: NOW }, NOW), null);
  const blocked = restrictionOf({ ...none, enrolmentBlockedUntil: NOW + 3_600 }, NOW);
  assert.ok(blocked);
  assert.match(blocked.title, /cannot be accepted/);
  assert.match(blocked.text, /already accepted can still be finished/);
});
