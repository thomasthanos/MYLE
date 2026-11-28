<script lang="ts">
  import { isTauri } from "@tauri-apps/api/core";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import Gift from "@lucide/svelte/icons/gift";
  import Video from "@lucide/svelte/icons/video";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { toast } from "../../../lib/toast.svelte";

  const QUEST_HOME = "https://discord.com/quest-home";

  function openQuestHome(event: MouseEvent) {
    if (!isTauri()) return;
    event.preventDefault();
    void openUrl(QUEST_HOME).catch((error) => {
      toast.error(`Could not open Discord Quest Home. ${errorMessage(error)}`);
    });
  }
</script>

<PageHeader title="Discord Quests" />

<section class="surface quest-home" aria-labelledby="quest-home-title">
  <span class="quest-icon"><Gift size={24} aria-hidden="true" /></span>
  <div class="home-copy">
    <h2 id="quest-home-title">Quest Home</h2>
    <p>Browse available quests, check your progress, and claim rewards in Discord.</p>
  </div>
  <a class="btn primary" href={QUEST_HOME} target="_blank" rel="noopener noreferrer" onclick={openQuestHome}>
    Open Quest Home <ExternalLink size={14} aria-hidden="true" />
  </a>
</section>

<div class="guide">
  <section class="surface tip" aria-labelledby="game-quests-title">
    <Gamepad2 size={18} aria-hidden="true" />
    <div>
      <h2 id="game-quests-title">Game quests</h2>
      <p>Follow the requirements on the Quest card. Keep the Discord desktop app open for quests that track play time or streaming.</p>
    </div>
  </section>
  <section class="surface tip" aria-labelledby="video-quests-title">
    <Video size={18} aria-hidden="true" />
    <div>
      <h2 id="video-quests-title">Video quests</h2>
      <p>Watch the quest video in Discord. For a mobile-only quest, open <strong>Settings › Quest</strong> in the Discord mobile app.</p>
    </div>
  </section>
</div>

<style>
  .quest-home {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 14px;
    padding: 20px;
    border-radius: var(--radius-md);
  }

  .quest-icon {
    display: grid;
    place-items: center;
    width: 48px;
    height: 48px;
    flex: 0 0 auto;
    border-radius: var(--radius-md);
    background: rgb(var(--accent-rgb) / 0.14);
    color: rgb(var(--accent-soft-rgb));
  }

  .home-copy { flex: 1 1 230px; }
  .quest-home .btn { text-decoration: none; }
  h2 { margin: 0; font-size: 15px; }
  p { margin: 5px 0 0; color: var(--text-2); font-size: 13px; line-height: 1.5; }
  strong { color: var(--text-1); }

  .guide {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 250px), 1fr));
    gap: 12px;
    margin-top: 12px;
  }

  .tip {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 15px;
    border-radius: var(--radius-md);
  }

  .tip > :global(svg) { flex: 0 0 auto; color: var(--text-2); }
</style>
