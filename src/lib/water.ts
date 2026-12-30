// The water from Linecheck and Amended, in black and white: glinting lines of light on black, or
// silver ones on white. It answers the pointer, a click and your voice. It moves only while someone
// is looking at it, and never costs much: a small canvas, 24 frames a second, and a still picture
// whenever motion would be a waste. Only what answers the person follows the display's own rate.

const VERT = "attribute vec2 p; void main() { gl_Position = vec4(p, 0.0, 1.0); }";
/** How far the lines reach past the screen, in heights of it: as far as a ripple and the pointer bend them. */
const REACH = 0.07;
/** Their size next to the picture. Soft as they are, a smaller texture looks the same and costs less than half. */
const FINE = 2 / 3;
const SHARED = `
precision highp float;
uniform vec2 u_res;
uniform float u_time;
uniform float u_scroll;
vec2 warp(vec2 p, float t, float a) {
  p += a * vec2(sin(p.y * 1.9 + t * 0.31), cos(p.x * 1.7 - t * 0.27));
  p += a * 0.5 * vec2(sin(p.y * 3.3 - t * 0.23 + 1.7), cos(p.x * 3.1 + t * 0.29 + 0.4));
  return p;
}`;
// Finding the lines is most of the work, and they only drift. So they go into a texture first, which
// reaches past the screen on all sides. Per pixel: how far to a line of the first layer (red, green
// and blue add up, because one colour has too few steps) and to one of the second (alpha).
const LINES = `${SHARED}
uniform float u_reach;
vec2 hash2(vec2 p) {
  p = vec2(dot(p, vec2(127.1, 311.7)), dot(p, vec2(269.5, 183.3)));
  return fract(sin(p) * 43758.5453);
}
float edge(vec2 p, float t) {
  vec2 i = floor(p), f = fract(p);
  float d1 = 8.0, d2 = 8.0;
  for (int y = -1; y <= 1; y++) {
    for (int x = -1; x <= 1; x++) {
      vec2 g = vec2(float(x), float(y));
      vec2 o = 0.5 + 0.42 * sin(t + 6.2831853 * hash2(i + g));
      vec2 r = g + o - f;
      float d = dot(r, r);
      if (d < d1) { d2 = d1; d1 = d; } else if (d < d2) { d2 = d; }
    }
  }
  return sqrt(d2) - sqrt(d1);
}
void main() {
  vec2 p = warp((gl_FragCoord.xy / ${FINE} - u_reach) / u_res.y * 4.2 - vec2(0.0, u_scroll), u_time, 0.3);
  float a = edge(p, u_time * 0.5);
  float b = edge(warp(p * 1.35 + vec2(2.3, 7.1), u_time * 1.2, 0.18), u_time * 0.65);
  gl_FragColor = vec4(clamp(a / 0.06 - vec3(0.0, 1.0, 2.0), 0.0, 1.0), b / 0.15);
}`;
// The light on them is cheap, and it is what the pointer and the ripples move.
const LIGHT = `${SHARED}
uniform sampler2D u_lines;
uniform vec2 u_size;
uniform vec2 u_from;
uniform vec4 u_rip[4];
uniform float u_text;
uniform vec3 u_ptr;
uniform float u_dark;
vec2 lines(vec2 at) {
  vec4 c = texture2D(u_lines, (at + u_from) / u_size);
  return vec2((c.r + c.g + c.b) * 0.06, c.a * 0.15);
}
void main() {
  vec2 frag = gl_FragCoord.xy;
  float t = u_time;
  vec2 disp = vec2(0.0);
  float ring = 0.0;
  for (int k = 0; k < 4; k++) {
    vec4 r = u_rip[k];
    float age = t - r.z;
    if (r.w > 0.0 && age > 0.0 && age < 4.0) {
      vec2 v = (frag - r.xy) / u_res.y;
      float dist = length(v);
      float front = age * 0.32;
      float env = exp(-abs(dist - front) * 12.0) * exp(-age * 0.9) * r.w;
      float w = sin((dist - front) * 60.0);
      disp += v / max(dist, 0.001) * w * env * 0.05;
      ring += env * (0.55 + 0.45 * w);
    }
  }
  // The pointer bends the water like a lens and brings the shine with it.
  vec2 reach = (frag - u_ptr.xy) / u_res.y;
  float near = exp(-dot(reach, reach) * 11.0) * u_ptr.z;
  disp -= reach * near * 0.16;
  vec2 at = frag + disp * u_res.y;
  vec2 ab = lines(at);
  float a = ab.x, b = ab.y;
  float la = pow(smoothstep(0.17, 0.0, a), 1.6), lb = pow(smoothstep(0.13, 0.0, b), 1.6);
  // Two layers of lines, brightest where they cross: the glints of a pool floor.
  float c = pow(la * 0.55 + lb * 0.35 + la * lb * 1.3, 1.35) * 1.15;
  vec2 s = frag / u_res;
  float light = smoothstep(1.25, 0.05, length((s - vec2(0.5, 1.08)) * vec2(0.9, 1.25)));
  float breathe = 0.85 + 0.15 * sin(t * 0.25);
  float glow = c / (1.0 + 0.9 * c);
  float depth = glow * 0.5 * (mix(0.45, 1.0, light) + 0.55 * near) * breathe + clamp(ring, 0.0, 1.0) * 0.55;
  // Words stay easy to read: the shine is quieter where the page has its text.
  float calm = mix(0.3, 1.0, smoothstep(u_text, u_text + 0.1, abs(s.x - 0.5)));
  float day = 1.0 - clamp(depth * 0.4 + 0.012 * light, 0.0, 0.5);
  float night = 0.036 + depth * 0.42 * mix(0.6, 1.0, calm) + 0.02 * light + 0.022 * near;
  if (a < 0.09) {
    // Each line is a thread of glass: a dark rim, and a bright core that catches a moving lamp.
    float next = 0.02 / 4.2 * u_res.y;
    vec2 slope = vec2(lines(at + vec2(next, 0.0)).x, lines(at + vec2(0.0, next)).x) - a;
    float steep = length(slope) / 0.02;
    float d = a / max(steep, 0.6) / 0.036;
    vec2 lamp = normalize(mix(vec2(0.8 * cos(t * 0.21), 1.0), -reach + vec2(0.0, 0.001), clamp(near * 1.4, 0.0, 0.9)));
    float facing = dot(slope / max(length(slope), 1e-5), lamp);
    vec2 p = warp(at / u_res.y * 4.2 - vec2(0.0, u_scroll), t, 0.3);
    float gleam = pow(0.5 + 0.5 * sin(dot(p, vec2(1.7, 1.1)) - t * 0.9), 3.5) * mix(0.5, 1.0, light);
    gleam = clamp(gleam + near * 0.85 + ring * 0.6, 0.0, 1.0);
    float rim = smoothstep(0.1, 0.7, d) * smoothstep(1.15, 0.75, d) * (0.62 - 0.38 * facing) * (0.12 + 0.68 * gleam) * calm;
    float off = (d - 0.28 * facing) * 2.6, core = exp(-off * off);
    day = mix(day, 0.16, rim * 0.8);
    day = mix(day, 1.0, core * (0.25 + 0.75 * gleam));
    night = mix(night, 0.5, rim * 0.6);
    night = mix(night, 1.0, core * (0.16 + 0.84 * gleam) * calm);
  }
  float shade = mix(day, night, u_dark);
  shade += (fract(sin(dot(frag, vec2(12.9898, 78.233))) * 43758.5453) - 0.5) * 0.01;
  gl_FragColor = vec4(vec3(shade), 1.0);
}`;

const SCALE = 0.8;
/** 24 pictures a second. A refresh may come a little early. */
const FRAME_MS = 1000 / 24 - 2;
const STILL_AT = 14;
const RIPPLES = 4;
/** The shader lets go of a ripple after so many seconds. */
const RIPPLE_LIFE = 4;
/** Light to dark and back. The same time as `--fade` in tokens.css. */
export const FADE_MS = 200;
/** With nobody touching the mouse or keyboard for this long, the water settles. */
const SETTLE_MS = 45_000;

interface Battery extends EventTarget {
  charging: boolean;
  level: number;
}

export interface WaterStats {
  frames: number;
  moving: boolean;
  why: string;
}

export function startWater(canvas: HTMLCanvasElement): { stop(): void; stats: WaterStats } | null {
  const gl = canvas.getContext("webgl", { alpha: false, antialias: false, depth: false, stencil: false, powerPreference: "low-power" });
  if (!gl) return null;

  const shader = (type: number, source: string) => {
    const s = gl.createShader(type)!;
    gl.shaderSource(s, source);
    gl.compileShader(s);
    return s;
  };
  const build = <Name extends string>(source: string, names: Name[]) => {
    const program = gl.createProgram();
    gl.attachShader(program, shader(gl.VERTEX_SHADER, VERT));
    gl.attachShader(program, shader(gl.FRAGMENT_SHADER, source));
    gl.bindAttribLocation(program, 0, "p");
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;
    const at = Object.fromEntries(names.map((name) => [name, gl.getUniformLocation(program, `u_${name}`)]));
    return { program, at: at as Record<Name, WebGLUniformLocation | null> };
  };
  const lines = build(LINES, ["res", "time", "scroll", "reach"]);
  const light = build(LIGHT, ["res", "time", "scroll", "size", "from", "rip", "text", "ptr", "dark"]);
  if (!lines || !light) return null;
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
  // The lines on show, and the next ones in the making.
  const sheet = () => ({ texture: gl.createTexture(), target: gl.createFramebuffer(), time: -Infinity, scroll: NaN });
  let shown = sheet();
  let coming = sheet();
  let reach = 0;
  let wide = 0;
  let high = 0;
  let made = 0;

  const calm = window.matchMedia("(prefers-reduced-motion: reduce)");
  const stats: WaterStats = { frames: 0, moving: false, why: "starting" };
  const rip = new Float32Array(RIPPLES * 4);
  const began = performance.now();
  let raf = 0;
  let last = 0;
  let next = 0;
  let focused = document.hasFocus();
  let lowBattery = false;
  let touched = performance.now();
  let slow = 0;
  let scrolled = false;
  let dropped = -Infinity;
  // The time between two refreshes, on average: after one without a picture, and after one with. When drawing
  // makes the display miss refreshes, the whole page stutters. Then it draws every second one, or every
  // third, until the water has rested. A few late ones mean nothing.
  let tick = 0;
  let quiet = 1000 / 60;
  let busy = quiet;
  let wait = 0;
  // Without a graphics card the processor would have to paint every frame. One picture will do.
  const info = gl.getExtension("WEBGL_debug_renderer_info");
  const renderer = info ? String(gl.getParameter(info.UNMASKED_RENDERER_WEBGL)) : "";
  let tooSlow = /swiftshader|llvmpipe|softpipe|software|basic render/i.test(renderer) && !window.location.search.includes("water=move");
  let lost = false;
  let paused = 0;
  let pausedAt = 0;

  const isDark = () => (document.documentElement.dataset.theme === "dark" ? 1 : 0);
  let shade: number = isDark();
  let fadeFrom = shade;
  let fadeAt = -Infinity;
  // Where the pointer is, and where the shine has got to on its way there.
  const pointer = { x: 0, y: 0, on: 0 };
  const shine = { x: 0, y: 0, on: 0 };

  const seconds = (now: number) => (now - began - paused) / 1000;

  // What answers the person is drawn as often as the display shows a picture: a change of theme, a scroll,
  // a ripple, the shine on its way to the pointer. Everything else waits for its turn, 24 times a second.
  const changing = () => Math.abs(isDark() - shade) > 0.001;
  const answering = (now: number) =>
    changing() ||
    scrolled ||
    seconds(now) - dropped < RIPPLE_LIFE ||
    Math.abs(pointer.x - shine.x) + Math.abs(pointer.y - shine.y) > 0.5 ||
    Math.abs(pointer.on - shine.on) > 0.004;

  /** Makes the next part of the coming lines. */
  const make = (t: number, scroll: number, part: number) => {
    if (!made) Object.assign(coming, { time: t, scroll });
    const rows = Math.min(high - made, Math.ceil(high * part));
    gl.useProgram(lines.program);
    gl.bindFramebuffer(gl.FRAMEBUFFER, coming.target);
    gl.viewport(0, 0, wide, high);
    gl.enable(gl.SCISSOR_TEST);
    gl.scissor(0, made, wide, rows);
    gl.uniform2f(lines.at.res, canvas.width, canvas.height);
    gl.uniform1f(lines.at.time, coming.time);
    gl.uniform1f(lines.at.scroll, coming.scroll);
    gl.uniform1f(lines.at.reach, reach);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.disable(gl.SCISSOR_TEST);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    made += rows;
  };
  const show = () => {
    [shown, coming] = [coming, shown];
    made = 0;
  };
  // The drift takes even steps, however often it is drawn.
  const due = (t: number) => t - coming.time >= FRAME_MS / 1000;

  /** One picture. `part` is how much of the next lines to make with it; without it the water rests. */
  const draw = (t: number, part = 0) => {
    const k = Math.min(window.devicePixelRatio || 1, 1.5) * SCALE;
    const w = Math.max(1, Math.round(window.innerWidth * k));
    const h = Math.max(1, Math.round(window.innerHeight * k));
    const step = !part || due(t);
    if (step && (canvas.width !== w || canvas.height !== h)) {
      canvas.width = w;
      canvas.height = h;
      reach = Math.ceil(h * REACH);
      wide = Math.round((w + 2 * reach) * FINE);
      high = Math.round((h + 2 * reach) * FINE);
      for (const { texture, target } of [shown, coming]) {
        gl.bindTexture(gl.TEXTURE_2D, texture);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, wide, high, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        gl.bindFramebuffer(gl.FRAMEBUFFER, target);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
      }
      shown.scroll = NaN;
      made = 0;
    }
    const scroll = (window.scrollY / Math.max(window.innerHeight, 1)) * 1.2;
    if (part && step && made >= high) show();
    // Lines that scrolled out of reach, or stand for another moment, are no use: make them all, now.
    if (!(Math.abs(scroll - shown.scroll) < REACH * 4.2 && (part || Math.abs(t - shown.time) < 0.2))) {
      made = 0;
      make(t, scroll, 1);
      show();
    }
    const faded = Math.min(1, Math.max(0, (performance.now() - fadeAt) / FADE_MS));
    shade = fadeFrom + (isDark() - fadeFrom) * faded * faded * (3 - 2 * faded);
    gl.useProgram(light.program);
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.bindTexture(gl.TEXTURE_2D, shown.texture);
    gl.uniform2f(light.at.res, canvas.width, canvas.height);
    gl.uniform1f(light.at.time, t);
    gl.uniform1f(light.at.text, Math.min(912, window.innerWidth) / window.innerWidth / 2);
    gl.uniform1f(light.at.scroll, scroll);
    gl.uniform2f(light.at.size, wide / FINE, high / FINE);
    gl.uniform2f(light.at.from, reach, reach + ((shown.scroll - scroll) * canvas.height) / 4.2);
    gl.uniform3f(light.at.ptr, shine.x * k, (window.innerHeight - shine.y) * k, calm.matches ? 0 : shine.on);
    gl.uniform1f(light.at.dark, shade);
    gl.uniform4fv(light.at.rip, rip);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    stats.frames++;
    scrolled = false;
    if (part && made < high) make(t, scroll, step && made ? 1 : part);
  };

  const reasonToRest = (): string | null => {
    if (lost) return "lost";
    if (document.hidden) return "hidden";
    if (calm.matches) return "reduced motion";
    if (!focused) return "not in front";
    if (lowBattery) return "low battery";
    if (tooSlow) return "slow graphics";
    if (performance.now() - touched > SETTLE_MS) return "idle";
    return null;
  };

  const frame = (now: number) => {
    const rest = reasonToRest();
    if (rest) return settle(rest);
    raf = requestAnimationFrame(frame);
    const live = answering(now);
    const beat = Math.min(Math.max(now - tick, 0), 100);
    if (tick !== last) quiet += (beat - quiet) * 0.05;
    else if (live && !changing()) busy += (Math.min(beat, 2 * quiet) - busy) * 0.02;
    if (!live) busy = quiet;
    tick = now;
    if (busy > quiet * 1.1) {
      wait = Math.min(FRAME_MS, wait + quiet * (wait ? 1 : 1.5));
      busy = quiet;
    }
    // The shine glides after the pointer, the same way at any frame rate.
    const glide = 1 - Math.exp(-beat / 130);
    shine.x += (pointer.x - shine.x) * glide;
    shine.y += (pointer.y - shine.y) * glide;
    shine.on += (pointer.on - shine.on) * glide;
    const gap = now - last;
    if (live ? gap < wait : !due(seconds(now))) return;
    // Software rendering shows up as frames that keep arriving late. Give up on motion then.
    slow = last && gap > Math.max(80, 3.3 * quiet) ? slow + 1 : Math.max(0, slow - 0.25);
    if (slow > 12) tooSlow = true;
    last = now;
    draw(seconds(now), live ? Math.min(1, gap / FRAME_MS) : 1);
  };

  // Changing theme fades at full speed, also while the water rests.
  let fading = 0;
  let repaint = 0;
  let after = 0;
  const fade = () => {
    fading = 0;
    if (lost || document.hidden) return;
    if (!raf) draw(calm.matches ? STILL_AT : seconds(pausedAt || performance.now()));
    if (performance.now() - fadeAt < FADE_MS) fading = requestAnimationFrame(fade);
  };

  function settle(why: string) {
    cancelAnimationFrame(raf);
    raf = 0;
    if (stats.moving || !pausedAt) pausedAt = performance.now();
    stats.moving = false;
    stats.why = why;
    // One picture is enough while it rests.
    if (!lost && !document.hidden) draw(calm.matches ? STILL_AT : seconds(pausedAt || performance.now()));
  }

  const wake = () => {
    const rest = reasonToRest();
    if (rest) return settle(rest);
    if (raf) return;
    if (pausedAt) paused += performance.now() - pausedAt;
    pausedAt = 0;
    last = wait = 0;
    tick = performance.now();
    stats.moving = true;
    stats.why = "moving";
    raf = requestAnimationFrame(frame);
  };

  const drop = (x: number, y: number, strength: number) => {
    // Time stands still while it rests, so a ripple from then would turn up later, out of nowhere.
    if (!raf) return;
    const k = canvas.width / window.innerWidth;
    dropped = seconds(performance.now());
    rip.set([x * k, (window.innerHeight - y) * k, dropped, strength], (next++ % RIPPLES) * 4);
  };

  const cleanup: (() => void)[] = [];
  const listen = (target: EventTarget, type: string, fn: (ev: Event) => void) => {
    target.addEventListener(type, fn, { passive: true });
    cleanup.push(() => target.removeEventListener(type, fn));
  };
  const touch = () => {
    touched = performance.now();
    // While it has another reason to rest, the picture is already there. Painting it again would only cost.
    if (!raf && !reasonToRest()) wake();
  };
  listen(document, "visibilitychange", wake);
  listen(window, "focus", () => {
    focused = true;
    touch();
  });
  listen(window, "blur", () => {
    // Moving into the bar preview frame is not leaving.
    if (document.activeElement instanceof HTMLIFrameElement) return;
    focused = false;
    wake();
  });
  // Without a graphics card the browser leaves out what a panel covers. If the panel moves afterwards,
  // because it slid in, a font arrived or the window changed, a still picture never fills the gap.
  // So paint once more when things have settled.
  const afterwards = () => {
    clearTimeout(after);
    after = window.setTimeout(() => {
      if (!raf && !lost && !document.hidden) draw(calm.matches ? STILL_AT : seconds(pausedAt || performance.now()));
    }, 150);
  };
  listen(document, "animationend", afterwards);
  listen(document, "animationcancel", afterwards);
  listen(window, "load", afterwards);
  if (document.fonts) listen(document.fonts, "loadingdone", afterwards);
  try {
    const moved = new PerformanceObserver(afterwards);
    moved.observe({ type: "layout-shift", buffered: true });
    cleanup.push(() => moved.disconnect());
  } catch {
    // Only Chromium, and so the Windows app, can tell. The other three signs do elsewhere.
  }
  listen(window, "resize", () => {
    if (!raf) wake();
  });
  listen(window, "scroll", () => {
    scrolled = true;
    touch();
  });
  listen(window, "pointermove", (ev) => {
    const { clientX, clientY, pointerType } = ev as PointerEvent;
    if (pointerType !== "touch") {
      // Coming in from outside, the shine starts where the pointer is.
      if (!pointer.on && shine.on < 0.05) Object.assign(shine, { x: clientX, y: clientY });
      Object.assign(pointer, { x: clientX, y: clientY, on: 1 });
    }
    touch();
  });
  listen(document.documentElement, "pointerleave", () => (pointer.on = 0));
  listen(window, "keydown", touch);
  listen(window, "uttered:shade", () => {
    // Without a graphics card a frame can take longer than the whole fade. Slip the canvas out,
    // paint the new picture once, and bring it back, so that the page itself fades smoothly.
    if (tooSlow && !calm.matches && canvas.animate) {
      const now = Number(getComputedStyle(canvas).opacity);
      canvas.animate({ opacity: [now, 0, now] }, FADE_MS);
      clearTimeout(repaint);
      repaint = window.setTimeout(() => {
        fadeAt = -Infinity;
        if (!lost && !document.hidden) draw(seconds(pausedAt || performance.now()));
      }, FADE_MS / 2);
      return;
    }
    fadeFrom = shade;
    fadeAt = performance.now();
    if (!fading) fading = requestAnimationFrame(fade);
  });
  // A press sends a ripple through the water; a button or row sends a stronger one.
  listen(window, "pointerdown", (ev) => {
    focused = true;
    touch();
    if (calm.matches) return;
    const { clientX, clientY, target } = ev as PointerEvent;
    drop(clientX, clientY, target instanceof Element && target.closest("button, a, label") ? 1 : 0.6);
  });
  // Your voice lands on the left and the finished text on the right, like the two halves of an entry.
  listen(window, "uttered:ripple", (ev) => {
    const side = (ev as CustomEvent<"said" | "written">).detail;
    const x = window.innerWidth * (side === "said" ? 0.16 : 0.84);
    touch();
    drop(x, window.innerHeight * 0.45, side === "said" ? 0.7 : 1);
  });
  calm.addEventListener("change", wake);
  cleanup.push(() => calm.removeEventListener("change", wake));
  listen(canvas, "webglcontextlost", (ev) => {
    ev.preventDefault();
    lost = true;
    settle("lost");
    canvas.style.opacity = "0";
  });

  const battery = (navigator as Navigator & { getBattery?: () => Promise<Battery> }).getBattery;
  battery?.call(navigator).then(
    (b) => {
      const read = () => {
        lowBattery = !b.charging && b.level <= 0.3;
        wake();
      };
      read();
      listen(b, "chargingchange", read);
      listen(b, "levelchange", read);
    },
    () => undefined,
  );

  wake();
  return {
    stats,
    stop() {
      cancelAnimationFrame(raf);
      cancelAnimationFrame(fading);
      clearTimeout(repaint);
      clearTimeout(after);
      cleanup.forEach((fn) => fn());
    },
  };
}

export const ripple = (side: "said" | "written") => window.dispatchEvent(new CustomEvent("uttered:ripple", { detail: side }));
