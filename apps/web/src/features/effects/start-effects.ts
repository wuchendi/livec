import { toast } from 'sonner'
import type { Devices } from './devices'
import type { PictureOutput, PictureState } from './picture'
import { startPicture } from './picture'
import type { Settings } from './settings'
import { startSound } from './sound'
import { imageRead, readSettings, watchSettings } from './storage'

export interface Outputs {
  /** Missing without a camera. */
  picture?: PictureOutput
  /** Missing without a microphone. */
  sound?: MediaStreamTrack
}

export interface Effects {
  readonly outputs: Outputs
  /** Before another camera opens, because phones often allow only one. */
  releaseCamera: () => void
  setCamera: (camera: MediaStreamTrack) => void
}

export const STATE_TEXTS: Partial<Record<PictureState, string>> = {
  reduced: '设备速度不够，特效已简化',
  failed: '特效已停止，现在是摄像头的原始画面',
}

/**
 * Puts the stored settings on camera and microphone, and follows their changes until the signal aborts.
 * Resolves with the first outputs. Rejects when the signal aborts before. The caller owns the devices.
 */
export async function startEffects(
  { camera, microphone, sound: openedWith }: Devices,
  signal: AbortSignal,
  onChange: (outputs: Outputs) => void,
): Promise<Effects> {
  await imageRead
  signal.throwIfAborted()
  let applied: Settings = { ...readSettings(), sound: openedWith }
  let isStarted = false
  let state: PictureState | undefined

  function tell(picture?: PictureOutput) {
    if (picture?.state === state) return
    state = picture?.state
    const text = state && STATE_TEXTS[state]
    if (text) toast.warning(text)
  }
  const outputs = (): Outputs => ({
    picture: picture?.output,
    sound: sound?.track,
  })
  function changed() {
    if (!isStarted) return
    tell(picture?.output)
    onChange(outputs())
  }
  function follow(next: Settings) {
    const former = applied
    applied = next
    if (next.picture !== former.picture) picture?.change(next.picture)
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
  isStarted = true
  tell(picture?.output)
  signal.addEventListener('abort', watchSettings(follow))
  follow(readSettings())
  return {
    get outputs() {
      return outputs()
    },
    releaseCamera: () => picture?.releaseCamera(),
    setCamera: (camera) => picture?.setCamera(camera),
  }
}
