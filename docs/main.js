// Unison Audio website: theme switch, the hero waves, and the delay demo. No dependencies.
(() => {
  "use strict";
  const $ = (s, el = document) => el.querySelector(s);
  const $$ = (s, el = document) => [...el.querySelectorAll(s)];
  const root = document.documentElement;
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const setIcon = (btn, name) => $("use", btn).setAttribute("href", "#i-" + name);
  const redraws = [];

  const ink = {};
  const readInk = () => {
    const c = getComputedStyle(root);
    for (const k of ["accent", "text", "line-strong", "good"]) ink[k] = c.getPropertyValue("--" + k).trim();
  };
  // Theme colours are all #rrggbb, so opacity is two more hex digits.
  const alpha = (hex, a) => hex + Math.round(a * 255).toString(16).padStart(2, "0");

  // Match the canvas bitmap to its CSS size; returns a context in CSS pixels.
  const fit = (cv) => {
    const dpr = Math.min(devicePixelRatio || 1, 2);
    const w = cv.clientWidth, h = cv.clientHeight;
    const W = Math.round(w * dpr), H = Math.round(h * dpr);
    if (cv.width !== W || cv.height !== H) { cv.width = W; cv.height = H; }
    const g = cv.getContext("2d");
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    return { g, w, h };
  };

  // ---------------------------------------------------------------- theme
  const themeBtn = $("#theme");
  const applyTheme = (t) => {
    root.dataset.theme = t;
    const other = t === "dark" ? "light" : "dark";
    setIcon(themeBtn, other === "light" ? "sun" : "moon");
    themeBtn.setAttribute("aria-label", `Switch to ${other} theme`);
    readInk();
    $('meta[name="theme-color"]').content = getComputedStyle(root).getPropertyValue("--bg").trim();
    redraws.forEach((f) => f());
  };
  themeBtn.addEventListener("click", () => {
    const t = root.dataset.theme === "dark" ? "light" : "dark";
    try { localStorage.setItem("unison-audio-theme", t); } catch { /* storage blocked */ }
    applyTheme(t);
  });

  // ---------------------------------------------------------------- hero waves
  // Every lane draws the same signal. A lane that is switched on starts out of
  // phase and slides into step with the source.
  const stage = $("#stage");
  const cv = $("canvas", stage);
  const lanes = $$(".lane", stage).map((el, i) => {
    const btn = $(".toggle", el);
    const on = !btn || btn.getAttribute("aria-checked") === "true";
    return { el, btn, state: $(".state", el), on, level: on ? 1 : 0, shift: still.matches ? 0 : [0, 95, -130, 0][i] };
  });
  let paused = false, visible = true, clock = 4, last = 0, frame = 0;

  const signal = (x, t) => {
    const swell = 0.6 + 0.24 * Math.sin(x * 0.0041 - t * 0.55) + 0.16 * Math.sin(x * 0.0097 - t * 0.9 + 1.3);
    return swell * (0.86 * Math.sin(x * 0.024 - t * 2.1) + 0.14 * Math.sin(x * 0.055 - t * 3.4));
  };

  const drawStage = () => {
    const { g, w } = fit(cv);
    const narrow = w <= 640;
    const { left, top } = cv.getBoundingClientRect();
    // Wide: between the name and the switch. Narrow: edge to edge under them.
    const x0 = narrow ? 0 : $("div", lanes[0].el).getBoundingClientRect().left - left + 150;
    const x1 = narrow ? w : lanes[1].btn.getBoundingClientRect().left - left - 28;
    g.lineCap = g.lineJoin = "round";
    lanes.forEach((lane, i) => {
      const r = lane.el.getBoundingClientRect();
      const y = r.top - top + r.height * (narrow ? 0.76 : 0.5);
      const amp = r.height * (narrow ? 0.22 : 0.38);
      const fade = (a, c) => {
        if (narrow) return alpha(c, a);
        const s = g.createLinearGradient(x0, 0, x1, 0);
        s.addColorStop(0, alpha(c, 0));
        s.addColorStop(0.16, alpha(c, a));
        s.addColorStop(0.94, alpha(c, a));
        s.addColorStop(1, alpha(c, 0));
        return s;
      };
      const trace = (k) => {
        g.beginPath();
        for (let x = x0; x <= x1 + 3; x += 3) {
          g.lineTo(x, y - signal((x - x0) * (narrow ? 1.7 : 1) + lane.shift, clock) * amp * lane.level * k);
        }
        g.stroke();
      };
      const colour = i === 0 ? ink.text : ink.accent;
      if (lane.level < 0.99) {
        g.lineWidth = 1.5;
        g.strokeStyle = fade(1 - lane.level, ink["line-strong"]);
        trace(1);
      }
      if (lane.level > 0.01) {
        g.lineWidth = 1;
        for (let n = 1; n <= 6; n++) {
          g.strokeStyle = fade(0.4 * (1 - n / 7) * lane.level, colour);
          trace(1 - n * 0.15);
        }
        g.lineWidth = 2.5;
        g.strokeStyle = fade(lane.level, colour);
        trace(1);
      }
    });
  };

  const tick = (now) => {
    frame = 0;
    const dt = Math.min(Math.max(now - last, 0) / 1000, 0.05);
    last = now;
    let moving = !paused;
    if (!paused) clock += dt;
    for (const l of lanes) {
      const goal = l.on && !paused ? 1 : 0;
      l.level += (goal - l.level) * (1 - Math.exp(-dt * 7));
      if (Math.abs(goal - l.level) < 0.004) l.level = goal; else moving = true;
      if (l.on && !paused) l.shift *= Math.exp(-dt * 3.2);
    }
    drawStage();
    if (moving && visible) frame = requestAnimationFrame(tick);
  };
  const wake = () => {
    if (still.matches) {
      for (const l of lanes) { l.level = l.on && !paused ? 1 : 0; l.shift = 0; }
      drawStage();
    } else if (!frame && visible) {
      last = performance.now();
      frame = requestAnimationFrame(tick);
    }
  };
  redraws.push(drawStage);

  const status = () => {
    const n = lanes.filter((l) => l.on).length;
    $("#stage-status").textContent = paused ? "Paused" : `Playing on ${n} device${n > 1 ? "s" : ""}`;
    for (const l of lanes) l.state.textContent = !l.on ? "Off" : paused ? "Paused" : l.btn ? "In step" : "Playing";
  };
  lanes.forEach((l, i) => l.btn && l.btn.addEventListener("click", () => {
    l.on = !l.on;
    if (l.on && l.level < 0.1) l.shift = i % 2 ? 120 : -120;
    l.btn.setAttribute("aria-checked", l.on);
    status();
    wake();
  }));
  $("#pause").addEventListener("click", (e) => {
    paused = !paused;
    setIcon(e.currentTarget, paused ? "play" : "pause");
    $("span", e.currentTarget).textContent = paused ? "Resume" : "Pause";
    status();
    wake();
  });
  new IntersectionObserver(([e]) => { visible = e.isIntersecting; if (visible) wake(); }).observe(stage);

  // ---------------------------------------------------------------- delay demo
  // The Bluetooth beat is always LATE ms behind. The slider delays the wired one.
  const LATE = 160, BEAT = 800, SPAN = BEAT * 2, LEAD = 70;
  const bench = $("#bench"), delay = $("#delay"), gap = $("#gap"), beatBtn = $("#beat");
  let audio = null, playing = false, startAt = 0, nextBeat = 0, timer = 0;

  const drawLane = (which, late) => {
    const { g, w, h } = fit($(`canvas[data-lane="${which}"]`, bench));
    const mid = h / 2;
    // Whole bars per beat, counted from the beat itself, so every hit looks the same.
    const perBeat = Math.round(w / 2 / 7), step = w / 2 / perBeat;
    const together = +delay.value === LATE;
    // While the beat plays, bars behind the playhead are bright.
    const head = playing && !still.matches ? ((audio.currentTime - startAt) * 1000) % (BEAT * 2) + LEAD : Infinity;
    const colour = together ? ink.good : which === "bt" ? ink.accent : ink.text;
    g.lineCap = "round";
    g.lineWidth = 2.5;
    for (let x = (((LEAD + late) / SPAN) * w) % step; x < w - 1; x += step) {
      if (x < 1.5) continue;
      const ms = (x / w) * SPAN;
      let v = 0;
      for (let b = LEAD; b < SPAN; b += BEAT) {
        const d = ms - b - late;
        if (d >= -1) v = Math.max(v, Math.exp(-Math.max(d, 0) / 95) * (0.8 + 0.2 * Math.cos(d / 11)));
      }
      const y = Math.max(v * (mid - 4), 0.5);
      g.strokeStyle = v < 0.03 ? ink["line-strong"] : alpha(colour, ms <= head ? 1 : 0.4);
      g.beginPath();
      g.moveTo(x, mid - y);
      g.lineTo(x, mid + y);
      g.stroke();
    }
  };
  const drawBench = () => { drawLane("bt", LATE); drawLane("wired", +delay.value); };
  redraws.push(drawBench);

  const onDelay = () => {
    const d = +delay.value, off = Math.abs(LATE - d);
    delay.style.setProperty("--p", (d / 300) * 100 + "%");
    delay.setAttribute("aria-valuetext", d + " ms");
    $("#delay-out").textContent = d + " ms delay";
    gap.textContent = off ? off + " ms apart" : "In unison";
    gap.classList.toggle("together", !off);
    drawBench();
  };
  delay.addEventListener("input", onDelay);
  $$(".step", bench).forEach((b) => b.addEventListener("click", () => {
    delay.value = +delay.value + +b.dataset.step;
    onDelay();
  }));

  const pluck = (at, freq) => {
    const osc = audio.createOscillator(), vol = audio.createGain();
    osc.type = "triangle";
    osc.frequency.value = freq;
    vol.gain.setValueAtTime(0, at);
    vol.gain.linearRampToValueAtTime(0.22, at + 0.003);
    vol.gain.exponentialRampToValueAtTime(0.0005, at + 0.16);
    osc.connect(vol).connect(audio.destination);
    osc.start(at);
    osc.stop(at + 0.18);
  };
  const schedule = () => {
    for (;;) {
      const t = startAt + (nextBeat * BEAT) / 1000;
      if (t > audio.currentTime + 0.1) return;
      const f = nextBeat % 2 ? 392 : 523.25;
      pluck(t + LATE / 1000, f);
      pluck(t + delay.value / 1000, f);
      nextBeat++;
    }
  };
  const animateBench = () => {
    if (!playing) return;
    drawBench();
    requestAnimationFrame(animateBench);
  };
  const stop = () => {
    playing = false;
    clearInterval(timer);
    setIcon(beatBtn, "play");
    $("span", beatBtn).textContent = "Play the beat";
    drawBench();
  };
  beatBtn.addEventListener("click", () => {
    if (playing) return stop();
    audio ||= new AudioContext();
    audio.resume();
    playing = true;
    nextBeat = 0;
    startAt = audio.currentTime + 0.08;
    schedule();
    timer = setInterval(schedule, 25);
    setIcon(beatBtn, "pause");
    $("span", beatBtn).textContent = "Stop the beat";
    if (!still.matches) animateBench();
  });
  // Background tabs throttle timers, which would make the beat stumble.
  document.addEventListener("visibilitychange", () => { if (document.hidden && playing) stop(); });

  // ---------------------------------------------------------------- example mixer
  $$(".mixer input").forEach((el) => {
    const show = () => {
      el.style.setProperty("--p", el.value + "%");
      el.nextElementSibling.textContent = el.value;
    };
    el.addEventListener("input", show);
    show();
  });

  // ---------------------------------------------------------------- copy, start
  $("#copy").addEventListener("click", async (e) => {
    const b = e.currentTarget;
    try {
      await navigator.clipboard.writeText($("#build").textContent);
      b.textContent = "Copied";
    } catch {
      getSelection().selectAllChildren($("#build"));
      b.textContent = "Selected";
    }
    setTimeout(() => { b.textContent = "Copy"; }, 1800);
  });

  still.addEventListener("change", wake);
  addEventListener("resize", () => redraws.forEach((f) => f()));
  document.fonts?.ready.then(() => redraws.forEach((f) => f()));
  applyTheme(root.dataset.theme);
  onDelay();
  status();
  wake();
})();
