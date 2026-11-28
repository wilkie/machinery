// The page's sound: an AudioWorklet that plays what the worker sends.
// Chunks arrive at the machine's own rate (65,536 a second from the Game
// Boy, 44,744 from the NES, 49,716 from the PC) and in bursts, as the
// worker runs; they are kept in a ring and read out at the output's rate
// by linear interpolation, a little faster or slower as the ring fills
// or empties, so that it neither runs dry nor falls behind. How much is
// kept in hand grows each time it runs dry (a machine whose translator
// stops it for tens of milliseconds at a time needs more than one that
// runs evenly), to three tenths of a second at most. A slow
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
    this.want = 0.1;
    this.dc = [0, 0];
    this.port.onmessage = ({ data }) => {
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
      if (this.write - this.read > this.rate * (this.want + 0.3)) this.read = this.write - this.rate * this.want;
    };
  }
  process(_, outputs) {
    const out = outputs[0];
    const n = out[0].length;
    const held = this.write - this.read;
    // (Start once a little is in hand; stop when it runs dry.)
    if (!this.started && held > this.rate * this.want * 0.8) this.started = true;
    if (this.started && held < 2) {
      this.started = false;
      this.want = Math.min(0.3, this.want + 0.04);
    }
    if (!this.started) return true;
    const want = this.rate * this.want;
    const step = (this.rate / sampleRate) * (1 + Math.max(-0.02, Math.min(0.02, (held - want) / want * 0.02)));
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
