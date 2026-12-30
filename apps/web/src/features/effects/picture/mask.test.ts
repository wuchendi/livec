import { expect, it } from 'vitest'
import { blendMask } from './mask'

const blend = (old: number, next: number) => {
  const mask = Float32Array.of(old)
  blendMask(mask, Float32Array.of(next))
  return mask[0]!
}

it('weakens flicker', () => {
  expect(blend(0.5, 0.6) - 0.5).toBeLessThan(0.06)
  expect(blend(0.5, 0.4) - 0.5).toBeGreaterThan(-0.06)
})

it('follows a movement at once', () => {
  expect(blend(0, 1)).toBe(1)
  expect(blend(1, 0)).toBe(0)
})

it('reaches a lasting change', () => {
  const mask = Float32Array.of(0.4)
  for (let i = 0; i < 10; i++) blendMask(mask, Float32Array.of(0.6))
  expect(mask[0]).toBeCloseTo(0.6, 2)
})
