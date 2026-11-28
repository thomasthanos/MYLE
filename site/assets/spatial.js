/* Spatial motion engine for the sign-in pages.
   Small spring solver + AmbientBackdrop, SpatialPanel, MagneticButton, OrbitalStatusBadge.
   Animates transform/opacity only; everything settles to rest under reduced motion. */
(() => {
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const finePointer = matchMedia("(pointer: fine)").matches;
  const root = document.documentElement;
  if (!reduce) root.classList.add("sp-ready");

  /* ---- Spring: critically-ish damped, semi-implicit Euler ---- */
  function spring(value, { stiffness = 170, damping = 22, mass = 1 } = {}) {
    const s = { value, target: value, v: 0 };
    s.step = (dt) => {
      const f = -stiffness * (s.value - s.target) - damping * s.v;
      s.v += (f / mass) * dt;
      s.value += s.v * dt;
      return Math.abs(s.v) > 0.0005 || Math.abs(s.value - s.target) > 0.0005;
    };
    return s;
  }
  const loops = new Set();
  let last = 0, rafId = 0;
  function tick(t) {
    const dt = Math.min(0.032, (t - (last || t)) / 1000 || 0.016);
    last = t;
    loops.forEach((fn) => fn(dt, t));
    rafId = requestAnimationFrame(tick);
  }
  const start = () => { if (!rafId) rafId = requestAnimationFrame(tick); };
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) { cancelAnimationFrame(rafId); rafId = 0; last = 0; } else start();
  });

  const pointer = { x: innerWidth / 2, y: innerHeight / 2, nx: 0, ny: 0, active: false };
  addEventListener("pointermove", (e) => {
    pointer.x = e.clientX; pointer.y = e.clientY;
    pointer.nx = e.clientX / innerWidth - 0.5; pointer.ny = e.clientY / innerHeight - 0.5;
    pointer.active = true;
  }, { passive: true });
  document.addEventListener("pointerleave", () => { pointer.active = false; });

  /* ---- AmbientBackdrop: perspective dot grid + soft aurora, canvas 2D ---- */
  function AmbientBackdrop(canvas) {
    const ctx = canvas.getContext("2d");
    const failed = document.body.classList.contains("failed");
    const auroraA = failed ? [253, 164, 175] : [56, 189, 248];
    const auroraB = [129, 140, 248];
    let w = 0, h = 0, dpr = 1;
    const resize = () => {
      dpr = Math.min(devicePixelRatio || 1, 1.75);
      w = innerWidth; h = innerHeight;
      canvas.width = Math.round(w * dpr); canvas.height = Math.round(h * dpr);
      if (reduce) draw(0);
    };
    const px = spring(0, { stiffness: 30, damping: 14 });
    const py = spring(0, { stiffness: 30, damping: 14 });

    function blob(x, y, r, [cr, cg, cb], a) {
      const g = ctx.createRadialGradient(x, y, 0, x, y, r);
      g.addColorStop(0, `rgba(${cr},${cg},${cb},${a})`);
      g.addColorStop(1, `rgba(${cr},${cg},${cb},0)`);
      ctx.fillStyle = g;
      ctx.fillRect(x - r, y - r, r * 2, r * 2);
    }
    function draw(t) {
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, w, h);
      const s = t / 1000, ox = px.value, oy = py.value;
      const m = Math.max(w, h);
      ctx.globalCompositeOperation = "lighter";
      blob(w * (0.28 + Math.sin(s * 0.07) * 0.05) + ox * 60, h * 0.18 + oy * 40, m * 0.55, auroraB, 0.10);
      blob(w * (0.72 + Math.cos(s * 0.05) * 0.05) + ox * 90, h * (0.3 + Math.sin(s * 0.06) * 0.04) + oy * 60, m * 0.45, auroraA, 0.07);
      ctx.globalCompositeOperation = "source-over";

      // Perspective floor of dots receding to a horizon.
      const horizon = h * 0.52 + oy * 24, vx = w / 2 + ox * 80;
      const cols = 26, rows = 16, drift = reduce ? 0 : (s * 0.04) % 1;
      for (let r = 0; r < rows; r++) {
        const d = (r + drift) / rows;          // 0 far .. 1 near
        const z = d * d;
        const y = horizon + z * (h - horizon) * 1.05;
        const spread = 0.15 + z * 1.9;
        const alpha = Math.min(1, z * 1.4) * 0.22;
        if (alpha < 0.01) continue;
        ctx.fillStyle = `rgba(170,195,240,${alpha})`;
        const size = 0.5 + z * 1.1;
        for (let c = -cols / 2; c <= cols / 2; c++) {
          const x = vx + (c / cols) * w * spread;
          if (x < -4 || x > w + 4) continue;
          ctx.fillRect(x - size / 2, y - size / 2, size, size);
        }
      }
    }
    resize();
    addEventListener("resize", resize, { passive: true });
    if (reduce) return;
    loops.add((dt, t) => {
      px.target = pointer.nx; py.target = pointer.ny;
      px.step(dt); py.step(dt);
      draw(t);
    });
  }

  /* ---- SpatialPanel: spring tilt, glare, idle float, staggered entrance ---- */
  function SpatialPanel(panel) {
    const layers = [...panel.querySelectorAll("[data-reveal]")];
    if (reduce) return;
    const MAX = 6;
    const rx = spring(0, { stiffness: 120, damping: 18 });
    const ry = spring(0, { stiffness: 120, damping: 18 });
    const glare = spring(0, { stiffness: 90, damping: 20 });
    const enter = spring(0, { stiffness: 90, damping: 16 });
    enter.target = 1;
    let hovering = false, rect = panel.getBoundingClientRect();
    const refresh = () => { rect = panel.getBoundingClientRect(); };
    addEventListener("resize", refresh, { passive: true });
    addEventListener("scroll", refresh, { passive: true });

    if (finePointer) {
      panel.addEventListener("pointerenter", () => { hovering = true; refresh(); });
      panel.addEventListener("pointerleave", () => { hovering = false; });
    }

    // Layer entrance: each layer has its own spring, started on a stagger.
    const layerSprings = layers.map(() => spring(0, { stiffness: 140, damping: 17 }));
    layers.forEach((el, i) => {
      el.style.opacity = "0";
      setTimeout(() => { layerSprings[i].target = 1; }, 160 + i * 75);
    });
    const baseZ = layers.map((el) => (getComputedStyle(el).transform === "none" ? "" : getComputedStyle(el).transform));

    loops.add((dt, t) => {
      const s = t / 1000;
      if (hovering) {
        const x = (pointer.x - rect.left) / rect.width, y = (pointer.y - rect.top) / rect.height;
        ry.target = (x - 0.5) * 2 * MAX;
        rx.target = -(y - 0.5) * 2 * MAX;
        glare.target = 1;
        panel.style.setProperty("--mx", `${(x * 100).toFixed(2)}%`);
        panel.style.setProperty("--my", `${(y * 100).toFixed(2)}%`);
      } else {
        // Ambient idle float when the cursor is away.
        rx.target = Math.sin(s * 0.6) * 1.4;
        ry.target = Math.cos(s * 0.45) * 1.8;
        glare.target = 0;
      }
      rx.step(dt); ry.step(dt); glare.step(dt); enter.step(dt);
      const e = enter.value;
      const lift = hovering ? 0 : Math.sin(s * 0.8) * 3;
      panel.style.transform =
        `translate3d(0, ${((1 - e) * 24 + lift).toFixed(2)}px, 0) scale(${(0.96 + 0.04 * e).toFixed(4)}) ` +
        `rotateX(${rx.value.toFixed(3)}deg) rotateY(${ry.value.toFixed(3)}deg)`;
      panel.style.setProperty("--glare", glare.value.toFixed(3));

      layerSprings.forEach((sp, i) => {
        sp.step(dt);
        const v = sp.value, el = layers[i];
        el.style.opacity = Math.max(0, Math.min(1, v)).toFixed(3);
        el.style.transform = `${baseZ[i]} translate3d(0, ${((1 - v) * 14).toFixed(2)}px, 0) scale(${(0.97 + 0.03 * v).toFixed(4)})`;
        // Blur-to-sharp only while arriving, then cleared so it never flattens 3D at rest.
        el.style.filter = v < 0.98 ? `blur(${((1 - Math.min(v, 1)) * 6).toFixed(2)}px)` : "";
      });
    });
    panel.style.willChange = "transform";
  }

  /* ---- MagneticButton: pull toward cursor, tactile press ---- */
  function MagneticButton(btn) {
    const label = btn.firstElementChild;
    if (btn.hasAttribute("data-close-tab")) {
      btn.addEventListener("click", () => {
        window.close();
        setTimeout(() => { btn.hidden = true; }, 200); // tabs we didn't open can't be closed
      });
    }
    if (reduce || !finePointer) return;
    const x = spring(0, { stiffness: 220, damping: 16 });
    const y = spring(0, { stiffness: 220, damping: 16 });
    const sc = spring(1, { stiffness: 500, damping: 26 });
    let near = false;
    btn.addEventListener("pointermove", (e) => {
      const r = btn.getBoundingClientRect();
      x.target = (e.clientX - (r.left + r.width / 2)) * 0.28;
      y.target = (e.clientY - (r.top + r.height / 2)) * 0.38;
      near = true;
    });
    btn.addEventListener("pointerleave", () => { x.target = 0; y.target = 0; sc.target = 1; near = false; });
    btn.addEventListener("pointerdown", () => { sc.target = 0.97; });
    addEventListener("pointerup", () => { sc.target = 1; });
    loops.add((dt) => {
      const moving = x.step(dt) | y.step(dt) | sc.step(dt);
      if (!moving && !near) return;
      btn.style.transform = `translate3d(${x.value.toFixed(2)}px, ${y.value.toFixed(2)}px, 0) scale(${sc.value.toFixed(4)})`;
      if (label) label.style.transform = `translate3d(${(x.value * 0.35).toFixed(2)}px, ${(y.value * 0.35).toFixed(2)}px, 0)`;
    });
  }

  /* ---- OrbitalStatusBadge: drawn rings, stroked mark, shockwave; step pill morph ---- */
  function OrbitalStatusBadge(badge) {
    const ringA = badge.querySelector(".ring-a");
    const ringB = badge.querySelector(".ring-b");
    const dot = badge.querySelector(".ring-dot");
    const mark = badge.querySelector(".sp-mark");
    const path = badge.querySelector(".sp-mark-path");
    const shock = badge.querySelector(".sp-shock");
    if (reduce) return;
    const opts = { fill: "both", easing: "cubic-bezier(0.65, 0, 0.35, 1)" };
    ringA.animate([{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }], { ...opts, duration: 1200, delay: 250 });
    ringB.animate([{ opacity: 0, transform: "rotate(-120deg)" }, { opacity: 1, transform: "rotate(0deg)" }], { ...opts, duration: 1100, delay: 450 });
    ringB.animate([{ transform: "rotate(0deg)" }, { transform: "rotate(360deg)" }], { duration: 14000, delay: 1550, iterations: Infinity, composite: "add" });
    dot.animate([{ transform: "rotate(0deg)" }, { transform: "rotate(-360deg)" }], { duration: 9000, iterations: Infinity });
    mark.animate([{ opacity: 0, transform: "scale(0.3)" }, { opacity: 1, transform: "scale(1)" }],
      { duration: 560, delay: 800, fill: "both", easing: "cubic-bezier(0.34, 1.56, 0.64, 1)" });
    const draw = path.animate([{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }], { ...opts, duration: 460, delay: 1100 });
    draw.finished.then(() => {
      shock.animate([{ opacity: 0.9, transform: "scale(1)" }, { opacity: 0, transform: "scale(2.6)" }],
        { duration: 900, easing: "cubic-bezier(0.16, 1, 0.3, 1)" });
    });
  }

  function StepPill(group) {
    const pill = group.querySelector(".sp-steps-pill");
    const steps = [...group.querySelectorAll(".sp-step")];
    const stop = group.hasAttribute("data-stop") ? Number(group.dataset.stop) : steps.length - 1;
    const place = (i) => {
      const el = steps[i];
      return { x: el.offsetLeft, w: el.offsetWidth };
    };
    const setActive = (i) => steps.forEach((s, k) => {
      s.classList.toggle("is-active", k === i);
      s.classList.toggle("is-done", k < i);
    });
    if (reduce) {
      const p = place(stop);
      pill.style.cssText = `opacity:1;transform:translateX(${p.x}px);width:${p.w}px`;
      setActive(stop);
      return;
    }
    // Shared-element morph: one indicator springs between steps (x + width via scaleX).
    let i = 0;
    const x = spring(place(0).x, { stiffness: 260, damping: 26 });
    const sw = spring(place(0).w, { stiffness: 260, damping: 26 });
    const o = spring(0, { stiffness: 120, damping: 20 });
    const base = place(0).w;
    pill.style.width = `${base}px`;
    setActive(0);
    setTimeout(() => { o.target = 1; }, 700);
    const advance = () => {
      if (i >= stop) return;
      i += 1;
      const p = place(i); x.target = p.x; sw.target = p.w; setActive(i);
      setTimeout(advance, 520);
    };
    setTimeout(advance, 1150);
    addEventListener("resize", () => { const p = place(i); x.value = x.target = p.x; sw.value = sw.target = p.w; });
    loops.add((dt) => {
      x.step(dt); sw.step(dt); o.step(dt);
      pill.style.opacity = Math.max(0, Math.min(1, o.value)).toFixed(3);
      pill.style.transform = `translateX(${x.value.toFixed(2)}px) scaleX(${(sw.value / base).toFixed(4)})`;
    });
  }

  function init() {
    document.querySelectorAll(".ambient-backdrop").forEach(AmbientBackdrop);
    document.querySelectorAll("[data-spatial]").forEach(SpatialPanel);
    document.querySelectorAll("[data-magnetic]").forEach(MagneticButton);
    document.querySelectorAll(".orbital-badge").forEach(OrbitalStatusBadge);
    document.querySelectorAll(".sp-steps").forEach(StepPill);
    if (!reduce) start();
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();
})();
