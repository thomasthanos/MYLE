// The time, for what is shown as "5 minutes ago".
import { createSubscriber } from "svelte/reactivity";
const everyHalfMinute = createSubscriber((update) => {
  const timer = setInterval(update, 30_000);
  return () => clearInterval(timer);
});
/** Now. Whatever shows it is worked out again every half a minute, for as long as it is on screen. */
export function now(): number {
  everyHalfMinute();
  return Date.now();
}
