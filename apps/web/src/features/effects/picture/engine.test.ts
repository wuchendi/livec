import { beforeEach, expect, it, vi } from 'vitest'
import type { PictureSettings } from '../settings'
import { DEFAULTS } from '../settings'
import { createEngine } from './engine'
import type { Canvas, Picture } from './painter'
import { chooseMode, outputSize } from './painter'
import { pump } from './pump'

const painter = vi.hoisted(() => ({
  setImage: vi.fn(),
  setMask: vi.fn(),
  draw: vi.fn(),
  close: vi.fn(),
}))
const segmenter = vi.hoisted(() => ({ segment: vi.fn(), close: vi.fn() }))
const load = vi.hoisted(() => vi.fn())
vi.mock('./painter', async (original) => ({
  ...(await original<object>()),
  createPainter: () => painter,
}))
vi.mock('./segmenter', () => ({ loadSegmenter: load }))

const camera = {} as Picture
const change = (
  id: number,
  settings: Partial<PictureSettings>,
  imageId = 0,
) => ({ id, imageId, settings: { ...DEFAULTS.picture, ...settings } })

let now = 0
/** Draws for a while on a device that needs `cost` ms for each picture. */
function drawFor(
  engine: ReturnType<typeof createEngine>,
  ms: number,
  cost: number,
) {
  painter.draw.mockImplementation(() => void (now += cost))
  for (const end = now + ms; now < end; ) engine.draw(camera, 1280, 720)
}

beforeEach(() => {
  vi.resetAllMocks()
  vi.spyOn(performance, 'now').mockImplementation(() => now)
  load.mockResolvedValue(segmenter)
  segmenter.segment.mockImplementation(() => ({
    values: Float32Array.of(1),
    width: 1,
    height: 1,
  }))
})

it('draws nothing before the background is ready', async () => {
  let ready = (_: unknown) => {}
  load.mockReturnValue(new Promise((resolve) => (ready = resolve)))
  const engine = createEngine({} as Canvas)
  const changed = engine.change(change(1, { background: 'blur' }))
  expect(engine.draw(camera, 1280, 720)).toBeUndefined()
  ready(segmenter)
  await changed
  expect(engine.draw(camera, 1280, 720)).toEqual({ id: 1, isReduced: false })
  expect(painter.setMask).toHaveBeenCalledBefore(painter.draw)
})

it('keeps the former settings while the next ones load, and skips outdated ones', async () => {
  const engine = createEngine({} as Canvas)
  await engine.change(change(1, { smooth: 1 }))
  expect(load).not.toHaveBeenCalled()
  let ready = (_: unknown) => {}
  load.mockReturnValue(new Promise((resolve) => (ready = resolve)))
  const blur = engine.change(change(2, { background: 'blur' }))
  const gradient = engine.change(change(3, { background: 'gradient' }))
  expect(engine.draw(camera, 1280, 720)?.id).toBe(1)
  ready(segmenter)
  await Promise.all([blur, gradient])
  expect(engine.draw(camera, 1280, 720)?.id).toBe(3)
  expect(load).toHaveBeenCalledOnce()
})

it('ignores a failure of outdated settings, and loads again', async () => {
  const engine = createEngine({} as Canvas)
  load.mockRejectedValueOnce(new Error('offline'))
  const blur = engine.change(change(1, { background: 'blur' }))
  await engine.change(change(2, { smooth: 1 }))
  await expect(blur).resolves.toBeUndefined()
  await engine.change(change(3, { background: 'blur' }))
  expect(engine.draw(camera, 1280, 720)?.id).toBe(3)

  const broken = createEngine({} as Canvas)
  load.mockRejectedValueOnce(new Error('offline'))
  await expect(
    broken.change(change(1, { background: 'blur' })),
  ).rejects.toThrow('offline')
})

it('decodes an image once, and replaces a broken one', async () => {
  const bitmap = { width: 100, height: 50, close: vi.fn() }
  const decode = vi.fn().mockResolvedValueOnce(bitmap)
  vi.stubGlobal('createImageBitmap', decode.mockRejectedValue(new Error()))
  const engine = createEngine({} as Canvas)
  const image = new Blob(['picture'])
  await engine.change(change(1, { background: 'image', image }, 1))
  await engine.change(change(2, { background: 'image', image, smooth: 1 }, 1))
  expect(painter.setImage.mock.calls).toEqual([[bitmap]])
  expect(bitmap.close).toHaveBeenCalledOnce()
  await engine.change(change(3, { background: 'image', image }, 2))
  expect(painter.setImage).toHaveBeenLastCalledWith(undefined)
})

it('has no image before one is chosen, and none after it was taken away', async () => {
  const bitmap = { width: 100, height: 50, close: vi.fn() }
  vi.stubGlobal('createImageBitmap', vi.fn().mockResolvedValue(bitmap))
  const engine = createEngine({} as Canvas)
  await engine.change(change(1, { background: 'image' }))
  expect(engine.draw(camera, 1280, 720)?.id).toBe(1)
  const image = new Blob(['picture'])
  await engine.change(change(2, { background: 'image', image }, 1))
  await engine.change(change(3, { background: 'image' }, 2))
  expect(painter.setImage.mock.calls).toEqual([
    [undefined],
    [bitmap],
    [undefined],
  ])
})

it('replaces a missing image by the gradient, never by the room', () => {
  expect(chooseMode('image', false)).toBe(chooseMode('gradient', false))
  expect(chooseMode('image', true)).not.toBe(chooseMode('gradient', true))
  expect(chooseMode('image', false)).not.toBe(chooseMode('none', false))
})

it.each([
  ['the browser is slow to take the pictures', 10, 60, true],
  ['the camera is slow', 70, 0, false],
])('when %s, it takes a step or not', async (_, wait, write, isReduced) => {
  const engine = createEngine({} as Canvas)
  await engine.change(change(1, { smooth: 1 }))
  painter.draw.mockImplementation(() => void (now += 5))
  const picture = () => ({ close: () => {} }) as VideoFrame
  let left = 100
  const reader = {
    read: async () => {
      now += wait
      return left-- ? { value: picture() } : { done: true }
    },
  } as ReadableStreamDefaultReader<VideoFrame>
  const writer = {
    write: async () => void (now += write),
  } as unknown as WritableStreamDefaultWriter<VideoFrame>
  let drawn: ReturnType<typeof engine.draw>
  await pump(
    reader,
    writer,
    (source, waited) => {
      drawn = engine.draw(source, 1280, 720, true, waited)
      return picture()
    },
    () => {},
  )
  expect(drawn?.isReduced).toBe(isReduced)
})

it('searches the person less often on a slow device, but at once in another view', async () => {
  const engine = createEngine({} as Canvas)
  await engine.change(change(1, { background: 'blur' }))
  drawFor(engine, 4200, 60)
  expect(engine.draw(camera, 1280, 720)).toEqual({ id: 1, isReduced: true })
  segmenter.segment.mockClear()
  for (let i = 0; i < 6; i++) engine.draw(camera, 1280, 720)
  expect(segmenter.segment).toHaveBeenCalledTimes(3)

  for (const view of [
    () => engine.resetMask(),
    () => engine.draw(camera, 720, 1280),
  ]) {
    engine.draw(camera, 1280, 720)
    segmenter.segment.mockClear()
    view()
    engine.draw(camera, 720, 1280)
    expect(segmenter.segment).toHaveBeenCalled()
  }
})

it('starts again with full effects when others are chosen', async () => {
  const engine = createEngine({} as Canvas)
  await engine.change(change(1, { brighten: 1 }))
  drawFor(engine, 4200, 60)
  await engine.change(change(2, { brighten: 0.5 }))
  expect(engine.draw(camera, 1280, 720)?.isReduced).toBe(true)
  await engine.change(change(3, { smooth: 1 }))
  expect(engine.draw(camera, 1280, 720)?.isReduced).toBe(false)
})

it('releases everything, also what is still loading', async () => {
  const engine = createEngine({} as Canvas)
  const changed = engine.change(change(1, { background: 'blur' }))
  engine.close()
  await changed
  expect(painter.close).toHaveBeenCalledOnce()
  expect(segmenter.close).toHaveBeenCalledOnce()
  expect(engine.draw(camera, 1280, 720)).toBeUndefined()
})

it('makes the output smaller, but not below a width of 640', () => {
  expect(outputSize(1920, 1080, false)).toEqual({ width: 1920, height: 1080 })
  expect(outputSize(1920, 1080, true)).toEqual({ width: 960, height: 540 })
  expect(outputSize(1280, 720, true)).toEqual({ width: 640, height: 360 })
  expect(outputSize(720, 1280, true)).toEqual({ width: 640, height: 1138 })
  expect(outputSize(480, 640, true)).toEqual({ width: 480, height: 640 })
})
