import { expect, it } from 'vitest'
import { arrange, GAP } from './arrange'

const COUNTS = Array.from({ length: 10 }, (_, index) => index + 1)

const heightOf = (
  count: number,
  { columns, width }: ReturnType<typeof arrange>,
) => {
  const rows = Math.ceil(count / columns)
  return (rows * width * 9) / 16 + (rows - 1) * GAP
}

it.each([
  ['a computer', 1160, 580],
  ['a computer beside the chat', 820, 580],
  ['a wide window', 1800, 500],
  ['a tall window', 700, 1200],
  ['an upright phone', 328, 540],
])('fits up to 10 people into %s', (_, width, height) => {
  for (const count of COUNTS) {
    const found = arrange(count, width, height)
    expect(found.isScrolling).toBe(false)
    const { columns } = found
    expect(columns * found.width + (columns - 1) * GAP).toBeLessThanOrEqual(
      width,
    )
    expect(heightOf(count, found)).toBeLessThanOrEqual(height)
  }
})

it.each([
  ['wide', 1160, 580, [1, 2, 2, 2, 3, 3, 3, 3, 3, 4]],
  ['tall', 500, 1200, [1, 1, 1, 1, 1, 1, 1, 1, 2, 2]],
])('chooses the columns in a %s space', (_, width, height, columns) =>
  expect(COUNTS.map((count) => arrange(count, width, height).columns)).toEqual(
    columns,
  ),
)

it('scrolls two columns on a phone that lies on its side', () => {
  expect(arrange(10, 708, 190)).toEqual({
    columns: 2,
    width: 350,
    isScrolling: true,
  })
  expect(arrange(2, 708, 190).isScrolling).toBe(false)
})

it('waits for a size', () =>
  expect(arrange(3, 0, 0)).toEqual({ columns: 2, width: 0, isScrolling: true }))
