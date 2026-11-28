// The page's sound: an AudioWorklet that plays what the worker sends.
// Chunks arrive at the machine's own rate (65,536 a second from the Game
// Boy, 44,744 from the NES, 49,716 from the PC) and in bursts, as the
// worker runs; they are kept in a ring and read out at the output's rate
// by linear interpolation, a little faster or slower as the ring fills
// or empties, so that it neither runs dry nor falls behind. How much is
// kept in hand grows each time it runs dry (a machine whose translator
// stops it for tens of milliseconds at a time needs more than one that
// runs evenly), to a sixth of a second at most. A slow
// high-pass takes off the steady level some chips' outputs sit at.
class Machine extends AudioWorkletProcessor {
  constructor() {
    super();
    this.size = 1 << 16;
    this.ring = [new Float32Array(this.size), new Float32Array(this.size)];
    this.write = 0;
    this.read = 0;
    this.rate = sampleRate;
    this.started = false;
    // (Seconds kept in hand.)
    this.want = 0.08;
    // (What is in hand, evened out over a second or so.)
    this.level = 0;
    this.dc = [0, 0];
    this.port.onmessage = ({ data }) => {
      // (The longest wait for a message, by the output's own clock.)
      if (this.cameAt !== undefined) this.waited = Math.max(this.waited || 0, (currentTime - this.cameAt) * 1000);
      this.cameAt = currentTime;
      if (data.rate !== this.rate) {
        this.rate = data.rate;
        this.write = 0;
        this.read = 0;
        this.started = false;
      }
      const { channels, data: samples } = data;
      for (let i = 0; i < samples.length; i += channels) {
        const w = this.write & (this.size - 1);
        this.ring[0][w] = samples[i];
        this.ring[1][w] = channels > 1 ? samples[i + 1] : samples[i];
        this.write++;
      }
      // (Too far behind: skip to what is kept in hand from the end.)
      // (After a stop the machine makes up what it missed, and all of it
      // comes at once: what is in hand well beyond the aim is passed over.)
      if (this.write - this.read > this.rate * (this.want + 0.08)) {
        this.read = this.write - this.rate * this.want;
        this.level = this.rate * this.want;
        this.skipped = (this.skipped || 0) + 1;
      }
    };
  }
  process(_, outputs) {
    const out = outputs[0];
    const n = out[0].length;
    const held = this.write - this.read;
    // (Each second the page is told how it went: the least and most kept
    // in hand, how long nothing came out, what it aims to keep.)
    const ms = held / this.rate * 1000;
    this.least = Math.min(this.least ?? ms, ms);
    this.most = Math.max(this.most ?? ms, ms);
    if (this.wasStarted && !(this.started && held >= 2)) this.dry = (this.dry || 0) + n / sampleRate * 1000;
    this.count = (this.count || 0) + n;
    if (this.count >= sampleRate) {
      this.port.postMessage({ least: this.least, most: this.most, dry: this.dry || 0, want: this.want * 1000, waited: this.waited || 0, bend: [this.bentLeast || 0, this.bentMost || 0], skipped: this.skipped || 0 });
      this.skipped = 0;
      this.bentLeast = this.bentMost = undefined;
      this.waited = 0;
      this.count = 0; this.least = this.most = undefined; this.dry = 0;
    }
    // (Start once a little is in hand; stop when it runs dry.)
    if (!this.started && held > this.rate * this.want) {
      this.started = true;
      this.level = held;
    }
    if (this.started && held < 2) {
      this.started = false;
      this.want = Math.min(0.16, this.want + 0.02);
    }
    this.wasStarted = this.wasStarted || this.started;
    if (!this.started) return true;
    // (The speed follows the level evened out, and by half a percent at
    // most: following what is in hand from moment to moment, as chunks
    // come and go, made the pitch waver.)
    const want = this.rate * this.want;
    this.level += (held - this.level) * 0.003;
    const bend = Math.max(-0.005, Math.min(0.005, (this.level - want) / want * 0.01));
    this.bentLeast = Math.min(this.bentLeast ?? bend, bend);
    this.bentMost = Math.max(this.bentMost ?? bend, bend);
    const step = (this.rate / sampleRate) * (1 + bend);
    for (let i = 0; i < n; i++) {
      if (this.write - this.read < 2) break;
      const at = Math.floor(this.read), f = this.read - at;
      for (let c = 0; c < out.length; c++) {
        const r = this.ring[Math.min(c, 1)];
        const v = r[at & (this.size - 1)] * (1 - f) + r[(at + 1) & (this.size - 1)] * f;
        this.dc[c] += (v - this.dc[c]) * 0.0005;
        out[c][i] = (v - this.dc[c]) * 0.5;
      }
      this.read += step;
    }
    return true;
  }
}
registerProcessor('machine', Machine);
