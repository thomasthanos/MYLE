/** Two soft notes, rising when all went well and falling when not. */
export function chime(bad: boolean) {
  try {
    const audio = new AudioContext();
    const start = audio.currentTime + 0.05;
    (bad ? [659.25, 493.88] : [783.99, 1174.66]).forEach((frequency, index) => {
      const at = start + index * 0.13;
      for (const [type, ratio, volume] of [["sine", 1, 0.11], ["triangle", 2, 0.025]] as const) {
        const tone = audio.createOscillator();
        const gain = audio.createGain();
        tone.type = type;
        tone.frequency.value = frequency * ratio;
        gain.gain.setValueAtTime(0, at);
        gain.gain.linearRampToValueAtTime(volume, at + 0.012);
        gain.gain.exponentialRampToValueAtTime(0.0001, at + 0.75);
        tone.connect(gain).connect(audio.destination);
        tone.start(at);
        tone.stop(at + 0.8);
      }
    });
    setTimeout(() => void audio.close(), 1500);
  } catch {
    // No sound device: the notice is still there to read.
  }
}
