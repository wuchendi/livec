export const FILTERS = [
  'none',
  'warm',
  'cool',
  'film',
  'vivid',
  'mono',
] as const
export const BACKGROUNDS = ['none', 'blur', 'gradient', 'image'] as const

/** Amounts go from 0 to 1. */
export interface PictureSettings {
  smooth: number
  brighten: number
  filter: (typeof FILTERS)[number]
  /** Of the filter. */
  strength: number
  background: (typeof BACKGROUNDS)[number]
  /** Of the background. */
  blur: number
  /** The background for `image`. */
  image?: Blob
}

export interface SoundSettings {
  denoise: boolean
  enhance: boolean
  /** 1 changes nothing; at most 2. */
  volume: number
}

export interface Settings {
  picture: PictureSettings
  sound: SoundSettings
}

export const DEFAULTS: Settings = {
  picture: {
    smooth: 0,
    brighten: 0,
    filter: 'none',
    strength: 0.8,
    background: 'none',
    blur: 0.6,
  },
  sound: { denoise: true, enhance: false, volume: 1 },
}
