import { expect, it, vi } from 'vitest'
import { createTimeline, pump } from './pump'

const picture = () => ({ close: vi.fn() }) as unknown as VideoFrame

function streams(pictures: VideoFrame[], write = async () => {}) {
  const readable = new ReadableStream<VideoFrame>({
    start(controller) {
      for (const p of pictures) controller.enqueue(p)
      controller.close()
    },
  })
  return [
    readable.getReader(),
    new WritableStream<VideoFrame>({ write }).getWriter(),
  ] as const
}

it('closes the pictures of the camera and the drawn ones', async () => {
  const taken = [picture(), picture()]
  const drawn = picture()
  const onWritten = vi.fn()
  // Nothing is drawn while effects load
  const draw = vi.fn().mockReturnValueOnce(undefined).mockReturnValue(drawn)
  await pump(...streams(taken), draw, onWritten)
  for (const p of [...taken, drawn]) expect(p.close).toHaveBeenCalled()
  expect(onWritten).toHaveBeenCalledOnce()
})

it('closes them also when drawing or writing fails', async () => {
  const [first, second, drawn] = [picture(), picture(), picture()]
  const onWritten = vi.fn()
  const fail = () => {
    throw new Error('broken')
  }
  await expect(pump(...streams([first]), fail, onWritten)).rejects.toThrow()
  await expect(
    pump(...streams([second], async () => fail()), () => drawn, onWritten),
  ).rejects.toThrow()
  for (const p of [first, second, drawn]) expect(p.close).toHaveBeenCalled()
  expect(onWritten).not.toHaveBeenCalled()
})

it('keeps timestamps, and never goes back for another camera', () => {
  const next = createTimeline()
  expect([next(5000, true), next(40_000, false)]).toEqual([5000, 40_000])
  expect([next(100, true), next(33_100, false)]).toEqual([73_333, 106_333])
  expect(next(900_000, true)).toBe(900_000)
})
