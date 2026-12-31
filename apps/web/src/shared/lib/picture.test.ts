import { afterEach, expect, it, vi } from 'vitest'
import { toJpeg } from './picture'

afterEach(() => vi.restoreAllMocks())

it.each([
  [4000, 3000, 960, 720],
  [3000, 1000, 1280, 427],
  [640, 360, 640, 360],
])('shrinks %i×%i to fit', async (width, height, toWidth, toHeight) => {
  vi.stubGlobal('createImageBitmap', async () => ({
    width,
    height,
    close: () => {},
  }))
  const sizes: unknown[] = []
  vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation(function (
    this: HTMLCanvasElement,
    done,
    type,
  ) {
    sizes.push(this.width, this.height, type)
    done(new Blob())
  })
  await toJpeg(new Blob(), 1280, 720)
  expect(sizes).toEqual([toWidth, toHeight, 'image/jpeg'])
})
