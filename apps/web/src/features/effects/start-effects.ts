import { toast } from 'sonner'
import type { Devices } from './devices'
import { goOn, needsConsent } from './failure'
import type { PictureOutput } from './picture'
import { startPicture } from './picture'
import type { Settings } from './settings'
import { startSound } from './sound'
import { imageRead, readSettings, watchSettings } from './storage'

export interface Outputs {
  /** Missing without a camera. */
  picture?: PictureOutput
  /** Missing without a microphone. */
  sound?: MediaStreamTrack
  /** What the user has to know about the picture. */
  notice?: string
}

export interface Effects {
  readonly outputs: Outputs
  /** Resolves when another camera can open, because phones often allow only one. */
  releaseCamera: () => Promise<void>
  setCamera: (camera: MediaStreamTrack) => void
}

/**
 * Puts the stored settings on camera and microphone, and follows their changes until the signal aborts.
 * Resolves with the first outputs. If these would show a room that should be hidden, it calls `onConsentNeeded` and waits for `proceed`.
 * Rejects when the signal aborts before. The caller owns the devices.
 */
export async function startEffects(
  { camera, microphone, sound: openedWith }: Devices,
  signal: AbortSignal,
  onConsentNeeded: (proceed: () => void) => void,
  onChange: (outputs: Outputs) => void,
): Promise<Effects> {
  await imageRead
  signal.throwIfAborted()
  let applied: Settings = { ...readSettings(), sound: openedWith }
  let isStarted = false
  let notice: string | undefined

  function outputs(): Outputs {
    const shown = picture && goOn(picture.output, applied.picture)
    return { ...shown, sound: sound?.track }
  }
  function tell() {
    const next = outputs().notice
    if (next && next !== notice) toast.warning(next)
    notice = next
  }
  function changed() {
    if (!isStarted) return
    tell()
    onChange(outputs())
  }
  function follow(next: Settings) {
    const former = applied
    applied = next
    if (next.picture !== former.picture) picture?.change(next.picture)
    // The same failure can mean something else with other settings
    if (outputs().notice !== notice) changed()
    if (next.sound !== former.sound) sound?.change(next.sound)
  }

  const [picture, sound] = await Promise.all([
    camera && startPicture(camera, applied.picture, changed, signal),
    microphone &&
      startSound(microphone, applied.sound, changed).then((started) => {
        if (signal.aborted) started.stop()
        else signal.addEventListener('abort', started.stop)
        return started
      }),
  ])
  signal.throwIfAborted()
  if (picture && needsConsent(picture.output, applied.picture)) {
    await new Promise<void>((proceed, reject) => {
      signal.addEventListener('abort', () => reject(signal.reason))
      onConsentNeeded(proceed)
    })
    // The user has just read it
    notice = outputs().notice
  }
  isStarted = true
  tell()
  signal.addEventListener('abort', watchSettings(follow))
  follow(readSettings())
  return {
    get outputs() {
      return outputs()
    },
    releaseCamera: async () => picture?.releaseCamera(),
    setCamera: (camera) => picture?.setCamera(camera),
  }
}
