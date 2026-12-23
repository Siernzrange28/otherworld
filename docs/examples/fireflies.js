// Fireflies: every agent is a light over a dark meadow. A complete world in forty lines: copy it and change it.
import { AMBER, ROSE, needsPulse, hash, rgba, drawBadge } from '/engine.js';

export default {
  id: 'fireflies', name: 'Fireflies', accent: [190, 242, 100],

  // once, and again when the screen or the computers change: keep here what does not move
  init(env) {
    const { w, h } = env, back = env.makeCanvas(w, h), g = back.getContext('2d');
    const sky = g.createLinearGradient(0, 0, 0, h);
    sky.addColorStop(0, '#050914'); sky.addColorStop(1, '#0d2418');
    g.fillStyle = sky; g.fillRect(0, 0, w, h);
    g.strokeStyle = '#123322'; g.lineWidth = 2;
    for (let i = 0; i < w / 5; i++) {
      const x = hash('g' + i) * w, tall = h * (0.05 + 0.12 * hash('t' + i));
      g.beginPath(); g.moveTo(x, h); g.quadraticCurveTo(x, h - tall * 0.6, x + (hash('l' + i) - 0.5) * 40, h - tall); g.stroke();
    }
    return { back, spots: [] };
  },

  // every frame
  frame(ctx, state, env) {
    const { h, t, x0, x1, y0, agents } = env;
    ctx.drawImage(state.back, 0, 0, env.w, h);
    state.spots = [];
    agents.forEach((a, i) => {
      const seed = hash(a.id), moves = a.state === 'working' ? 1 : 0;       // only a working one drifts about
      const x = x0 + (x1 - x0) * (i + 0.5) / agents.length + Math.sin(t * 0.5 + seed * 9) * 40 * moves;
      const y = y0 + (h * 0.75 - y0) * (0.2 + 0.6 * seed) + Math.cos(t * 0.8 + seed * 7) * 26 * moves;
      const glow = a.state === 'needs' ? 0.5 + 0.5 * needsPulse(t, seed) : a.state === 'working' ? 0.6 + 0.3 * Math.sin(t * 3 + seed * 6) : 0.5;
      const color = a.state === 'needs' ? [255, 176, 32] : a.state === 'failed' ? [251, 113, 133] : a.color;
      const r = h * 0.07, light = ctx.createRadialGradient(x, y, 0, x, y, r);
      light.addColorStop(0, rgba(color, glow)); light.addColorStop(1, rgba(color, 0));
      ctx.fillStyle = light; ctx.fillRect(x - r, y - r, r * 2, r * 2);
      ctx.fillStyle = a.state === 'needs' ? AMBER : a.state === 'failed' ? ROSE : '#fdfff2';
      ctx.beginPath(); ctx.arc(x, y, h * 0.008, 0, Math.PI * 2); ctx.fill();
      if (a.state !== 'working') drawBadge(ctx, a.state, x + r * 0.35, y - r * 0.35, h * 0.014, a.color);
      state.spots.push({ id: a.id, x, y, r: r * 0.5 });                     // the page hangs the name here
    });
  },
};
