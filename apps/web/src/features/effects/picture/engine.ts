import { blendMask } from './mask'
import type { Pace, Step } from './pace'
import { createPace } from './pace'
import type { Canvas, Picture } from './painter'
import { createPainter } from './painter'
import type { Segmenter } from './segmenter'
import { loadSegmenter } from './segmenter'
import type { Change, Drawn } from './way'

const MAX_IMAGE = 1920

/** Decodes an own background, scaled to what a texture can hold everywhere. */
async function decode(image?: Blob): Promise<ImageBitmap | undefined> {
  if (!image) return
  try {
    const full = await createImageBitmap(image)
    const scale = MAX_IMAGE / Math.max(full.width, full.height)
    if (scale >= 1) return full
    const small = await createImageBitmap(full, {
      resizeWidth: Math.max(1, Math.round(full.width * scale)),
      resizeHeight: Math.max(1, Math.round(full.height * scale)),
      resizeQuality: 'high',
    })
    full.close()
    return small
  } catch {
    // Not a picture. The gradient replaces it, because giving up would show the room
    return
  }
}

function stepsFor({ settings }: Change): Step[] {
  return [
    ...(settings.background !== 'none'
      ? (['halfMasks', 'thirdMasks'] as const)
      : []),
    ...(settings.smooth ? (['coarseSkin'] as const) : []),
    'smallOutput',
  ]
}

export type Engine = ReturnType<typeof createEngine>

/** Draws the pictures of a camera with effects into the canvas. Used in the worker and in the page. */
export function createEngine(canvas: Canvas) {
  const painter = createPainter(canvas)
  let current: Change | undefined
  let latestId = 0
  let isClosed = false
  let pace: Pace = createPace([])
  let loading: Promise<Segmenter> | undefined
  let segmenter: Segmenter | undefined
  let image: { id: number; bitmap: Promise<ImageBitmap | undefined> }
  let shownImageId: number | undefined
  let mask: Float32Array | undefined
  let turn = 0
  let size = ''
  let lastEnd: number | undefined

  /** For another view, which the old mask does not fit. */
  function resetMask() {
    mask = undefined
    turn = 0
  }

  function findPerson(source: Picture, width: number, height: number) {
    const taken = pace.taken
    const every = taken.has('thirdMasks') ? 3 : taken.has('halfMasks') ? 2 : 1
    if (turn++ % every) return
    const next = segmenter!.segment(source, width, height)
    if (mask?.length === next.values.length) blendMask(mask, next.values)
    else mask = next.values
    painter.setMask(mask, next.width, next.height)
  }

  return {
    /** Takes the settings once everything for them is loaded. Until then, pictures keep the former ones. */
    async change(change: Change) {
      latestId = change.id
      const { background, image: blob } = change.settings
      const isOutdated = () => isClosed || change.id !== latestId
      if (background !== 'none') loading ??= loadSegmenter()
      if (background === 'image' && image?.id !== change.imageId)
        image = { id: change.imageId, bitmap: decode(blob) }
      if (background !== 'none')
        try {
          segmenter = await loading
        } catch (error) {
          loading = undefined
          if (!isOutdated()) throw error
        }
      const bitmap = background === 'image' ? await image.bitmap : undefined
      if (isOutdated()) return
      if (background === 'image' && shownImageId !== change.imageId) {
        painter.setImage(bitmap)
        bitmap?.close()
        shownImageId = change.imageId
      }
      const steps = stepsFor(change)
      if (!current || stepsFor(current).join() !== steps.join())
        pace = createPace(steps)
      if (current?.settings.background === 'none') resetMask()
      current = change
    },
    resetMask,
    /** Draws nothing until the first settings are ready. Pictures that are not counted say nothing about the pace. With `waited`, all time since the former picture counts as work, except this wait for the camera. */
    draw(
      source: Picture,
      width: number,
      height: number,
      isCounted = true,
      waited?: number,
    ): Drawn | undefined {
      if (!current) return
      const began = performance.now()
      if (size !== `${width}x${height}`) {
        size = `${width}x${height}`
        resetMask()
      }
      if (current.settings.background !== 'none')
        findPerson(source, width, height)
      painter.draw(source, width, height, current.settings, pace.taken)
      const now = performance.now()
      const isWhole = waited !== undefined && lastEnd !== undefined
      const cost = isWhole ? now - lastEnd! - waited! : now - began
      if (isCounted) pace.add(now, cost)
      lastEnd = now
      return { id: current.id, isReduced: pace.taken.size > 0 }
    },
    close() {
      isClosed = true
      current = undefined
      loading?.then(
        (loaded) => loaded.close(),
        () => {},
      )
      painter.close()
    },
  }
}
