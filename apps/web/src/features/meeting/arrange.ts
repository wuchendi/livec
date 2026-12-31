export const GAP = 8
/** Narrower tiles show too little. */
const MIN_WIDTH = 144

export interface Arrangement {
  columns: number
  /** Of each tile, in pixels. */
  width: number
  /** Whether the tiles need more height than there is. */
  isScrolling: boolean
}

/** Finds the columns that give the largest 16:9 tiles in this space. When these are too small, two columns scroll. */
export function arrange(
  count: number,
  width: number,
  height: number,
): Arrangement {
  const inRow = (columns: number) => (width - GAP * (columns - 1)) / columns
  let best = { columns: 1, width: 0 }
  for (let columns = 1; columns <= count; columns++) {
    const rows = Math.ceil(count / columns)
    const tileHeight = (height - GAP * (rows - 1)) / rows
    const tile = Math.floor(Math.min(inRow(columns), (tileHeight * 16) / 9))
    if (tile > best.width) best = { columns, width: tile }
  }
  if (best.width >= MIN_WIDTH) return { ...best, isScrolling: false }
  const columns = Math.min(count, 2)
  const tile = Math.max(0, Math.floor(inRow(columns)))
  return { columns, width: tile, isScrolling: true }
}
