import { create } from 'zustand'
import { toJpeg } from '@/shared/lib/picture'
import type { PictureSettings, Settings } from './settings'
import { BACKGROUNDS, DEFAULTS, FILTERS } from './settings'

const KEY = 'effects'
const CACHE = 'effects'
const IMAGE = '/effects/background'
const MAX_SIZE = 1920

const amount = (value: unknown, fallback: number, max = 1) =>
  typeof value === 'number' && value >= 0 && value <= max ? value : fallback
const flag = (value: unknown, fallback: boolean) =>
  typeof value === 'boolean' ? value : fallback
const choice = <T>(options: readonly T[], value: unknown, fallback: T) =>
  options.includes(value as T) ? (value as T) : fallback

function read(): Settings {
  let stored: Record<string, Record<string, unknown> | undefined> | null = null
  try {
    stored = JSON.parse(localStorage.getItem(KEY) ?? 'null')
  } catch {
    // Refused or broken
  }
  const { picture, sound } = DEFAULTS
  const p = stored?.picture
  const s = stored?.sound
  return {
    picture: {
      smooth: amount(p?.smooth, picture.smooth),
      brighten: amount(p?.brighten, picture.brighten),
      filter: choice(FILTERS, p?.filter, picture.filter),
      strength: amount(p?.strength, picture.strength),
      background: choice(BACKGROUNDS, p?.background, picture.background),
      blur: amount(p?.blur, picture.blur),
    },
    sound: {
      denoise: flag(s?.denoise, sound.denoise),
      enhance: flag(s?.enhance, sound.enhance),
      volume: amount(s?.volume, sound.volume, 2),
    },
  }
}

const useStore = create(read)

const changePicture = (change: Partial<PictureSettings>) =>
  useStore.setState(({ picture }) => ({ picture: { ...picture, ...change } }))

async function readImage() {
  const response = await (await caches.open(CACHE)).match(IMAGE)
  return response?.blob()
}

async function writeImage(image: Blob) {
  await (await caches.open(CACHE)).put(IMAGE, new Response(image))
}

/** Resolves when the own picture of an earlier visit is in the settings. */
export const imageRead = Promise.resolve()
  .then(readImage)
  .catch(() => undefined)
  .then((image) => {
    const { picture } = useStore.getState()
    // The user may have chosen another one meanwhile
    if (picture.image) return
    if (image) changePicture({ image })
    else if (picture.background === 'image')
      // Without a background, the room would show without a word
      changePicture({ background: 'gradient' })
  })

/** Where the browser refuses to store, the choices hold for the page. */
function changeSettings(settings: Settings) {
  const { image } = settings.picture
  if (image && image !== useStore.getState().picture.image)
    void writeImage(image).catch(() => {})
  useStore.setState(settings)
  try {
    localStorage.setItem(
      KEY,
      JSON.stringify({
        ...settings,
        picture: { ...settings.picture, image: undefined },
      }),
    )
  } catch {
    // Refused or full
  }
}

/** For code outside of components. */
export const readSettings = useStore.getState
/** Returns how to stop. */
export const watchSettings = useStore.subscribe

/** The choices of this device and their setter, the same for all users of the hook. */
export const useSettings = () => [useStore(), changeSettings] as const

/** Makes a background of a file of the user. Rejects with a text for the user. */
export const toBackground = (file: Blob) => toJpeg(file, MAX_SIZE, MAX_SIZE)
