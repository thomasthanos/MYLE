<script lang="ts">
  /* The time, as large as its place has room for, and the day. */
  const text = (options: Intl.DateTimeFormatOptions) => { const format = new Intl.DateTimeFormat("en-GB", options); return (at: Date) => format.format(at); };
  const time = text({ hour: "2-digit", minute: "2-digit" }), day = text({ weekday: "short", day: "numeric", month: "short" }), whole = text({ weekday: "long", day: "numeric", month: "long" });

  let now = $state.raw(new Date());
  $effect(() => {
    const timer = setInterval(() => { now = new Date(); }, 1000);
    return () => clearInterval(timer);
  });
</script>

<section class="glass" aria-label="The time">
  <time>{time(now)}</time>
  <span class="short">{day(now)}</span><span class="whole">{whole(now)}</span>
</section>

<style>
  section { display: flex; flex-direction: column; align-items: center; justify-content: center; height: 100%; padding: 6px; overflow: hidden; border-radius: var(--radius-md); }

  /* Five letters wide, and the day has its line below. */
  time { font-size: min((100cqi - 24px) / 2.75, (100cqb - 12px - 1.5 * var(--fs-md)) / 1.05); font-variant-numeric: tabular-nums; font-weight: 700; line-height: 1.05; white-space: nowrap; }

  span { color: var(--text-2); font-size: var(--fs-sm); line-height: 1.3; white-space: nowrap; }

  .whole { display: none; }

  @container (width >= 200px) {
    span { font-size: var(--fs-md); }
  }

  @container (width >= 300px) {
    .short { display: none; }

    .whole { display: inline; }
  }

  @container (width >= 300px) and (height >= 180px) {
    time { font-size: min((100cqi - 32px) / 2.75, (100cqb - 24px - 1.5 * var(--fs-xl)) / 1.05); }

    span { font-size: var(--fs-xl); }
  }
</style>
