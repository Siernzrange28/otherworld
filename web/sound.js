// Sound in, a few numbers out. Off until you turn it on. It listens to one input (a microphone hears the room; on Linux a
// "Monitor of ..." input hears what the computer plays) and turns it into band levels and kicks for the worlds.
// Nothing is recorded, kept or sent anywhere: the numbers below are all that ever leaves this file.

const BANDS = 16;

export class Sound {
  constructor() {
    this.ctx = null; this.an = null; this.stream = null; this.on = false; this.label = ''; this.device = ''; this.error = '';
    this.o = { level: 0, bass: 0, mid: 0, high: 0, bands: new Float32Array(BANDS) };
    this.out = { level: 0, bass: 0, mid: 0, high: 0, kick: 0, beat: 0, kicks: 0, since: 99, bands: this.o.bands };
    this.flux = []; this.was = 0; this.last = -1; this.hit = 0; this.turn = 0;
  }
  async inputs() {
    try { return (await navigator.mediaDevices.enumerateDevices()).filter(d => d.kind === 'audioinput' && d.deviceId); } catch { return []; }
  }
  // true: it listens. false: it could not, see `error`. null: another start or a stop came in between, and that one counts.
  async start(deviceId) {
    this.stop();
    const turn = this.turn;
    let stream = null;
    const drop = () => { if (stream) stream.getTracks().forEach(t => t.stop()); return null; };
    if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
      this.error = 'The browser only allows sound on the hub’s own screen.';
      return false;
    }
    const plain = { echoCancellation: false, noiseSuppression: false, autoGainControl: false };
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: deviceId ? { ...plain, deviceId: { exact: deviceId } } : plain });
      if (turn !== this.turn) return drop();
      if (!deviceId) {
        // the first time: if there is an input that carries what the computer plays, take that one
        const own = (await this.inputs()).find(d => /monitor of/i.test(d.label));
        if (own && turn === this.turn) { drop(); stream = null; stream = await navigator.mediaDevices.getUserMedia({ audio: { ...plain, deviceId: { exact: own.deviceId } } }); }
        if (turn !== this.turn) return drop();
      }
      this.stream = stream;
      this.ctx = new AudioContext({ latencyHint: 'interactive' });
      this.an = this.ctx.createAnalyser();
      this.an.fftSize = 2048; this.an.smoothingTimeConstant = 0.55; this.an.minDecibels = -92; this.an.maxDecibels = -18;
      this.ctx.createMediaStreamSource(this.stream).connect(this.an);
      this.freq = new Uint8Array(this.an.frequencyBinCount); this.time = new Float32Array(this.an.fftSize);
      const track = stream.getAudioTracks()[0];
      this.device = track.getSettings().deviceId || deviceId || ''; this.label = track.label || 'Microphone';
      track.addEventListener('ended', () => { if (this.stream === stream) { this.stop(); this.error = 'The sound input went away.'; } });
      const nyq = this.ctx.sampleRate / 2, n = this.an.frequencyBinCount;
      this.edges = Array.from({ length: BANDS + 1 }, (_, i) => Math.round(30 * Math.pow(500, i / BANDS) / nyq * n));
      this.on = true; this.error = '';
      return true;
    } catch (e) {
      if (turn !== this.turn) return drop();
      drop(); this.stop();
      this.error = e && e.name === 'NotAllowedError' ? 'Sound is blocked. Allow the microphone for this page.'
        : e && e.name === 'NotFoundError' ? 'No microphone or sound input found.' : 'Could not open the sound input.';
      return false;
    }
  }
  stop() {
    this.turn++;
    if (this.stream) this.stream.getTracks().forEach(t => t.stop());
    if (this.ctx) this.ctx.close().catch(() => {});
    this.stream = null; this.ctx = null; this.an = null; this.on = false;
  }
  span(f0, f1) {
    const nyq = this.ctx.sampleRate / 2, n = this.freq.length;
    const a = Math.max(1, Math.floor(f0 / nyq * n)), b = Math.min(n - 1, Math.ceil(f1 / nyq * n));
    let s = 0;
    for (let i = a; i <= b; i++) s += this.freq[i];
    return s / ((b - a + 1) * 255);
  }
  // once per frame
  update(dt, now) {
    const o = this.o, e = this.out;
    if (!this.on || !this.an) {
      for (const k of ['level', 'bass', 'mid', 'high']) o[k] = o[k] < 0.002 ? 0 : o[k] * 0.9;
      for (let i = 0; i < BANDS; i++) o.bands[i] = o.bands[i] < 0.002 ? 0 : o.bands[i] * 0.9;
    } else {
      this.an.getByteFrequencyData(this.freq); this.an.getFloatTimeDomainData(this.time);
      let rms = 0;
      for (let i = 0; i < this.time.length; i += 2) rms += this.time[i] * this.time[i];
      const level = Math.min(1, Math.sqrt(rms / (this.time.length / 2)) * 4.5);
      const bass = this.span(35, 140), mid = this.span(300, 2500), high = this.span(5000, 14000);
      const go = (a, b, up, down) => a + (b - a) * (b > a ? up : down);
      o.level = go(o.level, level, 0.5, 0.08); o.bass = go(o.bass, bass, 0.6, 0.12);
      o.mid = go(o.mid, mid, 0.4, 0.1); o.high = go(o.high, high, 0.6, 0.18);
      for (let i = 0; i < BANDS; i++) {
        let s = 0, n = 0;
        for (let j = this.edges[i]; j <= Math.max(this.edges[i], this.edges[i + 1] - 1); j++) { s += this.freq[j]; n++; }
        o.bands[i] = go(o.bands[i], Math.min(1, s / (n * 255) * 1.25), 0.55, 0.1);
      }
      // a kick: the bass rises faster than it did over the last second
      const rise = Math.max(0, bass - this.was); this.was = bass;
      this.flux.push(rise); if (this.flux.length > 60) this.flux.shift();
      const m = this.flux.reduce((a, b) => a + b, 0) / this.flux.length;
      const sd = Math.sqrt(this.flux.reduce((a, b) => a + (b - m) * (b - m), 0) / this.flux.length);
      if (rise > m + 2.2 * sd && rise > 0.035 && bass > 0.25 && now - this.last > 0.18) {
        this.last = now; this.hit = Math.min(1, 0.45 + rise * 5); e.kicks++; e.since = -dt;
      }
    }
    e.since += dt;
    e.level = o.level; e.bass = o.bass; e.mid = o.mid; e.high = o.high;
    e.beat = e.since < 0.4 ? Math.exp(-e.since / 0.08) : 0;
    e.kick = e.since < 0.4 ? this.hit * Math.exp(-e.since / 0.12) : 0;
    return e;
  }
}

// The chime: two soft notes, made on the spot. The browser lets a page make sound only after somebody touched it once.
let bell = null;
export async function chime() {
  try {
    bell = bell || new AudioContext();
    if (bell.state === 'suspended') await bell.resume();
    if (bell.state !== 'running') return false;
    const t0 = bell.currentTime + 0.02;
    for (const [f, at] of [[659.25, 0], [987.77, 0.16]]) {
      const osc = bell.createOscillator(), g = bell.createGain();
      osc.type = 'sine'; osc.frequency.value = f;
      g.gain.setValueAtTime(0, t0 + at); g.gain.linearRampToValueAtTime(0.16, t0 + at + 0.012); g.gain.exponentialRampToValueAtTime(0.0006, t0 + at + 1.1);
      osc.connect(g).connect(bell.destination); osc.start(t0 + at); osc.stop(t0 + at + 1.2);
    }
    return true;
  } catch { return false; }
}
