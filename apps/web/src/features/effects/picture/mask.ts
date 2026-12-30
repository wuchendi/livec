/** Mixes the next mask into `mask`, against flicker. The old one counts less where something moved. */
export function blendMask(mask: Float32Array, next: Float32Array) {
  for (let i = 0; i < mask.length; i++) {
    const change = next[i]! - mask[i]!
    mask[i]! += change * (0.45 + 0.55 * Math.min(1, Math.abs(change) * 2))
  }
}
