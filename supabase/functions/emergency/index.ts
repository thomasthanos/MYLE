// Emergency access: the emails that tell a user somebody asks for their passwords.
//
// The only way to ask is through here. The email goes first, and only when the
// mail service has taken it does the waiting start (password_emergency_ask), so
// nobody gets in without the user having been written to. Nothing of a vault
// ever comes here: only who asked, and until when to say no.
//
// Deploy with JWT checks off (reminders come without one); who asks is checked
// below. Secrets: RESEND_API_KEY, MAIL_FROM ("MYLE <myle@example.com>") and
// CRON_SECRET. SUPABASE_URL and SUPABASE_SERVICE_ROLE_KEY are there by themselves.

export type Env = (name: string) => string | undefined;
type Fetch = (url: string, init?: RequestInit) => Promise<Response>;

const PAGE = "https://make-your-life-easier.pages.dev/emergency/";
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } });
const hex = (bytes: Uint8Array) => Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
const escaped = (text: string) => text.replace(/[&<>"']/g, (char) => `&#${char.charCodeAt(0)};`);
const isId = (id: unknown): id is string => typeof id === "string" && /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(id);

/** A "deny" link's secret, and what the database keeps of it. */
async function denyToken(): Promise<{ token: string; hash: string }> {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  return { token: hex(bytes), hash: hex(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes))) };
}

export function letter(from: string, opens: Date, link: string, again: boolean): { subject: string; text: string; html: string } {
  const when = new Intl.DateTimeFormat("en-GB", { dateStyle: "full", timeStyle: "short", timeZone: "UTC" }).format(opens) + " (UTC)";
  const subject = again ? "Tomorrow they can see your passwords, unless you say no" : "Someone asks for access to your passwords";
  const lines = [
    `Your emergency contact ${from} ${again ? "still waits" : "asks"} for access to the passwords you keep in MYLE.`,
    `If you do nothing, they can see them from ${when}.`,
    "If you are fine and did not expect this, say no:",
  ];
  const after = "You can also answer in MYLE: Password Manager, Emergency access. This email was sent because you made them your emergency contact. Nobody from MYLE will ever ask you for your master password.";
  return {
    subject,
    text: `${lines.join("\n\n")}\n${link}\n\n${after}\n`,
    html: `<div style="max-width:520px;margin:0 auto;font:16px/1.55 system-ui,sans-serif;color:#16181d">${lines.map((line) => `<p>${escaped(line)}</p>`).join("")}<p><a href="${escaped(link)}" style="display:inline-block;padding:11px 20px;border-radius:10px;background:#c42b1c;color:#fff;font-weight:600;text-decoration:none">Say no</a></p><p style="color:#5c6370;font-size:13px">${escaped(after)}</p></div>`,
  };
}

export async function handle(request: Request, env: Env, call: Fetch = fetch): Promise<Response> {
  if (request.method !== "POST") return json({ error: "method" }, 405);
  const [url, key, mailKey, mailFrom] = ["SUPABASE_URL", "SUPABASE_SERVICE_ROLE_KEY", "RESEND_API_KEY", "MAIL_FROM"].map((name) => env(name) ?? "");
  const ready = !!(url && key && mailKey && mailFrom);
  const body = (await request.json().catch(() => null)) as { action?: unknown; id?: unknown } | null;

  const rpc = async (name: string, args: Record<string, unknown>) => {
    const answer = await call(`${url}/rest/v1/rpc/${name}`, { method: "POST", headers: { apikey: key, Authorization: `Bearer ${key}`, "Content-Type": "application/json" }, body: JSON.stringify(args) });
    if (!answer.ok) throw new Error(`${name}: ${answer.status}`);
    return answer.json();
  };
  /** Whether the mail service took it. */
  const mail = async (to: string, content: ReturnType<typeof letter>) => {
    const answer = await call("https://api.resend.com/emails", { method: "POST", headers: { Authorization: `Bearer ${mailKey}`, "Content-Type": "application/json" }, body: JSON.stringify({ from: mailFrom, to: [to], ...content }) }).catch(() => null);
    return !!answer?.ok;
  };

  if (body?.action === "ready") return json({ ready });
  if (!ready) return json({ error: "notSetUp" }, 503);
  try {
    if (body?.action === "remind") {
      const secret = env("CRON_SECRET") ?? "";
      if (secret.length < 16 || request.headers.get("x-cron-secret") !== secret) return json({ error: "refused" }, 403);
      let sent = 0;
      for (const id of (await rpc("password_emergency_remind", { p_id: null, p_hash: null })) as string[]) {
        const due = (await rpc("password_emergency_remind", { p_id: id, p_hash: null })) as { to: string; from: string; opens: string } | null;
        const { token, hash } = await denyToken();
        // One the mail service does not take is tried again the next time.
        if (!due?.to || !(await mail(due.to, letter(due.from, new Date(due.opens), `${PAGE}#${id}.${token}`, true)))) continue;
        await rpc("password_emergency_remind", { p_id: id, p_hash: hash });
        sent++;
      }
      return json({ sent });
    }
    if (body?.action !== "ask" || !isId(body.id)) return json({ error: "unknown" }, 400);
    // Who asks, by the account's own word.
    const authorization = request.headers.get("authorization") ?? "";
    const user = await call(`${url}/auth/v1/user`, { headers: { apikey: key, Authorization: authorization } });
    const contact = user.ok ? ((await user.json()) as { id?: unknown }).id : null;
    if (!isId(contact)) return json({ error: "signIn" }, 401);

    const who = (await rpc("password_emergency_who", { p_id: body.id, p_contact: contact })) as { why?: string; to?: string; from?: string; days?: number };
    if (who.why || !who.to) return json({ error: who.why ?? "gone" }, 409);
    const { token, hash } = await denyToken();
    const opens = new Date(Date.now() + who.days! * 86_400_000);
    if (!(await mail(who.to, letter(who.from!, opens, `${PAGE}#${body.id}.${token}`, false)))) return json({ error: "mail" }, 502);
    const from = (await rpc("password_emergency_ask", { p_id: body.id, p_contact: contact, p_deny_hash: hash })) as string | null;
    return from ? json({ opens: from }) : json({ error: "asked" }, 409);
  } catch (error) {
    console.error(String(error));
    return json({ error: "failed" }, 500);
  }
}

// deno-lint-ignore no-explicit-any
const deno = (globalThis as any).Deno;
if (deno?.serve) deno.serve((request: Request) => handle(request, (name) => deno.env.get(name)));
