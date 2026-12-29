// The water from Linecheck and Amended, in black and white: glinting lines of light on black, or
// silver ones on white. It answers the pointer, a click and your voice. It moves only while someone
// is looking at it, and never costs much: a small canvas, 24 frames a second, and a still picture
// whenever motion would be a waste.

const VERT = "attribute vec2 p; void main() { gl_Position = vec4(p, 0.0, 1.0); }";
const FRAG = `
precision highp float;
uniform vec2 u_res;
uniform float u_time;
uniform float u_scroll;
uniform vec4 u_rip[4];
uniform float u_text;
uniform vec3 u_ptr;
uniform float u_dark;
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
vec2 warp(vec2 p, float t, float a) {
  p += a * vec2(sin(p.y * 1.9 + t * 0.31), cos(p.x * 1.7 - t * 0.27));
  p += a * 0.5 * vec2(sin(p.y * 3.3 - t * 0.23 + 1.7), cos(p.x * 3.1 + t * 0.29 + 0.4));
  return p;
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
  vec2 q = frag / u_res.y * 4.2 - vec2(0.0, u_scroll) + disp * 4.2;
  vec2 p = warp(q, t, 0.3);
  float a = edge(p, t * 0.5);
  float b = edge(warp(p * 1.35 + vec2(2.3, 7.1), t * 1.2, 0.18), t * 0.65);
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
    vec2 slope = vec2(edge(warp(q + vec2(0.02, 0.0), t, 0.3), t * 0.5), edge(warp(q + vec2(0.0, 0.02), t, 0.3), t * 0.5)) - a;
    float steep = length(slope) / 0.02;
    float d = a / max(steep, 0.6) / 0.036;
    vec2 lamp = normalize(mix(vec2(0.8 * cos(t * 0.21), 1.0), -reach + vec2(0.0, 0.001), clamp(near * 1.4, 0.0, 0.9)));
    float facing = dot(slope / max(length(slope), 1e-5), lamp);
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
const FRAME_MS = 1000 / 24;
const STILL_AT = 14;
const RIPPLES = 4;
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
  const program = gl.createProgram();
  gl.attachShader(program, shader(gl.VERTEX_SHADER, VERT));
  gl.attachShader(program, shader(gl.FRAGMENT_SHADER, FRAG));
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return null;
  gl.useProgram(program);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const position = gl.getAttribLocation(program, "p");
  gl.enableVertexAttribArray(position);
  gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
  const at = (name: string) => gl.getUniformLocation(program, name);
  const uRes = at("u_res");
  const uTime = at("u_time");
  const uScroll = at("u_scroll");
  const uRip = at("u_rip");
  const uText = at("u_text");
  const uPtr = at("u_ptr");
  const uDark = at("u_dark");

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

  const draw = (t: number) => {
    const k = Math.min(window.devicePixelRatio || 1, 1.5) * SCALE;
    const w = Math.max(1, Math.round(window.innerWidth * k));
    const h = Math.max(1, Math.round(window.innerHeight * k));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
      gl.viewport(0, 0, w, h);
    }
    const step = Math.min(1, Math.max(0, (performance.now() - fadeAt) / FADE_MS));
    shade = fadeFrom + (isDark() - fadeFrom) * step * step * (3 - 2 * step);
    gl.uniform2f(uRes, w, h);
    gl.uniform1f(uTime, t);
    gl.uniform1f(uText, Math.min(912, window.innerWidth) / window.innerWidth / 2);
    gl.uniform1f(uScroll, (window.scrollY / Math.max(window.innerHeight, 1)) * 1.2);
    gl.uniform3f(uPtr, shine.x * k, (window.innerHeight - shine.y) * k, calm.matches ? 0 : shine.on);
    gl.uniform1f(uDark, shade);
    gl.uniform4fv(uRip, rip);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    stats.frames++;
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
    const gap = now - last;
    if (gap < FRAME_MS - 2) return;
    // Software rendering shows up as frames that keep arriving late. Give up on motion then.
    slow = last && gap > 110 ? slow + 1 : Math.max(0, slow - 0.25);
    if (slow > 12) tooSlow = true;
    // The shine glides after the pointer, the same way at any frame rate.
    const glide = 1 - Math.exp(-Math.min(gap, 100) / 130);
    shine.x += (pointer.x - shine.x) * glide;
    shine.y += (pointer.y - shine.y) * glide;
    shine.on += (pointer.on - shine.on) * glide;
    last = now;
    draw(seconds(now));
  };

  // Changing theme fades at full speed, also while the water rests.
  let fading = 0;
  let repaint = 0;
  let after = 0;
  const fade = () => {
    fading = 0;
    if (lost || document.hidden) return;
    draw(raf ? seconds(performance.now()) : calm.matches ? STILL_AT : seconds(pausedAt || performance.now()));
    if (performance.now() - fadeAt < FADE_MS) fading = requestAnimationFrame(fade);
  };

  function settle(why: string) {
    cancelAnimationFrame(raf);
    raf = 0;
    if (stats.moving) pausedAt = performance.now();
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
    last = 0;
    stats.moving = true;
    stats.why = "moving";
    raf = requestAnimationFrame(frame);
  };

  const drop = (x: number, y: number, strength: number) => {
    const k = canvas.width / window.innerWidth;
    rip.set([x * k, (window.innerHeight - y) * k, seconds(performance.now()), strength], (next++ % RIPPLES) * 4);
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
  listen(window, "scroll", touch);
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
    drop(x, window.innerHeight * 0.45, side === "said" ? 0.7 : 1);
    touch();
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
