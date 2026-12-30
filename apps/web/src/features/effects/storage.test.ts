import { act, renderHook } from '@testing-library/react'
import { beforeEach, expect, it, vi } from 'vitest'
import { DEFAULTS } from './settings'

const files = new Map<string, Response>()
const IMAGE = new Blob(['picture'], { type: 'image/jpeg' })

/** Reads the storage like a new visit. */
async function visit() {
  vi.resetModules()
  const { imageRead, useSettings, toBackground } = await import('./storage')
  const { result } = renderHook(() => useSettings())
  return {
    settings: () => result.current[0],
    change: (settings: typeof DEFAULTS) =>
      act(() => result.current[1](settings)),
    imageRead: () => act(() => imageRead),
    second: renderHook(() => useSettings()).result,
    toBackground,
  }
}

beforeEach(() => {
  vi.restoreAllMocks()
  localStorage.clear()
  files.clear()
  vi.stubGlobal('caches', {
    open: async () => ({
      match: async (key: string) => files.get(key),
      put: async (key: string, response: Response) =>
        void files.set(key, response),
    }),
  })
})

it('keeps the choices and the picture for the next visit', async () => {
  const first = await visit()
  expect(first.settings()).toEqual(DEFAULTS)
  const settings = {
    picture: {
      ...DEFAULTS.picture,
      smooth: 0.5,
      background: 'image' as const,
      image: IMAGE,
    },
    sound: { denoise: false, enhance: true, volume: 2 },
  }
  first.change(settings)
  expect(first.second.current[0]).toEqual(settings)
  await vi.waitFor(() => expect(files.size).toBe(1))

  const next = await visit()
  await next.imageRead()
  const { image, ...picture } = next.settings().picture
  expect(await image!.text()).toBe('picture')
  expect({ ...picture, image: IMAGE }).toEqual(settings.picture)
  expect(next.settings().sound).toEqual(settings.sound)
})

it('replaces broken values field by field', async () => {
  localStorage.setItem(
    'effects',
    JSON.stringify({
      picture: { smooth: 2, brighten: 0.3, filter: 'sepia', background: 4 },
      sound: { denoise: 'no', volume: 1.5 },
    }),
  )
  expect((await visit()).settings()).toEqual({
    picture: { ...DEFAULTS.picture, brighten: 0.3 },
    sound: { ...DEFAULTS.sound, volume: 1.5 },
  })
})

it.each(['{', 'null', '3', '{"picture":null,"sound":"loud"}'])(
  'starts with the defaults after %s',
  async (stored) => {
    localStorage.setItem('effects', stored)
    expect((await visit()).settings()).toEqual(DEFAULTS)
  },
)

it('takes the gradient when the own picture is gone', async () => {
  localStorage.setItem('effects', '{"picture":{"background":"image"}}')
  const { settings, imageRead } = await visit()
  await imageRead()
  expect(settings().picture.background).toBe('gradient')
})

it('keeps the picture that is chosen while the stored one is read', async () => {
  files.set('/effects/background', new Response('old'))
  const { settings, change, imageRead } = await visit()
  change({ ...DEFAULTS, picture: { ...DEFAULTS.picture, image: IMAGE } })
  await imageRead()
  expect(settings().picture.image).toBe(IMAGE)
})

it('holds the choices for the page where storage is refused', async () => {
  const refuse = () => {
    throw new DOMException('', 'SecurityError')
  }
  vi.stubGlobal('localStorage', { getItem: refuse, setItem: refuse })
  vi.stubGlobal('caches', { open: async () => refuse() })
  const { settings, change, imageRead } = await visit()
  await imageRead()
  const settingsNow = {
    ...DEFAULTS,
    picture: { ...DEFAULTS.picture, smooth: 1, image: IMAGE },
  }
  change(settingsNow)
  expect(settings()).toEqual(settingsNow)
})

it.each([
  [4000, 1000, 1920, 480],
  [800, 600, 800, 600],
])('makes a background of %i×%i', async (width, height, toWidth, toHeight) => {
  const close = vi.fn()
  vi.stubGlobal('createImageBitmap', async () => ({ width, height, close }))
  const sizes: number[] = []
  vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation(function (
    this: HTMLCanvasElement,
    done,
  ) {
    sizes.push(this.width, this.height)
    done(IMAGE)
  })
  const { toBackground } = await visit()
  expect(await toBackground(new Blob())).toBe(IMAGE)
  expect(sizes).toEqual([toWidth, toHeight])
  expect(close).toHaveBeenCalled()
})

it('refuses a file that is no picture', async () => {
  vi.stubGlobal('createImageBitmap', async () => {
    throw new DOMException('', 'InvalidStateError')
  })
  const { toBackground } = await visit()
  await expect(toBackground(new Blob(['text']))).rejects.toThrow(
    '打不开这个文件，请选择一张图片',
  )
})
